use crate::manifest::ModelFile;
use crate::{CoreError, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

const CHUNK_SIZE: usize = 64 * 1024;
/// Far longer than any small file takes to write.
const ABANDONED_AFTER: Duration = Duration::from_secs(60 * 60);

struct TempFile {
    path: PathBuf,
    file: Option<File>,
    committed: bool,
}

impl TempFile {
    fn close(&mut self) -> Result<()> {
        if let Some(file) = self.file.take() {
            file.sync_all()?;
        }
        Ok(())
    }

    fn commit(mut self, destination: &Path) -> Result<()> {
        self.close()?;
        fs::rename(&self.path, destination)?;
        self.committed = true;
        #[cfg(unix)]
        File::open(destination.parent().unwrap_or_else(|| Path::new(".")))?.sync_all()?;
        Ok(())
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        self.file.take();
        if !self.committed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Replaces a small file in one step. Several threads and processes may write the same one: each has
/// its own temporary file, and the last to finish wins.
pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("destination has no file name"))?;
    let prefix = format!(".tmp-{}", name.to_string_lossy());
    remove_abandoned_temps(parent, &prefix);
    let mut temp = create_unique_temp(parent, &prefix)?;
    temp.file
        .as_mut()
        .ok_or_else(|| std::io::Error::other("temporary file is closed"))?
        .write_all(bytes)?;
    temp.commit(path)
}

/// `<prefix>.<pid>.<counter>`. A name can be taken by a killed process that had the same pid.
fn create_unique_temp(dir: &Path, prefix: &str) -> Result<TempFile> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    loop {
        let count = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("{prefix}.{}.{count}", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => {
                return Ok(TempFile {
                    path,
                    file: Some(file),
                    committed: false,
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
    }
}

/// What a process left that was killed while writing. Only tidying up: a file that can't be removed
/// is in nobody's way.
fn remove_abandoned_temps(dir: &Path, prefix: &str) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let ours = name
            .to_string_lossy()
            .strip_prefix(prefix)
            .is_some_and(|rest| rest.is_empty() || is_temp_suffix(rest));
        let abandoned = ours
            && entry
                .metadata()
                .and_then(|metadata| metadata.modified())
                .is_ok_and(|modified| {
                    SystemTime::now()
                        .duration_since(modified)
                        .is_ok_and(|age| age > ABANDONED_AFTER)
                });
        if abandoned {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// `.<pid>.<counter>`, as `create_unique_temp` makes it.
fn is_temp_suffix(suffix: &str) -> bool {
    let number = |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    suffix
        .strip_prefix('.')
        .and_then(|rest| rest.split_once('.'))
        .is_some_and(|(pid, counter)| number(pid) && number(counter))
}

fn remove_stale_temp(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() || metadata.file_type().is_symlink() => {
            fs::remove_file(path)?;
            Ok(())
        }
        Ok(_) => Err(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            "temporary path is not a file",
        )
        .into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub fn install_file<R: Read>(
    mut reader: R,
    file: &ModelFile,
    dest_dir: &Path,
    on_progress: &mut dyn FnMut(u64),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let name = file.name().as_str();
    let temp_path = dest_dir.join(format!(".tmp-{name}"));
    let destination = dest_dir.join(name);
    remove_stale_temp(&temp_path)?;
    let handle = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp_path)?;
    let mut temp = TempFile {
        path: temp_path,
        file: Some(handle),
        committed: false,
    };
    let expected = file.size_bytes();
    let mut actual = 0u64;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; CHUNK_SIZE];

    loop {
        if is_cancelled() {
            return Err(CoreError::Cancelled);
        }
        let count = loop {
            match reader.read(&mut buffer) {
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                result => break result?,
            }
        };
        if count == 0 {
            break;
        }
        let count_u64 =
            u64::try_from(count).map_err(|_| CoreError::TooLarge { limit: expected })?;
        let next = actual
            .checked_add(count_u64)
            .ok_or(CoreError::TooLarge { limit: expected })?;
        if next > expected {
            return Err(CoreError::TooLarge { limit: expected });
        }
        let output = temp
            .file
            .as_mut()
            .ok_or_else(|| std::io::Error::other("temporary file is closed"))?;
        output.write_all(&buffer[..count])?;
        hasher.update(&buffer[..count]);
        actual = next;
        on_progress(count_u64);
    }

    if actual < expected {
        return Err(CoreError::Truncated { expected, actual });
    }
    let digest = hasher.finalize();
    let actual_hash = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    if actual_hash != file.sha256().as_str() {
        return Err(CoreError::ChecksumMismatch);
    }
    temp.commit(&destination)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .expect("read dir")
            .map(|entry| entry.expect("entry").file_name().to_string_lossy().into())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn writers_at_the_same_time_all_succeed_and_never_mix() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("settings.json");
        std::thread::scope(|scope| {
            for writer in 0..8u8 {
                let path = &path;
                scope.spawn(move || {
                    for _ in 0..25 {
                        atomic_write(path, &[writer; 4096]).expect("write");
                        let read = fs::read(path).expect("read");
                        assert_eq!(read.len(), 4096);
                        assert!(read.iter().all(|byte| *byte == read[0]), "mixed");
                    }
                });
            }
        });
        assert_eq!(names(dir.path()), ["settings.json"]);
    }

    #[test]
    fn a_failed_write_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let path = dir.path().join("taken");
        fs::create_dir(&path).expect("a directory in the way");
        assert!(atomic_write(&path, b"x").is_err());
        assert_eq!(names(dir.path()), ["taken"]);
    }

    /// Android may kill a process between creating and renaming.
    #[test]
    fn what_a_killed_writer_left_goes_later_but_a_writer_at_work_is_left_alone() {
        let dir = tempfile::tempdir().expect("temp dir");
        let old = SystemTime::now() - Duration::from_secs(2 * 60 * 60);
        for (name, stale) in [
            (".tmp-a.json", true),
            (".tmp-a.json.77.0", true),
            (".tmp-a.json.78.0", false),
            (".tmp-a.jsonl.77.0", true),
            (".tmp-a.json.backup", true),
            (".tmp-a.json.77", true),
            (".tmp-a.json.77.", true),
            (".tmp-a.json.77.x", true),
            (".tmp-a.json.+7.0", true),
            (".tmp-a.json.77.0.1", true),
        ] {
            let file = File::create(dir.path().join(name)).expect("create");
            if stale {
                file.set_modified(old).expect("age");
            }
        }
        atomic_write(&dir.path().join("a.json"), b"x").expect("write");
        assert_eq!(
            names(dir.path()),
            [
                ".tmp-a.json.+7.0",
                ".tmp-a.json.77",
                ".tmp-a.json.77.",
                ".tmp-a.json.77.0.1",
                ".tmp-a.json.77.x",
                ".tmp-a.json.78.0",
                ".tmp-a.json.backup",
                ".tmp-a.jsonl.77.0",
                "a.json"
            ]
        );
    }
}
