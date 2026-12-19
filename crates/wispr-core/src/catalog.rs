//! The online model list. It is fetched only when the user opens the catalog or taps Refresh,
//! is not signed (see KNOWN-GAPS), and goes through the same checks as the bundled list. It is
//! used only when its `revision` is higher than the list the app already has.
use crate::manifest::{ModelManifest, MAX_MANIFEST_BYTES};
use crate::{CoreError, Result};
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use std::time::Duration;

pub const CATALOG_URL: &str =
    "https://raw.githubusercontent.com/forked-online/wispr-free/main/crates/wispr-core/assets/models.json";
const TIMEOUT: Duration = Duration::from_secs(15);

/// Downloads the list from GitHub: HTTPS only, no redirects, 15 s in total, at most 1 MiB.
pub fn fetch() -> Result<String> {
    fetch_from(CATALOG_URL, false)
}

fn fetch_from(url: &str, allow_http: bool) -> Result<String> {
    let max_bytes = u64::try_from(MAX_MANIFEST_BYTES).map_err(|_| too_large())?;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(!allow_http)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(TIMEOUT))
        .build()
        .into();
    let response = agent.get(url).call().map_err(|error| http(&error))?;
    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        return Err(CoreError::Http(format!(
            "model list returned status {status}"
        )));
    }
    let content_length = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if content_length.is_some_and(|length| length > max_bytes) {
        return Err(too_large());
    }
    response
        .into_body()
        .into_with_config()
        .limit(max_bytes)
        .read_to_string()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => too_large(),
            error => http(&error),
        })
}

fn too_large() -> CoreError {
    CoreError::TooLarge {
        limit: u64::try_from(MAX_MANIFEST_BYTES).unwrap_or(u64::MAX),
    }
}

/// Never formats the ureq error itself, in line with `download.rs`.
fn http(error: &ureq::Error) -> CoreError {
    let cause = match error {
        ureq::Error::Timeout(_) => "timed out",
        ureq::Error::HostNotFound => "host not found",
        ureq::Error::ConnectionFailed => "connection failed",
        ureq::Error::Io(_) => "connection error",
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "secure connection failed",
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => "redirect refused",
        _ => "request failed",
    };
    CoreError::Http(format!("model list: {cause}"))
}

/// The list to show at start: the cached one when it is newer than the bundled one. A cache
/// that can't be read or checked is an error; the caller reports it and uses `bundled`.
pub fn load(bundled: ModelManifest, cache: &Path) -> Result<ModelManifest> {
    let metadata = match fs::symlink_metadata(cache) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(bundled),
        Err(error) => return Err(error.into()),
    };
    if !metadata.is_file() {
        return Err(CoreError::InvalidManifest(
            "cached list is not a file".into(),
        ));
    }
    let max_bytes = u64::try_from(MAX_MANIFEST_BYTES).map_err(|_| too_large())?;
    let mut json = String::new();
    File::open(cache)?
        .take(max_bytes + 1)
        .read_to_string(&mut json)?;
    let cached = ModelManifest::parse_fetched(&json)?;
    Ok(if cached.revision() > bundled.revision() {
        cached
    } else {
        bundled
    })
}

/// Checks a fetched list. Returns it, after caching it, only when it is newer than `current`.
pub fn refresh(
    current: &ModelManifest,
    cache: &Path,
    fetched: &str,
) -> Result<Option<ModelManifest>> {
    let fetched = ModelManifest::parse_fetched(fetched)?;
    if fetched.revision() <= current.revision() {
        return Ok(None);
    }
    if let Some(parent) = cache.parent() {
        fs::create_dir_all(parent)?;
    }
    crate::install::atomic_write(cache, fetched.to_json()?.as_bytes())?;
    Ok(Some(fetched))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::net::TcpListener;
    use std::thread;

    fn serve(head: String, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let mut request = [0u8; 1024];
            let _ = stream.read(&mut request).expect("request");
            stream.write_all(head.as_bytes()).expect("head");
            // The client may hang up once it has seen enough.
            let _ = stream.write_all(&body);
        });
        format!("http://{address}/models.json")
    }

    fn ok(body: &[u8]) -> String {
        serve(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            ),
            body.to_vec(),
        )
    }

    #[test]
    fn reads_a_small_body() {
        assert_eq!(fetch_from(&ok(b"{}"), true).expect("body"), "{}");
    }

    #[test]
    fn refuses_a_declared_or_streamed_body_over_one_mib() {
        let big = vec![b' '; MAX_MANIFEST_BYTES + 1];
        assert!(matches!(
            fetch_from(&ok(&big), true),
            Err(CoreError::TooLarge { .. })
        ));
        let streamed = serve("HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n".into(), big);
        assert!(matches!(
            fetch_from(&streamed, true),
            Err(CoreError::TooLarge { .. })
        ));
    }

    #[test]
    fn refuses_redirects_errors_plain_http_and_offline() {
        let redirect = serve(
            "HTTP/1.1 302 Found\r\nLocation: https://example.com/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            Vec::new(),
        );
        assert!(matches!(
            fetch_from(&redirect, true),
            Err(CoreError::Http(_))
        ));
        let missing = serve(
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            Vec::new(),
        );
        assert!(matches!(
            fetch_from(&missing, true),
            Err(CoreError::Http(_))
        ));
        assert!(matches!(
            fetch_from(&ok(b"{}"), false),
            Err(CoreError::Http(_))
        ));
        let closed = TcpListener::bind("127.0.0.1:0").expect("listener");
        let offline = format!(
            "http://{}/models.json",
            closed.local_addr().expect("address")
        );
        drop(closed);
        assert!(matches!(
            fetch_from(&offline, true),
            Err(CoreError::Http(_))
        ));
    }

    #[test]
    fn the_url_is_this_repository_over_https() {
        assert!(CATALOG_URL
            .starts_with("https://raw.githubusercontent.com/forked-online/wispr-free/main/"));
    }
}
