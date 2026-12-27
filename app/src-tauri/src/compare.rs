//! "Compare on your phone" (#93): Kotlin records and runs each model in its own process;
//! this side checks the ids, saves the numbers and hands the rows to the UI.

use serde::{Deserialize, Serialize};
use std::future::Future;
use std::num::NonZeroU64;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, State};
use wispr_core::compare::{self as core_compare, Measurement};
use wispr_core::tts_compare::{self as core_tts_compare, TtsMeasurement};
use wispr_core::Result as CoreResult;

use crate::error::ApiResult;
use crate::models::{blocking, ModelsState};
use crate::system::platform;

/// What `SystemPlugin.compareRun` answers. The text goes to the UI and is never saved.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CompareRun {
    audio_ms: u64,
    rows: Vec<CompareRow>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum CompareRow {
    Measured {
        id: String,
        text: String,
        load_ms: u64,
        transcribe_ms: u64,
        peak_bytes: Option<u64>,
    },
    /// The helper process crashed, timed out or reported an error.
    Failed { id: String },
    /// Cancelled before this model started.
    Skipped { id: String },
}

/// What `SystemPlugin.ttsCompareRun` answers (#138). The samples stay in Kotlin, in memory.
#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TtsCompareRun {
    rows: Vec<TtsCompareRow>,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(
    tag = "outcome",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum TtsCompareRow {
    Measured {
        id: String,
        load_ms: u64,
        ttfa_ms: u64,
        synth_ms: u64,
        audio_ms: u64,
        peak_bytes: Option<u64>,
        /// Whether it can be played. Not after a cancel or a pause, or when memory for samples ran out.
        has_sample: bool,
    },
    /// The helper process crashed, timed out or reported an error.
    Failed { id: String },
    /// Cancelled before this voice was done.
    Skipped { id: String },
}

/// Answer from `SystemPlugin.ttsComparePlay`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))] // only the Android side answers
#[derive(Deserialize)]
pub(crate) struct Played {
    pub(crate) played: bool,
}

/// Keeps the voice commands in the order the UI numbered them (`seq` in api.ts). Tauri
/// starts every command on its own, so they get here, and to Kotlin's `TtsCompareSlot`, in any order.
struct TtsCompareGate {
    /// The highest number seen. A run below it was cancelled, wiped or replaced.
    latest: AtomicU64,
    /// The number of the latest run handed to Kotlin.
    dispatched: AtomicU64,
    /// The highest number seen of any command, also of those that only start or stop a sample.
    latest_of_all: AtomicU64,
    /// The number of the latest sample handed to Kotlin to play.
    played: AtomicU64,
}

/// Lives as long as the process, like the numbers in `TtsCompareSlot`.
static TTS_GATE: TtsCompareGate = TtsCompareGate::new();

impl TtsCompareGate {
    const fn new() -> Self {
        Self {
            latest: AtomicU64::new(0),
            dispatched: AtomicU64::new(0),
            latest_of_all: AtomicU64::new(0),
            played: AtomicU64::new(0),
        }
    }

    /// Notes a new run. False when something newer got here first.
    fn begin(&self, run: u64) -> bool {
        self.latest_of_all.fetch_max(run, Ordering::SeqCst);
        self.latest.fetch_max(run, Ordering::SeqCst) < run
    }

    /// Whether the run may go to Kotlin now.
    fn dispatch(&self, run: u64) -> bool {
        let current = self.latest.load(Ordering::SeqCst) == run;
        if current {
            self.dispatched.fetch_max(run, Ordering::SeqCst);
        }
        current
    }

    /// Notes a cancel or a wipe. False when Kotlin has a newer run, which it must leave alone.
    fn invalidate(&self, seq: u64) -> bool {
        self.latest_of_all.fetch_max(seq, Ordering::SeqCst);
        self.latest.fetch_max(seq, Ordering::SeqCst);
        seq > self.dispatched.load(Ordering::SeqCst)
    }

    /// Whether a sample may start. Not after a stop, another sample, a run or a wipe sent later.
    fn play(&self, seq: u64) -> bool {
        let newest = self.latest_of_all.fetch_max(seq, Ordering::SeqCst) < seq;
        if newest {
            self.played.fetch_max(seq, Ordering::SeqCst);
        }
        newest
    }

    /// Notes a stop that keeps the samples. False when Kotlin plays a newer one, which goes on.
    fn silence(&self, seq: u64) -> bool {
        self.latest_of_all.fetch_max(seq, Ordering::SeqCst);
        seq > self.played.load(Ordering::SeqCst)
    }
}

/// Checks the ids and has `start` speak them, unless the run was cancelled meanwhile.
async fn run_voices<F>(
    gate: &TtsCompareGate,
    seq: u64,
    root: &Path,
    check_ids: impl FnOnce() -> ApiResult<Vec<String>>,
    start: impl FnOnce(Vec<String>) -> F,
) -> ApiResult<TtsCompareRun>
where
    F: Future<Output = ApiResult<TtsCompareRun>>,
{
    let begun = gate.begin(seq);
    let ids = check_ids()?;
    if !begun || !gate.dispatch(seq) {
        let rows = ids.into_iter().map(|id| TtsCompareRow::Skipped { id });
        return Ok(TtsCompareRun {
            rows: rows.collect(),
        });
    }
    let run = start(ids).await?;
    let root = root.to_path_buf();
    let now = seconds_since_1970();
    let saved = run.clone();
    blocking(move || save_tts_numbers(&root, &saved, now)).await?;
    Ok(run)
}

fn save_tts_numbers(root: &Path, run: &TtsCompareRun, now: u64) -> CoreResult<()> {
    let mut measured = Vec::new();
    let mut failed = Vec::new();
    for row in &run.rows {
        match row {
            TtsCompareRow::Measured {
                id,
                load_ms,
                ttfa_ms,
                synth_ms,
                audio_ms,
                peak_bytes,
                has_sample: _,
            } => measured.push(TtsMeasurement {
                id: id.clone(),
                load_ms: *load_ms,
                ttfa_ms: *ttfa_ms,
                synth_ms: *synth_ms,
                audio_ms: *audio_ms,
                peak_bytes: *peak_bytes,
                date: now,
            }),
            TtsCompareRow::Failed { id } => failed.push(id.as_str()),
            TtsCompareRow::Skipped { .. } => {}
        }
    }
    core_tts_compare::record(root, &measured, &failed)
}

fn save_numbers(root: &Path, run: &CompareRun, now: u64) -> CoreResult<()> {
    let mut measured = Vec::new();
    let mut failed = Vec::new();
    for row in &run.rows {
        match row {
            CompareRow::Measured {
                id,
                load_ms,
                transcribe_ms,
                peak_bytes,
                ..
            } => measured.push(Measurement {
                id: id.clone(),
                load_ms: *load_ms,
                transcribe_ms: *transcribe_ms,
                peak_bytes: *peak_bytes,
                audio_ms: run.audio_ms,
                date: now,
            }),
            CompareRow::Failed { id } => failed.push(id.as_str()),
            CompareRow::Skipped { .. } => {}
        }
    }
    core_compare::record(root, &measured, &failed)
}

fn seconds_since_1970() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Starts recording one sentence (at most 15 s, kept in memory).
#[tauri::command]
pub async fn compare_record(app: AppHandle) -> ApiResult<()> {
    platform::compare_record(&app).await
}

/// Stops the recording and runs it through each model, one helper process per model.
#[tauri::command]
pub async fn compare_run(
    app: AppHandle,
    state: State<'_, ModelsState>,
    ids: Vec<String>,
) -> ApiResult<CompareRun> {
    let ids = state.installed_ids(&ids)?;
    let run = platform::compare_run(&app, &ids).await?;
    let root = state.root().to_path_buf();
    let now = seconds_since_1970();
    let saved = run.clone();
    blocking(move || save_numbers(&root, &saved, now)).await?;
    Ok(run)
}

/// Drops the recording, or stops the run before the next model.
#[tauri::command]
pub async fn compare_cancel(app: AppHandle) -> ApiResult<()> {
    platform::compare_cancel(&app).await
}

/// Speaks a fixed sample with each voice, one helper process per voice, and saves the numbers.
#[tauri::command]
pub async fn tts_compare_run(
    app: AppHandle,
    state: State<'_, ModelsState>,
    seq: NonZeroU64,
    ids: Vec<String>,
) -> ApiResult<TtsCompareRun> {
    let app = &app;
    let seq = seq.get();
    run_voices(
        &TTS_GATE,
        seq,
        state.root(),
        || state.installed_tts_ids(&ids),
        |ids| async move { platform::tts_compare_run(app, seq, &ids).await },
    )
    .await
}

/// Plays a voice's sample from the last run. True once it was heard or stopped, false when it is
/// no longer there or a later command got here first.
#[tauri::command]
pub async fn tts_compare_play(app: AppHandle, seq: NonZeroU64, id: String) -> ApiResult<bool> {
    if !TTS_GATE.play(seq.get()) {
        return Ok(false);
    }
    platform::tts_compare_play(&app, seq.get(), &id).await
}

/// Goes silent and wipes the samples of every run before `seq`, unless `keep` is true: then they can
/// be played again.
#[tauri::command]
pub async fn tts_compare_stop(app: AppHandle, seq: NonZeroU64, keep: bool) -> ApiResult<()> {
    let seq = seq.get();
    let due = if keep {
        TTS_GATE.silence(seq)
    } else {
        TTS_GATE.invalidate(seq)
    };
    if !due {
        return Ok(());
    }
    platform::tts_compare_stop(&app, seq, keep).await
}

/// Of the runs before `seq`, ends the voice in progress, skips the rest and wipes the samples. The
/// numbers stay.
#[tauri::command]
pub async fn tts_compare_cancel(app: AppHandle, seq: NonZeroU64) -> ApiResult<()> {
    if !TTS_GATE.invalidate(seq.get()) {
        return Ok(());
    }
    platform::tts_compare_cancel(&app, seq.get()).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kotlin_answer() -> serde_json::Value {
        json!({"audioMs": 3200, "rows": [
            {"outcome": "measured", "id": "a", "text": "hello there", "loadMs": 900, "transcribeMs": 410, "peakBytes": 312_000_000},
            {"outcome": "measured", "id": "b", "text": "", "loadMs": 1200, "transcribeMs": 2000, "peakBytes": null},
            {"outcome": "failed", "id": "c"},
            {"outcome": "skipped", "id": "d"},
        ]})
    }

    #[test]
    fn rows_round_trip_the_answer_kotlin_sends() {
        let run: CompareRun = serde_json::from_value(kotlin_answer()).expect("kotlin answer");
        assert_eq!(run.rows.len(), 4);
        assert_eq!(
            serde_json::to_value(run).expect("serialize"),
            kotlin_answer()
        );
    }

    #[test]
    fn only_numbers_are_saved_and_a_failed_model_loses_its_old_numbers() {
        let root = tempfile::tempdir().expect("temp dir");
        let old = |id: &str| Measurement {
            id: id.into(),
            load_ms: 1,
            transcribe_ms: 1,
            peak_bytes: None,
            audio_ms: 1,
            date: 1,
        };
        core_compare::record(root.path(), &[old("c"), old("d")], &[]).expect("old run");
        let run: CompareRun = serde_json::from_value(kotlin_answer()).expect("kotlin answer");
        save_numbers(root.path(), &run, 1_766_000_000).expect("save");
        let saved = core_compare::load(root.path());
        let ids: Vec<&str> = saved.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(
            ids,
            ["d", "a", "b"],
            "skipped keeps its old numbers, failed loses them"
        );
        assert_eq!(
            saved[1],
            Measurement {
                id: "a".into(),
                load_ms: 900,
                transcribe_ms: 410,
                peak_bytes: Some(312_000_000),
                audio_ms: 3200,
                date: 1_766_000_000,
            }
        );
        let file = std::fs::read_to_string(root.path().join(core_compare::RESULTS_FILE))
            .expect("results file");
        assert!(!file.contains("hello"), "the text is never saved");
    }

    fn kotlin_voices() -> serde_json::Value {
        json!({"rows": [
            {"outcome": "measured", "id": "a", "loadMs": 900, "ttfaMs": 230, "synthMs": 1200, "audioMs": 15_000, "peakBytes": 219_000_000, "hasSample": true},
            {"outcome": "measured", "id": "b", "loadMs": 1200, "ttfaMs": 1165, "synthMs": 16_000, "audioMs": 14_900, "peakBytes": null, "hasSample": false},
            {"outcome": "failed", "id": "c"},
            {"outcome": "skipped", "id": "d"},
        ]})
    }

    #[test]
    fn voice_rows_round_trip_the_answer_kotlin_sends() {
        let run: TtsCompareRun = serde_json::from_value(kotlin_voices()).expect("kotlin answer");
        assert_eq!(run.rows.len(), 4);
        assert_eq!(
            serde_json::to_value(run).expect("serialize"),
            kotlin_voices()
        );
    }

    /// Runs "a" and "b"; `meanwhile` happens while their ids are checked. Returns the answer and
    /// whether Kotlin was started. Results are saved exactly then.
    fn voices(gate: &TtsCompareGate, seq: u64, meanwhile: impl FnOnce()) -> (TtsCompareRun, bool) {
        let root = tempfile::tempdir().expect("temp dir");
        let mut started = false;
        let run = tauri::async_runtime::block_on(run_voices(
            gate,
            seq,
            root.path(),
            || {
                meanwhile();
                Ok(vec!["a".into(), "b".into()])
            },
            |_| {
                started = true;
                async { Ok(serde_json::from_value(kotlin_voices()).expect("kotlin answer")) }
            },
        ))
        .expect("run");
        let saved = root.path().join(core_tts_compare::RESULTS_FILE).exists();
        assert_eq!(saved, started);
        (run, started)
    }

    fn assert_never_started((run, started): (TtsCompareRun, bool)) {
        assert!(!started);
        assert_eq!(
            serde_json::to_value(run).expect("serialize"),
            json!({"rows": [{"outcome": "skipped", "id": "a"}, {"outcome": "skipped", "id": "b"}]})
        );
    }

    #[test]
    fn a_voice_run_cancelled_or_replaced_while_its_ids_are_checked_never_starts() {
        let gate = TtsCompareGate::new();
        assert_never_started(voices(&gate, 1, || assert!(gate.invalidate(2))));
        assert_never_started(voices(&gate, 3, || assert!(gate.begin(4))));
        let (run, started) = voices(&gate, 5, || {});
        assert!(started);
        assert_eq!(run.rows.len(), 4);
    }

    #[test]
    fn a_voice_run_polled_after_its_cancel_never_starts() {
        let gate = TtsCompareGate::new();
        assert!(gate.invalidate(2));
        assert_never_started(voices(&gate, 1, || {}));
        assert!(voices(&gate, 3, || {}).1);
        assert_never_started(voices(&gate, 3, || {}));
    }

    #[test]
    fn a_late_stop_leaves_a_newer_voice_run_alone() {
        let gate = TtsCompareGate::new();
        // It arrives while the newer run's ids are checked, and once more when Kotlin has the run.
        let (_, started) = voices(&gate, 2, || {
            gate.invalidate(1);
        });
        assert!(started);
        assert!(!gate.invalidate(1), "Kotlin must not hear of it");
        assert!(gate.invalidate(3));
    }

    #[test]
    fn a_stop_still_counts_after_a_later_one_or_a_run_that_never_started() {
        let gate = TtsCompareGate::new();
        assert!(voices(&gate, 1, || {}).1);
        // Leaving the screen sends a cancel and then a wipe; the cancel must reach run 1 regardless.
        assert!(gate.invalidate(3));
        assert!(gate.invalidate(2));
        // Run 5 fails on its ids, so Kotlin still has run 1, and the wipe before it is due.
        assert!(gate.begin(5));
        assert!(gate.invalidate(4));
    }

    #[test]
    fn a_sample_that_a_later_command_overtook_never_plays() {
        let gate = TtsCompareGate::new();
        assert!(gate.silence(2));
        assert!(!gate.play(1), "stopped");
        assert!(gate.play(4));
        assert!(!gate.play(3), "another sample took over");
        assert!(gate.invalidate(6));
        assert!(!gate.play(5), "wiped");
        assert!(gate.begin(8));
        assert!(!gate.play(7), "or it would play the new run's sample");
        assert!(gate.play(9));
    }

    #[test]
    fn a_late_stop_leaves_a_newer_sample_alone_but_ends_an_older_one() {
        let gate = TtsCompareGate::new();
        assert!(gate.play(2));
        assert!(!gate.silence(1));
        // Run 4 may fail on its ids; then sample 2 still plays and its stop is due.
        assert!(gate.begin(4));
        assert!(gate.silence(3));
    }

    #[test]
    fn starting_and_stopping_samples_does_not_put_a_run_out_of_date() {
        let gate = TtsCompareGate::new();
        let (_, started) = voices(&gate, 1, || {
            gate.play(2);
            gate.silence(3);
        });
        assert!(started);
    }

    #[test]
    fn playback_answers_whether_the_sample_was_still_there() {
        for played in [true, false] {
            let answer: Played =
                serde_json::from_value(json!({ "played": played })).expect("kotlin");
            assert_eq!(answer.played, played);
        }
        assert!(serde_json::from_value::<Played>(json!({})).is_err());
    }

    #[test]
    fn a_voice_run_saves_numbers_drops_the_failed_and_keeps_the_skipped() {
        let root = tempfile::tempdir().expect("temp dir");
        let old = |id: &str| TtsMeasurement {
            id: id.into(),
            load_ms: 1,
            ttfa_ms: 1,
            synth_ms: 1,
            audio_ms: 1,
            peak_bytes: None,
            date: 1,
        };
        core_tts_compare::record(root.path(), &[old("c"), old("d")], &[]).expect("old run");
        let run: TtsCompareRun = serde_json::from_value(kotlin_voices()).expect("kotlin answer");
        save_tts_numbers(root.path(), &run, 1_766_000_000).expect("save");
        let saved = core_tts_compare::load(root.path());
        let ids: Vec<&str> = saved.iter().map(|m| m.id.as_str()).collect();
        assert_eq!(ids, ["d", "a", "b"]);
        assert_eq!(
            saved[1],
            TtsMeasurement {
                id: "a".into(),
                load_ms: 900,
                ttfa_ms: 230,
                synth_ms: 1200,
                audio_ms: 15_000,
                peak_bytes: Some(219_000_000),
                date: 1_766_000_000,
            }
        );
        assert!(
            core_compare::load(root.path()).is_empty(),
            "speech-to-text results are another file"
        );
    }
}
