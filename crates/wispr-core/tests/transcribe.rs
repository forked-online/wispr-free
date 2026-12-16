use std::sync::atomic::{AtomicUsize, Ordering};

use wispr_core::audio::AudioBuffer;
use wispr_core::{CoreError, Result};

struct FakeTranscriber {
    reply: Result<String>,
    calls: std::sync::Arc<AtomicUsize>,
    received: std::sync::Arc<std::sync::Mutex<Vec<Vec<f32>>>>,
}

impl FakeTranscriber {
    fn new(reply: Result<String>) -> Self {
        Self {
            reply,
            calls: std::sync::Arc::new(AtomicUsize::new(0)),
            received: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }
}

impl wispr_core::transcribe::Transcriber for FakeTranscriber {
    fn transcribe(&self, samples_16k_mono: &[f32]) -> Result<String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.received
            .lock()
            .map_err(|_| CoreError::Transcription("fake lock poisoned".into()))?
            .push(samples_16k_mono.to_vec());
        match &self.reply {
            Ok(reply) => Ok(reply.clone()),
            Err(CoreError::Transcription(message)) => {
                Err(CoreError::Transcription(message.clone()))
            }
            Err(CoreError::NoSpeech) => Err(CoreError::NoSpeech),
            Err(CoreError::InvalidAudio) => Err(CoreError::InvalidAudio),
            Err(error) => Err(CoreError::Transcription(error.to_string())),
        }
    }
}

fn audible_buffer(samples: &[i16]) -> AudioBuffer {
    let mut buffer = AudioBuffer::new();
    buffer.push(samples);
    buffer
}

#[test]
fn whitespace_and_punctuation_only_outputs_are_no_speech() {
    for reply in ["  \n", "."] {
        let session = wispr_core::transcribe::Session::new(FakeTranscriber::new(Ok(reply.into())));
        assert!(matches!(
            session.finish(audible_buffer(&[10_000])),
            Err(CoreError::NoSpeech)
        ));
    }
}

#[test]
fn engine_errors_propagate_as_transcription_errors_without_the_transcript() {
    let session = wispr_core::transcribe::Session::new(FakeTranscriber::new(Err(
        CoreError::Transcription("engine unavailable".into()),
    )));
    assert!(matches!(
        session.finish(audible_buffer(&[10_000])),
        Err(CoreError::Transcription(message)) if message == "engine unavailable"
    ));
}

#[test]
fn empty_and_silent_audio_do_not_call_the_engine() {
    for buffer in [AudioBuffer::new(), audible_buffer(&[0; 1600])] {
        let engine = FakeTranscriber::new(Ok("unused".into()));
        let calls = engine.calls.clone();
        let session = wispr_core::transcribe::Session::new(engine);
        assert!(matches!(session.finish(buffer), Err(CoreError::NoSpeech)));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }
}

#[test]
fn engine_receives_scaled_samples_and_session_can_be_reused() {
    let engine = FakeTranscriber::new(Ok(" hello ".into()));
    let calls = engine.calls.clone();
    let received = engine.received.clone();
    let session = wispr_core::transcribe::Session::new(engine);
    assert_eq!(
        session.finish(audible_buffer(&[16_384, -8_192])).unwrap(),
        "hello"
    );
    assert_eq!(session.finish(audible_buffer(&[32_767])).unwrap(), "hello");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let received = received.lock().unwrap();
    assert_eq!(received[0], [0.5, -0.25]);
    assert_eq!(received[1], [f32::from(32_767_i16) / 32_768.0]);
}

#[test]
fn unicode_alphanumeric_output_is_valid() {
    let session = wispr_core::transcribe::Session::new(FakeTranscriber::new(Ok("你好".into())));
    assert_eq!(session.finish(audible_buffer(&[10_000])).unwrap(), "你好");
}

#[test]
fn boxed_transcriber_session_is_send() {
    fn assert_send<T: Send>() {}
    assert_send::<wispr_core::transcribe::Session<Box<dyn wispr_core::transcribe::Transcriber>>>();
}

#[test]
fn boxed_transcriber_session_runs_the_engine() {
    let engine: Box<dyn wispr_core::transcribe::Transcriber> =
        Box::new(FakeTranscriber::new(Ok("boxed result".into())));
    let session = wispr_core::transcribe::Session::new(engine);
    assert_eq!(
        session.finish(audible_buffer(&[10_000])).unwrap(),
        "boxed result"
    );
}
