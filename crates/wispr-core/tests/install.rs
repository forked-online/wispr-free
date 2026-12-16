use sha2::Digest;
use std::cell::Cell;
use std::io::{self, Read};
use std::path::Path;
use wispr_core::error::CoreError;
use wispr_core::install::install_file;
use wispr_core::manifest::{ModelFile, ModelManifest};

fn model_file(name: &str, content: &[u8]) -> ModelFile {
    let digest = sha2::Sha256::digest(content)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    let json = serde_json::json!({
        "version": 1,
        "models": [{
            "id": "test-model",
            "tier": "lite",
            "languages": ["en"],
            "license": "test",
            "attribution": "test",
            "recommend_min_ram_bytes": 0,
            "engine": {"type":"moonshine-v2", "encoder":name, "merged_decoder":name, "tokens":name},
            "files": [{
                "name":name,
                "url":"https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/file",
                "sha256":digest,
                "size_bytes":content.len()
            }]
        }]
    });
    ModelManifest::parse(&json.to_string())
        .expect("valid manifest")
        .models()[0]
        .files()[0]
        .clone()
}

fn install<R: Read>(
    reader: R,
    file: &ModelFile,
    dir: &Path,
    progress: &mut dyn FnMut(u64),
    cancelled: &dyn Fn() -> bool,
) -> wispr_core::Result<()> {
    install_file(reader, file, dir, progress, cancelled)
}

fn temp_entries(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir)
        .expect("read destination")
        .map(|entry| {
            entry
                .expect("entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .filter(|name| name.starts_with(".tmp-"))
        .collect()
}

#[test]
fn writes_verified_bytes_and_reports_each_chunk() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bytes = vec![42; 70 * 1024];
    let file = model_file("model.bin", &bytes);
    let mut chunks = Vec::new();
    install(
        bytes.as_slice(),
        &file,
        dir.path(),
        &mut |n| chunks.push(n),
        &|| false,
    )
    .expect("install");
    assert_eq!(
        std::fs::read(dir.path().join("model.bin")).expect("installed bytes"),
        bytes
    );
    assert_eq!(chunks.iter().sum::<u64>(), file.size_bytes());
    assert!(chunks.iter().all(|n| *n <= 64 * 1024));
    assert!(temp_entries(dir.path()).is_empty());
}

#[test]
fn checksum_failure_removes_temp_and_preserves_existing_file() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join("model.bin"), b"existing").expect("existing file");
    let file = model_file("model.bin", b"expected");
    let error =
        install(&b"wrong!!!"[..], &file, dir.path(), &mut |_| {}, &|| false).expect_err("checksum");
    assert!(matches!(error, CoreError::ChecksumMismatch));
    assert_eq!(
        std::fs::read(dir.path().join("model.bin")).expect("existing bytes"),
        b"existing"
    );
    assert!(temp_entries(dir.path()).is_empty());
}

#[test]
fn oversize_stream_stops_at_limit_and_cleans_up() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = model_file("model.bin", b"x");
    let error =
        install(io::repeat(0), &file, dir.path(), &mut |_| {}, &|| false).expect_err("too large");
    assert!(matches!(error, CoreError::TooLarge { .. }));
    assert!(temp_entries(dir.path()).is_empty());
}

#[test]
fn truncated_stream_cleans_up() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = model_file("model.bin", b"expected");
    let error =
        install(&b"short"[..], &file, dir.path(), &mut |_| {}, &|| false).expect_err("truncated");
    assert!(matches!(
        error,
        CoreError::Truncated {
            expected: 8,
            actual: 5
        }
    ));
    assert!(temp_entries(dir.path()).is_empty());
}

#[test]
fn cancellation_after_first_chunk_cleans_up() {
    let dir = tempfile::tempdir().expect("temp dir");
    let bytes = vec![42; 128 * 1024];
    let file = model_file("model.bin", &bytes);
    let calls = Cell::new(0);
    let error = install(bytes.as_slice(), &file, dir.path(), &mut |_| {}, &|| {
        calls.set(calls.get() + 1);
        calls.get() > 1
    })
    .expect_err("cancelled");
    assert!(matches!(error, CoreError::Cancelled));
    assert!(temp_entries(dir.path()).is_empty());
}

struct FailsAfter<R> {
    inner: R,
    remaining: usize,
}
impl<R: Read> Read for FailsAfter<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.remaining == 0 {
            return Err(io::Error::other("stream failed"));
        }
        let length = buf.len().min(self.remaining);
        let count = self.inner.read(&mut buf[..length])?;
        self.remaining -= count;
        Ok(count)
    }
}

#[test]
fn reader_error_midstream_cleans_up() {
    let dir = tempfile::tempdir().expect("temp dir");
    let file = model_file("model.bin", &vec![1; 100_000]);
    let reader = FailsAfter {
        inner: io::repeat(1),
        remaining: 70_000,
    };
    assert!(matches!(
        install(reader, &file, dir.path(), &mut |_| {}, &|| false),
        Err(CoreError::Io(_))
    ));
    assert!(temp_entries(dir.path()).is_empty());
}

#[test]
fn stale_temp_file_is_replaced() {
    let dir = tempfile::tempdir().expect("temp dir");
    std::fs::write(dir.path().join(".tmp-model.bin"), b"stale").expect("stale temp");
    let file = model_file("model.bin", b"good");
    install(&b"good"[..], &file, dir.path(), &mut |_| {}, &|| false).expect("install");
    assert_eq!(
        std::fs::read(dir.path().join("model.bin")).expect("result"),
        b"good"
    );
    assert!(temp_entries(dir.path()).is_empty());
}

#[cfg(unix)]
#[test]
fn temp_symlink_is_removed_without_following_it() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().expect("temp dir");
    let outside = tempfile::tempdir().expect("outside dir");
    let target = outside.path().join("target");
    std::fs::write(&target, b"outside").expect("outside target");
    symlink(&target, dir.path().join(".tmp-model.bin")).expect("temp symlink");
    let file = model_file("model.bin", b"safe");
    install(&b"safe"[..], &file, dir.path(), &mut |_| {}, &|| false).expect("install");
    assert_eq!(std::fs::read(target).expect("target unchanged"), b"outside");
}
