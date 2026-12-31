/// Every recoverable failure in the core. Messages may end up in logs, so they must never
/// contain audio, transcripts or text read from another app.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("checksum mismatch")]
    ChecksumMismatch,
    #[error("invalid audio")]
    InvalidAudio,
    #[error("no speech detected")]
    NoSpeech,
    #[error("transcription failed: {0}")]
    Transcription(String),
    #[error("synthesis failed: {0}")]
    Synthesis(String),
    #[error("model is the wrong kind")]
    WrongModelKind,
    #[error("invalid TTS settings: {0}")]
    InvalidTtsSettings(String),
    #[error("download exceeds {limit} bytes")]
    TooLarge { limit: u64 },
    #[error("download was cancelled")]
    Cancelled,
    #[error("http download error: {0}")]
    Http(String),
    #[error("download truncated: expected {expected} bytes, received {actual}")]
    Truncated { expected: u64, actual: u64 },
    #[error("model {0} is not installed")]
    ModelNotInstalled(String),
    #[error("model {0} is not in the manifest")]
    UnknownModel(String),
    #[error("invalid AI profiles: {0}")]
    InvalidProfiles(String),
}

pub type Result<T> = std::result::Result<T, CoreError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_name_the_cause() {
        let cases = [
            (
                CoreError::InvalidManifest("id is empty".into()),
                "invalid manifest: id is empty",
            ),
            (
                CoreError::Io(std::io::Error::other("disk full")),
                "i/o error: disk full",
            ),
            (CoreError::ChecksumMismatch, "checksum mismatch"),
            (
                CoreError::Transcription("engine unavailable".into()),
                "transcription failed: engine unavailable",
            ),
            (
                CoreError::TooLarge { limit: 10 },
                "download exceeds 10 bytes",
            ),
            (
                CoreError::InvalidProfiles("name is too long".into()),
                "invalid AI profiles: name is too long",
            ),
        ];
        for (error, message) in cases {
            assert_eq!(error.to_string(), message);
        }
    }

    #[test]
    fn io_errors_convert_with_question_mark() {
        fn read_missing_file() -> Result<Vec<u8>> {
            Ok(std::fs::read("/path/that/does/not/exist/wispr-core-test")?)
        }
        assert!(matches!(read_missing_file(), Err(CoreError::Io(_))));
    }
}
