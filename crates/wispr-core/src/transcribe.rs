use crate::audio::AudioBuffer;
use crate::{CoreError, Result};

/// A speech engine: 16 kHz mono samples in, text out.
pub trait Transcriber: Send {
    fn transcribe(&self, samples_16k_mono: &[f32]) -> Result<String>;
}

impl<T: Transcriber + ?Sized> Transcriber for Box<T> {
    fn transcribe(&self, samples_16k_mono: &[f32]) -> Result<String> {
        (**self).transcribe(samples_16k_mono)
    }
}

/// Keeps one loaded engine for many dictations; loading a model takes seconds.
pub struct Session<T: Transcriber> {
    transcriber: T,
}

impl<T: Transcriber> Session<T> {
    pub fn new(transcriber: T) -> Self {
        Self { transcriber }
    }

    pub fn finish(&self, buffer: AudioBuffer) -> Result<String> {
        let samples = buffer.into_samples()?;
        let transcript = self.transcriber.transcribe(&samples)?;
        // Engines answer noise with a lone "." or nothing at all.
        if !transcript.chars().any(char::is_alphanumeric) {
            return Err(CoreError::NoSpeech);
        }
        Ok(transcript.trim().to_owned())
    }
}
