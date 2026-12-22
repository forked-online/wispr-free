use crate::install::install_file;
use crate::manifest::{ModelEntry, ModelFile};
use crate::{CoreError, Result};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use ureq::{Agent, Body};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(30);
const STALL_TIMEOUT: Duration = Duration::from_secs(30);

fn agent(allow_http: bool, stall_timeout: Duration) -> Agent {
    Agent::config_builder()
        .https_only(!allow_http)
        .http_status_as_error(false)
        .max_redirects(5)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(RESPONSE_TIMEOUT))
        .timeout_per_read(Some(stall_timeout))
        .build()
        .into()
}

fn host_of(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or("unknown host")
        .split(['/', '?', '#'])
        .next()
        .filter(|host| !host.is_empty())
        .unwrap_or("unknown host")
}

/// Never formats the error itself: some variants contain the URL, and CDN URLs carry signatures.
fn transport_cause(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => "timed out".into(),
        ureq::Error::HostNotFound => "host not found".into(),
        ureq::Error::ConnectionFailed => "connection failed".into(),
        ureq::Error::Io(error) => format!("connection error ({})", error.kind()),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "secure connection failed".into(),
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => "redirect failed".into(),
        _ => "request failed".into(),
    }
}

fn open_url(url: &str, http_agent: &Agent) -> Result<(Body, Option<u64>)> {
    let response = http_agent.get(url).call().map_err(|error| {
        CoreError::Http(format!("{}: {}", host_of(url), transport_cause(&error)))
    })?;
    if !response.status().is_success() {
        return Err(CoreError::Http(format!(
            "{} returned status {}",
            host_of(url),
            response.status().as_u16()
        )));
    }
    let length = response
        .headers()
        .get("content-length")
        .map(|value| {
            value
                .to_str()
                .map_err(|_| {
                    CoreError::Http(format!("{} sent invalid Content-Length", host_of(url)))
                })?
                .parse::<u64>()
                .map_err(|_| {
                    CoreError::Http(format!("{} sent invalid Content-Length", host_of(url)))
                })
        })
        .transpose()?;
    Ok((response.into_body(), length))
}

struct PartialDirectory {
    path: PathBuf,
    committed: bool,
}

impl Drop for PartialDirectory {
    fn drop(&mut self) {
        if !self.committed {
            let _ = remove_path_without_following_symlink(&self.path);
        }
    }
}

pub(crate) fn remove_path_without_following_symlink(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.file_type().is_symlink() || meta.is_file() => {
            fs::remove_file(path).map_err(Into::into)
        }
        Ok(meta) if meta.is_dir() => fs::remove_dir_all(path).map_err(Into::into),
        Ok(_) => Err(std::io::Error::other("unsupported path type").into()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn sync_directory(path: &Path) -> Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

pub(crate) fn model_directory_complete(entry: &ModelEntry, dir: &Path) -> bool {
    if !fs::symlink_metadata(dir)
        .is_ok_and(|metadata| metadata.is_dir() && !metadata.file_type().is_symlink())
    {
        return false;
    }
    entry.files().iter().all(|model_file| {
        let path = dir.join(model_file.name().as_str());
        fs::symlink_metadata(path)
            .is_ok_and(|metadata| metadata.is_file() && metadata.len() == model_file.size_bytes())
    })
}

fn publish_directory(
    entry: &ModelEntry,
    models_dir: &Path,
    partial: &mut PartialDirectory,
) -> Result<()> {
    let destination = models_dir.join(entry.id().as_str());
    if fs::symlink_metadata(&destination).is_err() {
        fs::rename(&partial.path, &destination)?;
        partial.committed = true;
        sync_directory(models_dir)?;
        return Ok(());
    }
    if model_directory_complete(entry, &destination) {
        remove_path_without_following_symlink(&partial.path)?;
        partial.committed = true;
        return Ok(());
    }

    let old = models_dir.join(format!("{}.old", entry.id()));
    remove_path_without_following_symlink(&old)?;
    fs::rename(&destination, &old)?;
    if let Err(error) = fs::rename(&partial.path, &destination) {
        if let Err(rollback_error) = fs::rename(&old, &destination) {
            return Err(CoreError::Io(std::io::Error::other(format!(
                "publish failed: {error}; restoring previous model failed: {rollback_error}"
            ))));
        }
        return Err(error.into());
    }
    partial.committed = true;
    sync_directory(models_dir)?;
    remove_path_without_following_symlink(&old)?;
    Ok(())
}

/// `download_model` with another way to open each file; the app's tests serve files from memory.
pub fn download_with_opener<F>(
    entry: &ModelEntry,
    models_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
    is_cancelled: &dyn Fn() -> bool,
    mut opener: F,
) -> Result<()>
where
    F: FnMut(&ModelFile) -> Result<(Box<dyn Read>, Option<u64>)>,
{
    let destination = models_dir.join(entry.id().as_str());
    if model_directory_complete(entry, &destination) {
        return Ok(());
    }
    fs::create_dir_all(models_dir)?;
    let partial_path = models_dir.join(format!("{}.partial", entry.id()));
    remove_path_without_following_symlink(&partial_path)?;
    fs::create_dir(&partial_path)?;
    let mut partial = PartialDirectory {
        path: partial_path,
        committed: false,
    };

    let total = entry.files().iter().try_fold(0u64, |sum, file| {
        sum.checked_add(file.size_bytes())
            .ok_or(CoreError::TooLarge { limit: u64::MAX })
    })?;
    let mut done = 0u64;
    for model_file in entry.files() {
        if is_cancelled() {
            return Err(CoreError::Cancelled);
        }
        let (reader, content_length) = opener(model_file)?;
        if content_length.is_some_and(|length| length != model_file.size_bytes()) {
            return Err(CoreError::Http(format!(
                "{} sent Content-Length that differs from the manifest",
                host_of(model_file.url().as_str())
            )));
        }
        install_file(
            reader,
            model_file,
            &partial.path,
            &mut |delta| {
                done += delta;
                on_progress(done, total);
            },
            is_cancelled,
        )?;
    }
    crate::install::atomic_write(
        &partial.path.join(crate::store::ENTRY_FILE),
        entry.to_json()?.as_bytes(),
    )?;
    sync_directory(&partial.path)?;
    publish_directory(entry, models_dir, &mut partial)
}

pub fn download_model(
    entry: &ModelEntry,
    models_dir: &Path,
    on_progress: &mut dyn FnMut(u64, u64),
    is_cancelled: &dyn Fn() -> bool,
) -> Result<()> {
    let client = agent(false, STALL_TIMEOUT);
    download_with_opener(entry, models_dir, on_progress, is_cancelled, |file| {
        let (body, length) = open_url(file.url().as_str(), &client)?;
        Ok((Box::new(body.into_reader()), length))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;

    fn entry(bytes: &[u8]) -> ModelEntry {
        let digest = Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let manifest = crate::manifest::ModelManifest::parse(
            &serde_json::json!({"version":1,"models":[{
                "id":"download-test","tier":"lite","languages":["en"],"license":"test","attribution":"test",
                "recommend_min_ram_bytes":0,
                "engine":{"type":"moonshine-v2","encoder":"model.bin","merged_decoder":"model.bin","tokens":"model.bin"},
                "files":[{"name":"model.bin","url":"https://huggingface.co/example/model/resolve/0123456789abcdef0123456789abcdef01234567/model.bin","sha256":digest,"size_bytes":bytes.len()}]
            }]})
            .to_string(),
        )
        .expect("valid test entry");
        manifest.models()[0].clone()
    }

    fn local_server(status: &'static str, body: &'static [u8]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).expect("request");
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .expect("header");
            stream.write_all(body).expect("body");
        });
        format!("http://{address}/file")
    }

    fn test_opener(url: String) -> impl FnMut(&ModelFile) -> Result<(Box<dyn Read>, Option<u64>)> {
        test_opener_with_timeout(url, Duration::from_secs(1))
    }

    fn test_opener_with_timeout(
        url: String,
        timeout: Duration,
    ) -> impl FnMut(&ModelFile) -> Result<(Box<dyn Read>, Option<u64>)> {
        let client = agent(true, timeout);
        move |_| {
            let (body, length) = open_url(&url, &client)?;
            Ok((Box::new(body.into_reader()), length))
        }
    }

    #[test]
    fn downloads_local_http_body_and_reports_total_progress() {
        let bytes = b"fixed model bytes";
        let url = local_server("200 OK", bytes);
        let model = entry(bytes);
        let dir = tempfile::tempdir().expect("temp dir");
        let mut progress = Vec::new();
        download_with_opener(
            &model,
            dir.path(),
            &mut |done, total| progress.push((done, total)),
            &|| false,
            test_opener(url),
        )
        .expect("download");
        assert_eq!(
            fs::read(dir.path().join("download-test/model.bin")).expect("installed"),
            bytes
        );
        let saved = fs::read_to_string(
            dir.path()
                .join("download-test")
                .join(crate::store::ENTRY_FILE),
        )
        .expect("entry saved next to the files");
        assert_eq!(
            ModelEntry::parse(&saved).expect("saved entry parses"),
            model
        );
        assert_eq!(
            progress.last(),
            Some(&(bytes.len() as u64, bytes.len() as u64))
        );
    }

    #[test]
    fn http_status_error_leaves_no_model_directory() {
        let url = local_server("404 Not Found", b"missing");
        let model = entry(b"expected");
        let dir = tempfile::tempdir().expect("temp dir");
        let result = download_with_opener(
            &model,
            dir.path(),
            &mut |_, _| {},
            &|| false,
            test_opener(url),
        );
        assert!(matches!(result, Err(CoreError::Http(_))));
        assert!(!dir.path().join("download-test").exists());
        assert!(!dir.path().join("download-test.partial").exists());
    }

    #[test]
    fn wrong_content_length_fails_before_creating_a_file() {
        let url = local_server("200 OK", b"short");
        let model = entry(b"expected");
        let dir = tempfile::tempdir().expect("temp dir");
        let result = download_with_opener(&model, dir.path(), &mut |_, _| {}, &|| false, |file| {
            let client = agent(true, Duration::from_secs(1));
            let (body, _) = open_url(&url, &client)?;
            Ok((Box::new(body.into_reader()), Some(file.size_bytes() + 1)))
        });
        assert!(matches!(result, Err(CoreError::Http(_))));
        assert!(!dir.path().join("download-test.partial/model.bin").exists());
    }

    #[test]
    fn truncated_body_removes_partial_directory() {
        let url = local_server("200 OK", b"short");
        let model = entry(b"expected longer");
        let dir = tempfile::tempdir().expect("temp dir");
        let result = download_with_opener(&model, dir.path(), &mut |_, _| {}, &|| false, |file| {
            let client = agent(true, Duration::from_secs(1));
            let (body, _) = open_url(&url, &client)?;
            Ok((Box::new(body.into_reader()), Some(file.size_bytes())))
        });
        assert!(result.is_err());
        assert!(!dir.path().join("download-test.partial").exists());
    }

    #[test]
    fn cancel_after_received_chunk_removes_partial_directory() {
        let bytes = vec![7u8; 160 * 1024];
        let model = entry(&bytes);
        let dir = tempfile::tempdir().expect("temp dir");
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let first_chunk = vec![7u8; 64 * 1024];
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).expect("request");
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                160 * 1024
            )
            .expect("header");
            stream.write_all(&first_chunk).expect("first chunk");
            thread::sleep(Duration::from_millis(250));
        });
        let calls = std::cell::Cell::new(0usize);
        let result = download_with_opener(
            &model,
            dir.path(),
            &mut |_, _| calls.set(calls.get() + 1),
            &|| calls.get() > 0,
            test_opener_with_timeout(format!("http://{address}/file"), Duration::from_secs(1)),
        );
        assert!(matches!(result, Err(CoreError::Cancelled)));
        assert!(!dir.path().join("download-test").exists());
        assert!(!dir.path().join("download-test.partial").exists());
    }

    #[test]
    fn stalled_response_times_out_and_cleans_partial_directory() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).expect("request");
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8\r\n\r\n")
                .expect("header");
            thread::sleep(Duration::from_millis(250));
            let _ = stream.write_all(b"expected");
        });
        let model = entry(b"expected");
        let dir = tempfile::tempdir().expect("temp dir");
        let result = download_with_opener(
            &model,
            dir.path(),
            &mut |_, _| {},
            &|| false,
            test_opener_with_timeout(format!("http://{address}/file"), Duration::from_millis(50)),
        );
        assert!(matches!(result, Err(CoreError::Io(_))));
        assert!(!dir.path().join("download-test.partial").exists());
    }

    #[test]
    fn corrupt_existing_model_is_replaced_only_after_verified_download() {
        let bytes = b"replacement bytes";
        let url = local_server("200 OK", bytes);
        let model = entry(bytes);
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir(dir.path().join("download-test")).expect("old model");
        fs::write(dir.path().join("download-test/model.bin"), b"corrupt").expect("corrupt file");
        download_with_opener(
            &model,
            dir.path(),
            &mut |_, _| {},
            &|| false,
            test_opener(url),
        )
        .expect("replace");
        assert_eq!(
            fs::read(dir.path().join("download-test/model.bin")).expect("new bytes"),
            bytes
        );
        assert!(!dir.path().join("download-test.old").exists());
    }

    #[test]
    fn failed_replacement_preserves_existing_model() {
        let model = entry(b"expected replacement");
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir(dir.path().join("download-test")).expect("old model");
        fs::write(dir.path().join("download-test/model.bin"), b"old").expect("old file");
        let result = download_with_opener(&model, dir.path(), &mut |_, _| {}, &|| false, |_| {
            Ok((Box::new(&b"wrong replacement!!!"[..]), None))
        });
        assert!(matches!(result, Err(CoreError::ChecksumMismatch)));
        assert_eq!(
            fs::read(dir.path().join("download-test/model.bin")).expect("preserved"),
            b"old"
        );
    }

    #[test]
    fn complete_existing_model_skips_network() {
        let bytes = b"already installed";
        let model = entry(bytes);
        let dir = tempfile::tempdir().expect("temp dir");
        fs::create_dir(dir.path().join("download-test")).expect("model dir");
        fs::write(dir.path().join("download-test/model.bin"), bytes).expect("model file");
        let result = download_with_opener(&model, dir.path(), &mut |_, _| {}, &|| false, |_| {
            Err(CoreError::Http("opener should not run".into()))
        });
        assert!(result.is_ok());
    }

    #[test]
    fn production_http_agent_refuses_plain_http() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        let url = format!("http://{}/file", listener.local_addr().expect("address"));
        let error = open_url(&url, &agent(false, STALL_TIMEOUT)).expect_err("http refused");
        assert!(matches!(error, CoreError::Http(_)));
    }

    #[test]
    fn transport_errors_name_the_cause_without_leaking_the_url() {
        let address = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
            listener.local_addr().expect("address")
        };
        let url = format!("http://{address}/file?signature=secret");
        let message = open_url(&url, &agent(true, STALL_TIMEOUT))
            .expect_err("nothing is listening")
            .to_string();
        assert!(message.contains("connection"), "{message}");
        assert!(!message.contains("secret"), "{message}");
    }
}
