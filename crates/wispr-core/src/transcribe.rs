use crate::audio::{AudioBuffer, SAMPLE_RATE_HZ, SILENCE_THRESHOLD};
use crate::{CoreError, Result};

const MAX_PIECE_SAMPLES: usize = SAMPLE_RATE_HZ as usize * 20;
const QUIET_WINDOW_SAMPLES: usize = SAMPLE_RATE_HZ as usize / 5;
const SEARCH_HOP_SAMPLES: usize = SAMPLE_RATE_HZ as usize / 20;
const MIN_PIECE_SAMPLES: usize = SAMPLE_RATE_HZ as usize * 5;

/// Splits audio into borrowed pieces no longer than 20 seconds, cutting at the quietest window.
///
/// Memory and time grow faster than clip length, and Moonshine starts repeating itself
/// above about 40 s (docs/agent-context/research/bench-laptop-i5-1135g7.md).
fn split_at_pauses(samples: &[f32]) -> Vec<&[f32]> {
    let mut pieces = Vec::new();
    let mut offset = 0;
    while samples.len() - offset > MAX_PIECE_SAMPLES {
        let remaining = samples.len() - offset;
        let (search_start, search_end) =
            if remaining < MAX_PIECE_SAMPLES + 10 * SAMPLE_RATE_HZ as usize {
                (
                    remaining
                        .saturating_sub(MAX_PIECE_SAMPLES)
                        .max(MIN_PIECE_SAMPLES),
                    MAX_PIECE_SAMPLES.min(remaining.saturating_sub(MIN_PIECE_SAMPLES)),
                )
            } else {
                (10 * SAMPLE_RATE_HZ as usize, MAX_PIECE_SAMPLES)
            };
        let latest_start = search_end.saturating_sub(QUIET_WINDOW_SAMPLES);
        let mut best_start = search_start;
        let mut best_energy = f64::INFINITY;
        let mut candidate = search_start;
        while candidate <= latest_start {
            let energy = samples[offset + candidate..offset + candidate + QUIET_WINDOW_SAMPLES]
                .iter()
                .map(|sample| f64::from(*sample) * f64::from(*sample))
                .sum::<f64>();
            if energy <= best_energy {
                best_energy = energy;
                best_start = candidate;
            }
            candidate += SEARCH_HOP_SAMPLES;
        }
        let cut = best_start + QUIET_WINDOW_SAMPLES / 2;
        pieces.push(&samples[offset..offset + cut]);
        offset += cut;
    }
    pieces.push(&samples[offset..]);
    pieces
}

fn samples_are_silent(samples: &[f32]) -> bool {
    samples.chunks(SAMPLE_RATE_HZ as usize / 10).all(|window| {
        let energy = window
            .iter()
            .map(|sample| f64::from(*sample) * f64::from(*sample))
            .sum::<f64>();
        (energy / window.len() as f64).sqrt() <= f64::from(SILENCE_THRESHOLD)
    })
}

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
        let mut transcripts = Vec::new();
        for piece in split_at_pauses(&samples) {
            if samples_are_silent(piece) {
                continue;
            }
            let transcript = self.transcriber.transcribe(piece)?;
            let transcript = transcript.trim();
            if transcript.chars().any(char::is_alphanumeric) {
                transcripts.push(transcript.to_owned());
            }
        }
        if transcripts.is_empty() {
            return Err(CoreError::NoSpeech);
        }
        Ok(transcripts.join(" "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::SAMPLE_RATE_HZ;
    use std::cell::RefCell;

    struct Replies(RefCell<Vec<Result<String>>>);

    impl Transcriber for Replies {
        fn transcribe(&self, _samples: &[f32]) -> Result<String> {
            self.0.borrow_mut().remove(0)
        }
    }

    #[test]
    fn split_at_pauses_keeps_short_audio_and_bounds_long_pieces() {
        for milliseconds in [20_000, 20_100, 25_000, 40_000, 120_000] {
            let samples = vec![0.2; SAMPLE_RATE_HZ as usize * milliseconds / 1000];
            let pieces = split_at_pauses(&samples);
            assert_eq!(pieces.concat(), samples);
            assert!(pieces
                .iter()
                .all(|piece| piece.len() <= 20 * SAMPLE_RATE_HZ as usize));
            if milliseconds <= 20_000 {
                assert_eq!(pieces.len(), 1);
            }
        }
    }

    #[test]
    fn split_at_pauses_cuts_in_the_quietest_window() {
        let mut samples = vec![0.5; 40 * SAMPLE_RATE_HZ as usize];
        let quiet_start = 16 * SAMPLE_RATE_HZ as usize;
        samples[quiet_start..quiet_start + QUIET_WINDOW_SAMPLES].fill(0.0);
        let pieces = split_at_pauses(&samples);
        assert_eq!(pieces[0].len(), quiet_start + QUIET_WINDOW_SAMPLES / 2);
    }

    #[test]
    fn split_at_pauses_terminates_for_deterministic_noise() {
        let mut state = 7_u32;
        for milliseconds in (20_001..=120_000).step_by(7_919) {
            let sample_count = SAMPLE_RATE_HZ as usize * milliseconds / 1000;
            let mut samples = Vec::with_capacity(sample_count);
            for _ in 0..sample_count {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                samples.push((state as f32 / u32::MAX as f32) * 2.0 - 1.0);
            }
            let pieces = split_at_pauses(&samples);
            assert_eq!(pieces.concat(), samples);
            assert!(pieces
                .iter()
                .all(|piece| !piece.is_empty() && piece.len() <= MAX_PIECE_SAMPLES));
        }
    }

    #[test]
    fn finish_skips_silent_pieces_trims_and_joins_text() {
        let engine = Replies(RefCell::new(vec![
            Ok(" first ".into()),
            Ok(" second ".into()),
        ]));
        let session = Session::new(engine);
        let mut buffer = AudioBuffer::new();
        let mut samples = vec![0; SAMPLE_RATE_HZ as usize * 60];
        samples[..SAMPLE_RATE_HZ as usize * 10].fill(10_000);
        samples[SAMPLE_RATE_HZ as usize * 50..].fill(10_000);
        buffer.push(&samples);
        assert_eq!(session.finish(buffer).expect("transcript"), "first second");
    }

    #[test]
    fn finish_propagates_an_error_from_a_later_piece() {
        let engine = Replies(RefCell::new(vec![
            Ok("first".into()),
            Err(CoreError::Transcription("engine unavailable".into())),
        ]));
        let session = Session::new(engine);
        let mut buffer = AudioBuffer::new();
        buffer.push(&vec![10_000; SAMPLE_RATE_HZ as usize * 40]);
        assert!(matches!(
            session.finish(buffer),
            Err(CoreError::Transcription(message)) if message == "engine unavailable"
        ));
    }
}
