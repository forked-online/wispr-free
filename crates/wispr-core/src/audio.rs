use std::time::Duration;

use crate::{CoreError, Result};

pub const SAMPLE_RATE_HZ: u32 = 16_000;
pub const MAX_RECORDING_SECS: u32 = 120;
pub const MAX_SAMPLES: usize = SAMPLE_RATE_HZ as usize * MAX_RECORDING_SECS as usize;
const SILENCE_WINDOW_SAMPLES: usize = SAMPLE_RATE_HZ as usize / 10;
/// RMS at or below -55 dBFS is treated as silence.
pub const SILENCE_THRESHOLD: f32 = 0.001_778_279_4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PushOutcome {
    Accepted,
    Full,
}

pub struct AudioBuffer {
    samples: Vec<i16>,
}

impl std::fmt::Debug for AudioBuffer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AudioBuffer")
            .field("len", &self.samples.len())
            .finish()
    }
}

impl AudioBuffer {
    pub fn new() -> Self {
        Self {
            samples: Vec::new(),
        }
    }

    pub fn push(&mut self, chunk: &[i16]) -> PushOutcome {
        let remaining = MAX_SAMPLES - self.samples.len();
        let accepted = chunk.len().min(remaining);
        self.samples.extend_from_slice(&chunk[..accepted]);
        if accepted < chunk.len() {
            PushOutcome::Full
        } else {
            PushOutcome::Accepted
        }
    }

    pub fn push_le_bytes(&mut self, bytes: &[u8]) -> Result<PushOutcome> {
        if !bytes.len().is_multiple_of(2) {
            return Err(CoreError::InvalidAudio);
        }
        let mut outcome = PushOutcome::Accepted;
        let (pairs, _) = bytes.as_chunks::<2>();
        for pair in pairs {
            if self.push(&[i16::from_le_bytes([pair[0], pair[1]])]) == PushOutcome::Full {
                outcome = PushOutcome::Full;
                break;
            }
        }
        Ok(outcome)
    }

    pub fn len(&self) -> usize {
        self.samples.len()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    pub fn duration(&self) -> Duration {
        Duration::from_secs_f64(self.samples.len() as f64 / f64::from(SAMPLE_RATE_HZ))
    }

    pub fn is_silent(&self) -> bool {
        self.samples
            .chunks(SILENCE_WINDOW_SAMPLES)
            .all(|window| level(window) <= SILENCE_THRESHOLD)
    }

    pub fn into_samples(self) -> Result<Vec<f32>> {
        if self.samples.is_empty() || self.is_silent() {
            return Err(CoreError::NoSpeech);
        }
        Ok(self
            .samples
            .iter()
            .map(|&sample| f32::from(sample) / 32768.0)
            .collect())
    }
}

impl Default for AudioBuffer {
    fn default() -> Self {
        Self::new()
    }
}

pub fn level(chunk: &[i16]) -> f32 {
    if chunk.is_empty() {
        return 0.0;
    }
    let sum_squares = chunk
        .iter()
        .map(|&sample| {
            let normalized = f64::from(sample) / 32768.0;
            normalized * normalized
        })
        .sum::<f64>();
    (sum_squares / chunk.len() as f64).sqrt().clamp(0.0, 1.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recording_cap_is_enforced_without_losing_the_accepted_prefix() {
        let mut audio = AudioBuffer::new();
        let input = vec![1_i16; MAX_SAMPLES + 1];
        assert_eq!(audio.push(&input), PushOutcome::Full);
        assert_eq!(audio.len(), MAX_SAMPLES);
    }

    #[test]
    fn little_endian_input_rejects_an_odd_byte_count() {
        let mut audio = AudioBuffer::new();
        assert!(matches!(
            audio.push_le_bytes(&[1]),
            Err(CoreError::InvalidAudio)
        ));
    }

    #[test]
    fn little_endian_input_decodes_samples_and_duration() {
        let mut audio = AudioBuffer::new();
        assert!(matches!(
            audio.push_le_bytes(&[0x00, 0x80, 0xff, 0x7f]),
            Ok(PushOutcome::Accepted)
        ));
        assert_eq!(audio.duration(), Duration::from_micros(125));
        let samples = audio.into_samples().expect("non-silent samples");
        assert_eq!(samples[0], -1.0);
        assert!(samples[1] < 1.0);
    }

    #[test]
    fn empty_and_silent_recordings_are_no_speech() {
        assert!(matches!(
            AudioBuffer::new().into_samples(),
            Err(CoreError::NoSpeech)
        ));
        let mut audio = AudioBuffer::new();
        audio.push(&vec![0; SAMPLE_RATE_HZ as usize / 10]);
        assert!(audio.is_silent());
        assert!(matches!(audio.into_samples(), Err(CoreError::NoSpeech)));
    }

    #[test]
    fn samples_normalize_to_the_full_f32_range() {
        let mut audio = AudioBuffer::new();
        audio.push(&[-32768, 32767]);
        let samples = audio.into_samples().expect("non-silent samples");
        assert_eq!(samples[0], -1.0);
        assert!(samples[1] < 1.0);
    }

    #[test]
    fn level_is_finite_and_silence_windows_include_the_final_partial_window() {
        assert_eq!(level(&[]), 0.0);
        assert!(level(&[i16::MIN]).is_finite());
        let mut audio = AudioBuffer::new();
        audio.push(&[0; 1]);
        assert!(audio.is_silent());
        audio.push(&vec![i16::MAX; SAMPLE_RATE_HZ as usize / 10]);
        assert!(!audio.is_silent());
    }
}
