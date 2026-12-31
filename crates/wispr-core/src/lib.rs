#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

pub mod audio;
#[cfg(feature = "bench")]
pub mod bench;
pub mod catalog;
pub mod compare;
pub mod download;
pub mod error;
pub mod huggingface;
pub mod insertion;
pub mod install;
#[cfg(feature = "sherpa")]
mod kokoro_lexicon;
pub mod manifest;
pub mod profiles;
pub mod rewrite;
#[cfg(feature = "sherpa")]
pub mod sherpa;
#[cfg(feature = "sherpa")]
pub mod sherpa_tts;
pub mod store;
#[cfg(feature = "sherpa")]
mod supertonic_text;
pub mod text;
#[cfg(feature = "tinyasr")]
pub mod tinyasr_stt;
pub mod transcribe;
pub mod tts_compare;
pub mod tts_prefs;
pub mod tts_speakers;
pub mod tts_text;

pub use error::{CoreError, Result};
