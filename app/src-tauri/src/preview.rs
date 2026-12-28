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

/// Passes on why preview `seq` can't play, after ending the one before it: the UI already shows that
/// one as stopped and would not stop it again.
async fn refuse<F: Future<Output = ApiResult<()>>>(
    gate: &TtsPreviewGate,
    seq: u64,
    error: ApiError,
    stop: impl FnOnce(u64) -> F,
) -> ApiError {
    if gate.is_latest(seq) {
        if let Err(problem) = stop(seq).await {
            eprintln!("Could not stop the last voice preview: {}", problem.message);
        }
    }
    error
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
    let checked = check(speaker_id, speed).and_then(|()| state.installed_voice(&model_id));
    let voice = match checked {
        Ok(voice) => voice,
        Err(error) => {
            let stop = |seq| platform::tts_preview_stop(&app, seq);
            return Err(refuse(&GATE, seq.get(), error, stop).await);
        }
    };
    platform::tts_preview_play(&app, seq.get(), voice.id().as_str(), speaker_id, speed).await
}

/// Answers when preview `seq`, whose sound began, was heard or stopped.
#[tauri::command]
pub async fn tts_preview_wait(app: AppHandle, seq: NonZeroU64) -> ApiResult<()> {
    platform::tts_preview_wait(&app, seq.get()).await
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

    fn refused(gate: &TtsPreviewGate, seq: u64, stopped: ApiResult<()>) -> (ErrorKind, Vec<u64>) {
        let mut stops = Vec::new();
        let error = ApiError {
            kind: ErrorKind::NotInstalled,
            message: "gone".into(),
        };
        let error = tauri::async_runtime::block_on(refuse(gate, seq, error, |seq| {
            stops.push(seq);
            async { stopped }
        }));
        (error.kind, stops)
    }

    #[test]
    fn a_preview_that_cannot_play_ends_the_one_before() {
        let gate = TtsPreviewGate::new();
        assert!(gate.play(1), "speaker A");
        assert!(gate.play(2), "speaker B, whose voice was deleted");
        assert_eq!(
            refused(&gate, 2, Ok(())),
            (ErrorKind::NotInstalled, vec![2])
        );
        let failed = Err(ApiError {
            kind: ErrorKind::Internal,
            message: "no service".into(),
        });
        assert!(gate.play(3));
        assert_eq!(
            refused(&gate, 3, failed),
            (ErrorKind::NotInstalled, vec![3])
        );
    }

    #[test]
    fn a_refused_preview_leaves_a_later_command_alone() {
        let gate = TtsPreviewGate::new();
        assert!(gate.play(1));
        assert!(gate.play(2));
        assert!(gate.play(3), "speaker C came while B was checked");
        assert_eq!(refused(&gate, 2, Ok(())), (ErrorKind::NotInstalled, vec![]));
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
