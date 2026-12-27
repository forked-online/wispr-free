//! "Compare on your phone" (#93): Kotlin records and runs each model in its own process;
//! this side checks the ids, saves the numbers and hands the rows to the UI.

use serde::{Deserialize, Serialize};
use std::future::Future;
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

/// Numbers voice runs, cancels and wipes in the order they come in. A command may overtake another
/// on its way to Kotlin, so a run goes with its number, and Kotlin refuses one older than a wipe.
struct TtsCompareGate(AtomicU64);

/// Lives as long as the process, like the counters in Kotlin's `TtsCompareSlot`.
static TTS_GATE: TtsCompareGate = TtsCompareGate(AtomicU64::new(0));

impl TtsCompareGate {
    /// A number above all before it. Every run that has a lower one is out of date.
    fn next(&self) -> u64 {
        self.0.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn is_current(&self, run: u64) -> bool {
        self.0.load(Ordering::SeqCst) == run
    }
}

/// Checks the ids and has `start` speak them, unless the run was cancelled meanwhile.
async fn run_voices<F>(
    gate: &TtsCompareGate,
    root: &Path,
    check_ids: impl FnOnce() -> ApiResult<Vec<String>>,
    start: impl FnOnce(u64, Vec<String>) -> F,
) -> ApiResult<TtsCompareRun>
where
    F: Future<Output = ApiResult<TtsCompareRun>>,
{
    let number = gate.next();
    let ids = check_ids()?;
    if !gate.is_current(number) {
        let rows = ids.into_iter().map(|id| TtsCompareRow::Skipped { id });
        return Ok(TtsCompareRun {
            rows: rows.collect(),
        });
    }
    let run = start(number, ids).await?;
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
    ids: Vec<String>,
) -> ApiResult<TtsCompareRun> {
    let app = &app;
    run_voices(
        &TTS_GATE,
        state.root(),
        || state.installed_tts_ids(&ids),
        |number, ids| async move { platform::tts_compare_run(app, number, &ids).await },
    )
    .await
}

/// Plays a voice's sample from the last run. True once it was heard or stopped, false when it is
/// no longer there.
#[tauri::command]
pub async fn tts_compare_play(app: AppHandle, id: String) -> ApiResult<bool> {
    platform::tts_compare_play(&app, &id).await
}

/// Goes silent and wipes every sample, unless `keep` is true: then they can be played again.
#[tauri::command]
pub async fn tts_compare_stop(app: AppHandle, keep: Option<bool>) -> ApiResult<()> {
    let wipe_before = (!keep.unwrap_or(false)).then(|| TTS_GATE.next());
    platform::tts_compare_stop(&app, wipe_before).await
}

/// Ends the voice in progress, skips the rest and wipes the samples. The numbers stay.
#[tauri::command]
pub async fn tts_compare_cancel(app: AppHandle) -> ApiResult<()> {
    platform::tts_compare_cancel(&app, TTS_GATE.next()).await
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

    /// Runs "a" and "b"; `meanwhile` happens while their ids are checked. Returns the answer, the
    /// number Kotlin was started with, if it was, and whether results were saved.
    fn voices(
        gate: &TtsCompareGate,
        meanwhile: impl FnOnce(),
    ) -> (TtsCompareRun, Option<u64>, bool) {
        let root = tempfile::tempdir().expect("temp dir");
        let mut started = None;
        let run = tauri::async_runtime::block_on(run_voices(
            gate,
            root.path(),
            || {
                meanwhile();
                Ok(vec!["a".into(), "b".into()])
            },
            |number, _| {
                started = Some(number);
                async { Ok(serde_json::from_value(kotlin_voices()).expect("kotlin answer")) }
            },
        ))
        .expect("run");
        let saved = root.path().join(core_tts_compare::RESULTS_FILE).exists();
        (run, started, saved)
    }

    #[test]
    fn a_voice_run_cancelled_or_replaced_while_its_ids_are_checked_never_starts() {
        let gate = TtsCompareGate(AtomicU64::new(0));
        // A cancel, a wipe and a newer run all take the next number.
        let (run, started, saved) = voices(&gate, || {
            gate.next();
        });
        assert_eq!(started, None);
        assert!(!saved);
        assert_eq!(
            serde_json::to_value(run).expect("serialize"),
            json!({"rows": [{"outcome": "skipped", "id": "a"}, {"outcome": "skipped", "id": "b"}]})
        );
        let (run, started, saved) = voices(&gate, || {});
        assert_eq!(started, Some(3), "above the cancel, or Kotlin refuses it");
        assert!(saved);
        assert_eq!(run.rows.len(), 4);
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
