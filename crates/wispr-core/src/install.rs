use crate::manifest::ModelFile;
use crate::{CoreError, Result};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const CHUNK_SIZE: usize = 64 * 1024;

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

pub(crate) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    let parent = path.parent().unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("destination has no file name"))?;
    let temp_path = parent.join(format!(".tmp-{}", name.to_string_lossy()));
    remove_stale_temp(&temp_path)?;
    let mut temp = TempFile {
        path: temp_path.clone(),
        file: Some(
            OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp_path)?,
        ),
        committed: false,
    };
    temp.file
        .as_mut()
        .ok_or_else(|| std::io::Error::other("temporary file is closed"))?
        .write_all(bytes)?;
    temp.commit(path)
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
