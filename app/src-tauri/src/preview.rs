//! Hearing a speaker before choosing it (#144). Kotlin speaks the sample in the `:tts` process; this
//! side checks the request and keeps the commands in the order the UI sent them.

use serde::Deserialize;
use std::future::Future;
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::{AppHandle, State};
use wispr_core::tts_prefs::{MAX_SPEED, MIN_SPEED};

use crate::error::{ApiError, ApiResult, ErrorKind};
use crate::models::ModelsState;
use crate::system::platform;

/// Answer from `SystemPlugin.ttsPreviewPlay`.
#[cfg_attr(not(target_os = "android"), allow(dead_code))] // only the Android side answers
#[derive(Deserialize)]
pub(crate) struct Started {
    pub(crate) started: bool,
}

/// Keeps previews in the order the UI numbered them (`seq` in api.ts); Tauri starts every command on
/// its own. `TtsPreviewSlot` in Kotlin checks again, because the way there can mix them up too.
struct TtsPreviewGate {
    /// The highest number seen of any command.
    latest: AtomicU64,
    /// The number of the latest preview handed to Kotlin.
    played: AtomicU64,
}

static GATE: TtsPreviewGate = TtsPreviewGate::new();

impl TtsPreviewGate {
    const fn new() -> Self {
        Self {
            latest: AtomicU64::new(0),
            played: AtomicU64::new(0),
        }
    }

    /// Whether a preview may start. Not after a stop or another preview sent later.
    fn play(&self, seq: u64) -> bool {
        let newest = self.latest.fetch_max(seq, Ordering::SeqCst) < seq;
        if newest {
            self.played.fetch_max(seq, Ordering::SeqCst);
        }
        newest
    }

    /// Whether no later command came since.
    fn is_latest(&self, seq: u64) -> bool {
        self.latest.load(Ordering::SeqCst) == seq
    }

    /// Notes a stop. False when Kotlin plays a newer preview, which goes on.
    fn stop(&self, seq: u64) -> bool {
        self.latest.fetch_max(seq, Ordering::SeqCst);
        seq > self.played.load(Ordering::SeqCst)
    }
}

/// Runs a step of preview `seq`. When it fails, for whatever reason, everything up to `seq` is stopped:
/// the UI then shows no Stop button, also not for the preview before, which may still be playing.
async fn attempt<T, F: Future<Output = ApiResult<()>>>(
    gate: &TtsPreviewGate,
    seq: u64,
    step: impl Future<Output = ApiResult<T>>,
    stop: impl FnOnce(u64) -> F,
) -> ApiResult<T> {
    let result = step.await;
    // A later command has ended or replaced it already.
    if result.is_err() && gate.is_latest(seq) {
        if let Err(problem) = stop(seq).await {
            eprintln!("Could not stop the last voice preview: {}", problem.message);
        }
    }
    result
}

/// The values come from the WebView.
fn check(speaker_id: i32, speed: f32) -> ApiResult<()> {
    if speaker_id >= 0 && (MIN_SPEED..=MAX_SPEED).contains(&speed) {
        return Ok(());
    }
    Err(ApiError {
        kind: ErrorKind::Internal,
        message: "invalid speaker or speed".into(),
    })
}

/// Speaks a short fixed text with one speaker of a downloaded voice, in use or not. True once the
/// sound begins; false when a stop or a later preview came first.
#[tauri::command]
pub async fn tts_preview_play(
    app: AppHandle,
    state: State<'_, ModelsState>,
    seq: NonZeroU64,
    model_id: String,
    speaker_id: i32,
    speed: f32,
) -> ApiResult<bool> {
    if !GATE.play(seq.get()) {
        return Ok(false);
    }
    let seq = seq.get();
    let play = async {
        check(speaker_id, speed)?;
        let voice = state.installed_voice(&model_id)?;
        platform::tts_preview_play(&app, seq, voice.id().as_str(), speaker_id, speed).await
    };
    attempt(&GATE, seq, play, |seq| {
        platform::tts_preview_stop(&app, seq)
    })
    .await
}

/// Answers when preview `seq`, whose sound began, was heard or stopped.
#[tauri::command]
pub async fn tts_preview_wait(app: AppHandle, seq: NonZeroU64) -> ApiResult<()> {
    let seq = seq.get();
    attempt(&GATE, seq, platform::tts_preview_wait(&app, seq), |seq| {
        platform::tts_preview_stop(&app, seq)
    })
    .await
}

/// Ends every preview before `seq`.
#[tauri::command]
pub async fn tts_preview_stop(app: AppHandle, seq: NonZeroU64) -> ApiResult<()> {
    if !GATE.stop(seq.get()) {
        return Ok(());
    }
    platform::tts_preview_stop(&app, seq.get()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preview_that_a_later_command_overtook_never_plays() {
        let gate = TtsPreviewGate::new();
        assert!(gate.stop(2));
        assert!(!gate.play(1), "stopped before it got here");
        assert!(gate.play(4));
        assert!(!gate.play(3), "another speaker took over");
        assert!(!gate.play(4), "once");
        assert!(gate.play(5));
    }

    #[test]
    fn a_late_stop_leaves_a_newer_preview_alone_but_ends_an_older_one() {
        let gate = TtsPreviewGate::new();
        assert!(gate.play(2));
        assert!(!gate.stop(1), "Kotlin must not hear of it");
        assert!(gate.stop(4));
        assert!(gate.stop(3), "preview 2 may still play");
        assert!(!gate.play(3));
        assert!(gate.play(5));
        assert!(!gate.stop(4));
    }

    fn error(kind: ErrorKind) -> ApiError {
        ApiError {
            kind,
            message: "test".into(),
        }
    }

    /// Runs `step` as preview `seq`; the result, and the stops Kotlin got.
    fn run(
        gate: &TtsPreviewGate,
        seq: u64,
        step: impl Future<Output = ApiResult<bool>>,
        stopped: ApiResult<()>,
    ) -> (Result<bool, ErrorKind>, Vec<u64>) {
        let mut stops = Vec::new();
        let result = tauri::async_runtime::block_on(attempt(gate, seq, step, |seq| {
            stops.push(seq);
            async { stopped }
        }));
        (result.map_err(|error| error.kind), stops)
    }

    /// Refused here, or lost on the way to Kotlin: speaker A must not go on without a Stop button.
    #[test]
    fn a_preview_that_fails_ends_the_one_before() {
        let gate = TtsPreviewGate::new();
        assert!(gate.play(1), "speaker A");
        for (seq, kind, stopped) in [
            (2, ErrorKind::NotInstalled, Ok(())),
            (3, ErrorKind::Internal, Ok(())),
            (4, ErrorKind::NotInstalled, Err(error(ErrorKind::Internal))),
        ] {
            assert!(gate.play(seq));
            let step = async { Err(error(kind)) };
            assert_eq!(run(&gate, seq, step, stopped), (Err(kind), vec![seq]));
        }
    }

    #[test]
    fn a_failed_preview_leaves_a_later_command_alone() {
        let gate = TtsPreviewGate::new();
        assert!(gate.play(1));
        assert!(gate.play(2));
        let overtaken = async {
            assert!(gate.play(3), "speaker C comes while B is on its way");
            Err(error(ErrorKind::Internal))
        };
        assert_eq!(
            run(&gate, 2, overtaken, Ok(())),
            (Err(ErrorKind::Internal), vec![])
        );
    }

    #[test]
    fn a_preview_that_works_stops_nothing() {
        let gate = TtsPreviewGate::new();
        assert!(gate.play(1));
        for started in [true, false] {
            let step = async { Ok(started) };
            assert_eq!(run(&gate, 1, step, Ok(())), (Ok(started), vec![]));
        }
    }

    #[test]
    fn speaker_and_speed_are_checked_before_kotlin_gets_them() {
        for (speaker, speed) in [(0, 0.5), (53, 1.0), (i32::MAX, 2.5)] {
            assert!(check(speaker, speed).is_ok(), "{speaker} {speed}");
        }
        for (speaker, speed) in [
            (-1, 1.0),
            (i32::MIN, 1.0),
            (0, 0.49),
            (0, 2.51),
            (0, f32::NAN),
            (0, f32::INFINITY),
        ] {
            assert!(check(speaker, speed).is_err(), "{speaker} {speed}");
        }
    }

    #[test]
    fn kotlin_says_whether_the_sound_began() {
        for started in [true, false] {
            let answer: Started =
                serde_json::from_value(serde_json::json!({ "started": started })).expect("kotlin");
            assert_eq!(answer.started, started);
        }
        assert!(serde_json::from_value::<Started>(serde_json::json!({})).is_err());
    }
}
