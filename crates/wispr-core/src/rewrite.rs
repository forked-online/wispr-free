use crate::profiles::Profile;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fmt;
use std::path::Path;
use std::time::Duration;

/// Total time a request may take, including reading the response body.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);
/// Biggest chat reply we read into memory.
pub const MAX_RESPONSE_BYTES: u64 = 64 * 1024;
/// Biggest model list we read into memory.
pub const MAX_MODEL_LIST_BYTES: u64 = 2 * 1024 * 1024;
/// Generate sends only the end of the field's current text.
pub const MAX_CONTEXT_CHARS: usize = 2000;

pub const BASE_SYSTEM_PROMPT: &str = "Write only the message text. No quotes, no preface. Keep the user's meaning; never invent facts, names, dates or numbers.";
const GENERATE_MODE: &str = "Mode: Generate. Turn the user's spoken instruction into the message to send. The current text of the message field, if any, is context only.";
const POLISH_MODE: &str = "Mode: Polish. Rewrite the user's spoken message in the profile's style.";
const SESSION_FILE: &str = "ai-session";
const SESSION_BYTES: usize = 64;

/// A supported chat provider. Serialized names are the JSON contract with the UI.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum Provider {
    #[serde(rename = "openrouter")]
    OpenRouter,
    #[serde(rename = "opencode-go")]
    OpenCodeGo,
}

impl Provider {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::OpenRouter => "openrouter",
            Self::OpenCodeGo => "opencode-go",
        }
    }

    pub fn base_url(&self) -> &'static str {
        match self {
            Self::OpenRouter => "https://openrouter.ai/api/v1",
            Self::OpenCodeGo => "https://opencode.ai/inference/go/v1",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Generate,
    Polish,
}

/// Plain failure kinds; the card turns them into words. No variant carries the key,
/// the spoken text, the field's text or a provider's error message.
#[derive(Clone, Debug, Eq, PartialEq, thiserror::Error)]
pub enum RewriteError {
    #[error("AI writing is off")]
    Disabled,
    #[error("no API key")]
    NoKey,
    #[error("the API key was rejected")]
    BadKey,
    #[error("offline")]
    Offline,
    #[error("timed out")]
    Timeout,
    #[error("provider returned status {0}")]
    Provider(u16),
    #[error("empty answer")]
    Empty,
    #[error("response exceeds {limit} bytes")]
    TooLarge { limit: u64 },
}

/// No `Debug` output may contain the API key or the user's text.
pub struct Request {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl fmt::Debug for Request {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let headers: Vec<(&str, &str)> = self
            .headers
            .iter()
            .map(|(name, value)| {
                let shown = if name.eq_ignore_ascii_case("authorization") {
                    "<redacted>"
                } else {
                    value.as_str()
                };
                (name.as_str(), shown)
            })
            .collect();
        formatter
            .debug_struct("Request")
            .field("url", &self.url)
            .field("headers", &headers)
            .field("body_bytes", &self.body.len())
            .finish()
    }
}

fn user_agent() -> String {
    format!("wispr-free/{}", env!("CARGO_PKG_VERSION"))
}

fn take_head(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn take_tail(text: &str, max_chars: usize) -> &str {
    let count = text.chars().count();
    if count <= max_chars {
        return text;
    }
    text.char_indices()
        .nth(count - max_chars)
        .map_or(text, |(index, _)| &text[index..])
}

fn system_prompt(profile: &Profile, mode: Mode) -> String {
    let mut parts = vec![BASE_SYSTEM_PROMPT.to_owned()];
    let guardrails = profile.guardrails.trim();
    if !guardrails.is_empty() {
        parts.push(take_head(guardrails, crate::profiles::MAX_PROMPT_CHARS));
    }
    parts.push(
        match mode {
            Mode::Generate => GENERATE_MODE,
            Mode::Polish => POLISH_MODE,
        }
        .to_owned(),
    );
    parts.join("\n\n")
}

fn user_message(mode: Mode, spoken: &str, context: &str) -> String {
    let spoken = spoken.trim();
    match mode {
        Mode::Generate => {
            let mut message = format!("Instruction: {spoken}");
            let context = take_tail(context, MAX_CONTEXT_CHARS);
            if !context.trim().is_empty() {
                message.push_str("\n\nCurrent message field (context only):\n");
                message.push_str(context);
            }
            message
        }
        Mode::Polish => spoken.to_owned(),
    }
}

fn chat_url(base: &str) -> String {
    format!("{}/chat/completions", base.trim_end_matches('/'))
}

fn models_url(base: &str) -> String {
    format!("{}/models", base.trim_end_matches('/'))
}

#[allow(clippy::too_many_arguments)]
fn build_request_at(
    base: &str,
    provider: Provider,
    key: &str,
    session: &str,
    profile: &Profile,
    mode: Mode,
    spoken: &str,
    context: &str,
) -> Request {
    let mut headers = vec![
        ("Authorization".to_owned(), format!("Bearer {key}")),
        ("Content-Type".to_owned(), "application/json".to_owned()),
    ];
    if provider == Provider::OpenCodeGo {
        headers.push(("User-Agent".to_owned(), user_agent()));
        headers.push(("x-opencode-session".to_owned(), session.to_owned()));
    }
    let mut payload = serde_json::Map::new();
    if let Some(model) = profile
        .model
        .as_deref()
        .map(str::trim)
        .filter(|model| !model.is_empty())
    {
        payload.insert("model".to_owned(), Value::String(model.to_owned()));
    }
    payload.insert(
        "messages".to_owned(),
        json!([
            {"role": "system", "content": system_prompt(profile, mode)},
            {"role": "user", "content": user_message(mode, spoken, context)},
        ]),
    );
    Request {
        url: chat_url(base),
        headers,
        body: Value::Object(payload).to_string(),
    }
}

/// Pure request builder. It sends no temperature, so the provider's default is used.
pub fn build_request(
    provider: Provider,
    key: &str,
    session: &str,
    profile: &Profile,
    mode: Mode,
    spoken: &str,
    context: &str,
) -> Request {
    build_request_at(
        provider.base_url(),
        provider,
        key,
        session,
        profile,
        mode,
        spoken,
        context,
    )
}

fn build_models_request_at(base: &str, provider: Provider, key: &str) -> Request {
    let mut headers = vec![("Accept".to_owned(), "application/json".to_owned())];
    let key = key.trim();
    if !key.is_empty() {
        headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
    }
    if provider == Provider::OpenCodeGo {
        headers.push(("User-Agent".to_owned(), user_agent()));
    }
    Request {
        url: models_url(base),
        headers,
        body: String::new(),
    }
}

/// Only called on a 2xx response body. An error object inside is reported as
/// `Provider(code if the body names an HTTP code, else 200)`; its message is never used.
pub fn parse_response(bytes: &[u8]) -> Result<String, RewriteError> {
    if u64::try_from(bytes.len()).is_ok_and(|length| length > MAX_RESPONSE_BYTES) {
        return Err(RewriteError::TooLarge {
            limit: MAX_RESPONSE_BYTES,
        });
    }
    let value: Value = serde_json::from_slice(bytes).map_err(|_| RewriteError::Empty)?;
    if let Some(error) = value.get("error") {
        let status = error
            .get("code")
            .and_then(Value::as_u64)
            .and_then(|code| u16::try_from(code).ok())
            .filter(|code| (100..=599).contains(code))
            .unwrap_or(200);
        return Err(RewriteError::Provider(status));
    }
    let content = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
        .and_then(|message| message.get("content"))
        .and_then(Value::as_str)
        .map(str::trim)
        .unwrap_or("");
    if content.is_empty() {
        Err(RewriteError::Empty)
    } else {
        Ok(content.to_owned())
    }
}

fn parse_models(provider: Provider, bytes: &[u8]) -> Result<Vec<String>, RewriteError> {
    #[derive(Deserialize)]
    struct ModelsResponse {
        data: Vec<ModelItem>,
    }
    #[derive(Deserialize)]
    struct ModelItem {
        id: String,
        #[serde(rename = "type", default)]
        kind: Option<String>,
    }
    if u64::try_from(bytes.len()).is_ok_and(|length| length > MAX_MODEL_LIST_BYTES) {
        return Err(RewriteError::TooLarge {
            limit: MAX_MODEL_LIST_BYTES,
        });
    }
    let response: ModelsResponse =
        serde_json::from_slice(bytes).map_err(|_| RewriteError::Empty)?;
    let models: Vec<String> = response
        .data
        .into_iter()
        .filter(|item| {
            let id = item.id.trim();
            !id.is_empty() && id.chars().count() <= 200
        })
        .filter(|item| match provider {
            Provider::OpenRouter => true,
            Provider::OpenCodeGo => item.kind.as_deref() == Some("chat"),
        })
        .map(|item| item.id)
        .collect();
    if models.is_empty() {
        Err(RewriteError::Empty)
    } else {
        Ok(models)
    }
}

fn status_error(status: u16) -> RewriteError {
    if status == 401 || status == 403 {
        RewriteError::BadKey
    } else {
        RewriteError::Provider(status)
    }
}

fn transport_error(error: &ureq::Error) -> RewriteError {
    match error {
        ureq::Error::Timeout(_) => RewriteError::Timeout,
        ureq::Error::StatusCode(status) => status_error(*status),
        ureq::Error::BodyExceedsLimit(limit) => RewriteError::TooLarge { limit: *limit },
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => RewriteError::Timeout,
        _ => RewriteError::Offline,
    }
}

fn read_error(error: ureq::Error) -> RewriteError {
    match error {
        ureq::Error::Timeout(_) => RewriteError::Timeout,
        ureq::Error::BodyExceedsLimit(limit) => RewriteError::TooLarge { limit },
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => RewriteError::Timeout,
        ureq::Error::StatusCode(status) => status_error(status),
        _ => RewriteError::Offline,
    }
}

fn send(
    request: &Request,
    post: bool,
    timeout: Duration,
    allow_http: bool,
    max_bytes: u64,
) -> Result<Vec<u8>, RewriteError> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(!allow_http)
        .http_status_as_error(false)
        .max_redirects(0)
        .timeout_global(Some(timeout))
        .build()
        .into();
    let response = if post {
        let mut builder = agent.post(request.url.as_str());
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        builder.send(request.body.as_str())
    } else {
        let mut builder = agent.get(request.url.as_str());
        for (name, value) in &request.headers {
            builder = builder.header(name.as_str(), value.as_str());
        }
        builder.call()
    }
    .map_err(|error| transport_error(&error))?;

    let status = response.status().as_u16();
    if !(200..=299).contains(&status) {
        return Err(status_error(status));
    }
    let content_length = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if content_length.is_some_and(|length| length > max_bytes) {
        return Err(RewriteError::TooLarge { limit: max_bytes });
    }
    let body = response.into_body();
    let bytes = body
        .into_with_config()
        .limit(max_bytes)
        .read_to_vec()
        .map_err(read_error)?;
    if u64::try_from(bytes.len()).is_ok_and(|length| length > max_bytes) {
        return Err(RewriteError::TooLarge { limit: max_bytes });
    }
    Ok(bytes)
}

fn checked_key(key: &str) -> Result<&str, RewriteError> {
    let key = key.trim();
    if key.is_empty() {
        return Err(RewriteError::NoKey);
    }
    if key.chars().any(char::is_control) {
        return Err(RewriteError::BadKey);
    }
    Ok(key)
}

#[allow(clippy::too_many_arguments)]
fn rewrite_at(
    base: &str,
    timeout: Duration,
    allow_http: bool,
    provider: Provider,
    key: &str,
    session: &str,
    profile: &Profile,
    mode: Mode,
    spoken: &str,
    context: &str,
) -> Result<String, RewriteError> {
    let key = checked_key(key)?;
    if spoken.trim().is_empty() {
        return Err(RewriteError::Empty);
    }
    let request = build_request_at(base, provider, key, session, profile, mode, spoken, context);
    let bytes = send(&request, true, timeout, allow_http, MAX_RESPONSE_BYTES)?;
    parse_response(&bytes)
}

/// Runs Generate or Polish against the provider. Blocks until the answer or a plain failure.
pub fn rewrite(
    provider: Provider,
    key: &str,
    session: &str,
    profile: &Profile,
    mode: Mode,
    spoken: &str,
    context: &str,
) -> Result<String, RewriteError> {
    rewrite_at(
        provider.base_url(),
        REQUEST_TIMEOUT,
        false,
        provider,
        key,
        session,
        profile,
        mode,
        spoken,
        context,
    )
}

fn list_models_at(
    base: &str,
    timeout: Duration,
    allow_http: bool,
    provider: Provider,
    key: &str,
) -> Result<Vec<String>, RewriteError> {
    let key = key.trim();
    if key.chars().any(char::is_control) {
        return Err(RewriteError::BadKey);
    }
    let request = build_models_request_at(base, provider, key);
    let bytes = send(&request, false, timeout, allow_http, MAX_MODEL_LIST_BYTES)?;
    parse_models(provider, &bytes)
}

/// Lists provider model ids. Both providers allow listing without a key; when a key is
/// present it is sent so that a rejected key is reported as `BadKey`.
pub fn list_models(provider: Provider, key: &str) -> Result<Vec<String>, RewriteError> {
    list_models_at(provider.base_url(), REQUEST_TIMEOUT, false, provider, key)
}

fn read_session(path: &Path) -> Option<String> {
    use std::io::Read;
    let metadata = std::fs::symlink_metadata(path).ok()?;
    let limit = u64::try_from(SESSION_BYTES).unwrap_or(u64::MAX);
    if !metadata.is_file() || metadata.file_type().is_symlink() || metadata.len() > limit {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() > SESSION_BYTES {
        return None;
    }
    let text = String::from_utf8(bytes).ok()?;
    let valid = (8..=SESSION_BYTES).contains(&text.len())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
    valid.then_some(text)
}

fn generate_session_id() -> String {
    use sha2::{Digest, Sha256};
    use std::io::Read;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let mut hasher = Sha256::new();
    let mut random = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut file| file.read_exact(&mut random))
        .is_ok()
    {
        hasher.update(random);
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    hasher.update(now.to_le_bytes());
    hasher.update(std::process::id().to_le_bytes());
    hasher.update(COUNTER.fetch_add(1, Ordering::Relaxed).to_le_bytes());
    let digest = hasher.finalize();
    let hex: String = digest[..16]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("wf-{hex}")
}

/// A stable `x-opencode-session` id for this install, kept beside the profiles.
pub fn session_id(root: &Path) -> String {
    let path = root.join(SESSION_FILE);
    if let Some(id) = read_session(&path) {
        return id;
    }
    let id = generate_session_id();
    // Best effort: without a writable root a new id is used next time, which still works.
    let _ = std::fs::create_dir_all(root);
    let _ = crate::install::atomic_write(&path, id.as_bytes());
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;

    fn profile(model: Option<&str>) -> Profile {
        Profile {
            id: "office".into(),
            name: "Office".into(),
            guardrails: "Professional but human. Short sentences.".into(),
            model: model.map(str::to_owned),
            color: None,
        }
    }

    fn header<'a>(request: &'a Request, name: &str) -> Option<&'a str> {
        request
            .headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    fn body_json(request: &Request) -> Value {
        serde_json::from_str(&request.body).expect("request body is JSON")
    }

    struct FakeResponse {
        status: &'static str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    }

    impl FakeResponse {
        fn json(body: &str) -> Self {
            Self {
                status: "200 OK",
                headers: vec![("Content-Type".into(), "application/json".into())],
                body: body.as_bytes().to_vec(),
            }
        }

        fn status(status: &'static str) -> Self {
            Self {
                status,
                headers: Vec::new(),
                body: Vec::new(),
            }
        }
    }

    fn read_request(stream: &mut TcpStream) -> Vec<u8> {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .expect("read timeout");
        let mut data = Vec::new();
        let mut buffer = [0u8; 4096];
        loop {
            let count = match stream.read(&mut buffer) {
                Ok(0) => break,
                Ok(count) => count,
                Err(_) => break,
            };
            data.extend_from_slice(&buffer[..count]);
            if let Some(end) = find(&data, b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| {
                        line.strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                if data.len() >= end + 4 + length {
                    break;
                }
            }
        }
        data
    }

    fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
        haystack
            .windows(needle.len())
            .position(|window| window == needle)
    }

    fn fake_server(response: FakeResponse) -> (String, Receiver<Vec<u8>>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let request = read_request(&mut stream);
            let _ = sender.send(request);
            let mut head = format!("HTTP/1.1 {}\r\n", response.status);
            for (name, value) in &response.headers {
                head.push_str(&format!("{name}: {value}\r\n"));
            }
            head.push_str(&format!(
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                response.body.len()
            ));
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&response.body);
            let _ = stream.flush();
        });
        (format!("http://{address}"), receiver)
    }

    fn chat_body(text: &str) -> String {
        json!({"choices": [{"message": {"role": "assistant", "content": text}}]}).to_string()
    }

    #[test]
    fn builds_openrouter_request_with_auth_and_no_opencode_headers() {
        let request = build_request(
            Provider::OpenRouter,
            "sk-or-secret",
            "session-1",
            &profile(Some("openai/gpt-4o-mini")),
            Mode::Generate,
            "say yes but I'll be ten minutes late",
            "existing message",
        );
        assert_eq!(request.url, "https://openrouter.ai/api/v1/chat/completions");
        assert_eq!(
            header(&request, "Authorization"),
            Some("Bearer sk-or-secret")
        );
        assert_eq!(header(&request, "Content-Type"), Some("application/json"));
        assert_eq!(header(&request, "x-opencode-session"), None);
        let body = body_json(&request);
        assert_eq!(body["model"], "openai/gpt-4o-mini");
        assert!(body.get("temperature").is_none());
        let messages = body["messages"].as_array().expect("messages");
        assert_eq!(messages.len(), 2);
        assert_eq!(messages[0]["role"], "system");
        let system = messages[0]["content"].as_str().expect("system text");
        assert!(system.contains(BASE_SYSTEM_PROMPT), "{system}");
        assert!(system.contains("Professional but human."), "{system}");
        assert!(system.contains("Mode: Generate"), "{system}");
        assert_eq!(messages[1]["role"], "user");
        let user = messages[1]["content"].as_str().expect("user text");
        assert!(user.contains("say yes but I'll be ten minutes late"));
        assert!(user.contains("existing message"));
    }

    #[test]
    fn builds_opencode_request_with_session_and_user_agent() {
        let request = build_request(
            Provider::OpenCodeGo,
            "sk-go-secret",
            "session-2",
            &profile(None),
            Mode::Polish,
            "ya sure I'll be there at four",
            "field text must not be sent",
        );
        assert_eq!(
            request.url,
            "https://opencode.ai/inference/go/v1/chat/completions"
        );
        assert_eq!(
            header(&request, "Authorization"),
            Some("Bearer sk-go-secret")
        );
        assert_eq!(header(&request, "x-opencode-session"), Some("session-2"));
        let expected_user_agent = format!("wispr-free/{}", env!("CARGO_PKG_VERSION"));
        assert_eq!(
            header(&request, "User-Agent"),
            Some(expected_user_agent.as_str())
        );
        let body = body_json(&request);
        assert!(
            body.get("model").is_none(),
            "provider default when model is None"
        );
        let messages = body["messages"].as_array().expect("messages");
        let system = messages[0]["content"].as_str().expect("system text");
        assert!(system.contains("Mode: Polish"), "{system}");
        let user = messages[1]["content"].as_str().expect("user text");
        assert_eq!(user, "ya sure I'll be there at four");
        assert!(!user.contains("field text"));
    }

    #[test]
    fn generate_keeps_only_the_end_of_long_context_in_characters() {
        let context = format!("HEAD-MARKER-{}TAIL-MARKER", "x".repeat(2500));
        let request = build_request(
            Provider::OpenRouter,
            "key",
            "session",
            &profile(None),
            Mode::Generate,
            "instruction",
            &context,
        );
        let body = body_json(&request);
        let user = body["messages"][1]["content"].as_str().expect("user text");
        assert!(!user.contains("HEAD-MARKER"), "start should be dropped");
        assert!(user.ends_with("TAIL-MARKER"), "{user}");
        let tail = take_tail(&context, MAX_CONTEXT_CHARS);
        assert_eq!(tail.chars().count(), MAX_CONTEXT_CHARS);
        assert!(user.contains(tail));
    }

    #[test]
    fn request_debug_redacts_the_key_and_omits_the_text() {
        let request = build_request(
            Provider::OpenRouter,
            "sk-or-very-secret",
            "session",
            &profile(None),
            Mode::Generate,
            "private words",
            "",
        );
        let shown = format!("{request:?}");
        assert!(!shown.contains("sk-or-very-secret"), "{shown}");
        assert!(shown.contains("<redacted>"), "{shown}");
        assert!(!shown.contains("private words"), "{shown}");
    }

    #[test]
    fn parses_a_good_answer_and_trims_whitespace() {
        let text = parse_response(chat_body("  Hello there \n").as_bytes()).expect("answer");
        assert_eq!(text, "Hello there");
    }

    #[test]
    fn empty_answers_and_broken_json_are_empty() {
        for body in [
            "",
            "not json",
            "{}",
            r#"{"choices":[]}"#,
            r#"{"choices":[{"message":{"content":"   "}}]}"#,
            r#"{"choices":[{"message":{"content":null}}]}"#,
        ] {
            assert_eq!(
                parse_response(body.as_bytes()),
                Err(RewriteError::Empty),
                "{body}"
            );
        }
    }

    #[test]
    fn error_json_never_leaks_the_providers_message_or_our_key() {
        let body = r#"{"error":{"message":"bad key sk-secret-value","code":401}}"#;
        let error = parse_response(body.as_bytes()).expect_err("error json");
        assert_eq!(error, RewriteError::Provider(401));
        let shown = format!("{error} {error:?}");
        assert!(!shown.contains("sk-secret-value"), "{shown}");
        assert_eq!(
            parse_response(br#"{"error":{"message":"no code"}}"#),
            Err(RewriteError::Provider(200))
        );
    }

    #[test]
    fn oversize_response_is_rejected_before_parsing() {
        let mut bytes = chat_body("hello").into_bytes();
        bytes.resize(
            usize::try_from(MAX_RESPONSE_BYTES + 1).expect("limit fits"),
            b' ',
        );
        assert_eq!(
            parse_response(&bytes),
            Err(RewriteError::TooLarge {
                limit: MAX_RESPONSE_BYTES
            })
        );
        let at_limit = vec![b' '; usize::try_from(MAX_RESPONSE_BYTES).expect("limit fits")];
        assert_eq!(parse_response(&at_limit), Err(RewriteError::Empty));
    }

    #[test]
    fn rewrite_posts_to_a_fake_server_and_returns_the_answer() {
        let response = FakeResponse::json(&chat_body("Here is the message"));
        let (base, requests) = fake_server(response);
        let profile = profile(None);
        let answer = rewrite_at(
            &base,
            Duration::from_secs(2),
            true,
            Provider::OpenCodeGo,
            "sk-test-key",
            "session-abc",
            &profile,
            Mode::Generate,
            "say yes",
            "hi",
        )
        .expect("rewrite");
        assert_eq!(answer, "Here is the message");
        let request = String::from_utf8(requests.recv().expect("request")).expect("utf8");
        let lower = request.to_ascii_lowercase();
        assert!(
            lower.starts_with("post /chat/completions http/1.1"),
            "{request}"
        );
        assert!(
            lower.contains("authorization: bearer sk-test-key"),
            "{request}"
        );
        assert!(
            lower.contains("x-opencode-session: session-abc"),
            "{request}"
        );
        let body_start = find(request.as_bytes(), b"\r\n\r\n").expect("body") + 4;
        let body: Value =
            serde_json::from_slice(&request.as_bytes()[body_start..]).expect("body json");
        assert_eq!(
            body["messages"][1]["content"],
            "Instruction: say yes\n\nCurrent message field (context only):\nhi"
        );
    }

    #[test]
    fn rewrite_maps_http_failures_to_plain_kinds_without_the_key() {
        for (status, expected) in [
            ("401 Unauthorized", RewriteError::BadKey),
            ("403 Forbidden", RewriteError::BadKey),
            ("500 Internal Server Error", RewriteError::Provider(500)),
            ("302 Found", RewriteError::Provider(302)),
        ] {
            let (base, _requests) = fake_server(FakeResponse::status(status));
            let error = rewrite_at(
                &base,
                Duration::from_secs(2),
                true,
                Provider::OpenRouter,
                "sk-test-key",
                "session",
                &profile(None),
                Mode::Polish,
                "hello",
                "",
            )
            .expect_err("http failure");
            assert_eq!(error, expected, "{status}");
            let shown = format!("{error} {error:?}");
            assert!(!shown.contains("sk-test-key"), "{shown}");
        }
    }

    #[test]
    fn rewrite_times_out_on_a_stalled_server() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_request(&mut stream);
            thread::sleep(Duration::from_millis(300));
        });
        let error = rewrite_at(
            &format!("http://{address}"),
            Duration::from_millis(50),
            true,
            Provider::OpenRouter,
            "sk-test-key",
            "session",
            &profile(None),
            Mode::Polish,
            "hello",
            "",
        )
        .expect_err("timeout");
        assert_eq!(error, RewriteError::Timeout);
        server.join().expect("server");
    }

    #[test]
    fn rewrite_rejects_an_oversize_body_even_without_content_length() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_request(&mut stream);
            let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n");
            let chunk = vec![b' '; 16 * 1024];
            for _ in 0..5 {
                if stream.write_all(&chunk).is_err() {
                    break;
                }
            }
        });
        let error = rewrite_at(
            &format!("http://{address}"),
            Duration::from_secs(2),
            true,
            Provider::OpenRouter,
            "key",
            "session",
            &profile(None),
            Mode::Polish,
            "hello",
            "",
        )
        .expect_err("too large");
        assert_eq!(
            error,
            RewriteError::TooLarge {
                limit: MAX_RESPONSE_BYTES
            }
        );
        let _ = server.join();
    }

    #[test]
    fn rewrite_rejects_oversize_content_length_before_reading() {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_request(&mut stream);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 65537\r\nConnection: close\r\n\r\n",
            );
        });
        let error = rewrite_at(
            &format!("http://{address}"),
            Duration::from_secs(2),
            true,
            Provider::OpenRouter,
            "key",
            "session",
            &profile(None),
            Mode::Polish,
            "hello",
            "",
        )
        .expect_err("too large");
        assert_eq!(
            error,
            RewriteError::TooLarge {
                limit: MAX_RESPONSE_BYTES
            }
        );
        server.join().expect("server");
    }

    #[test]
    fn offline_server_failure_is_offline_and_never_names_the_key() {
        let address = {
            let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
            listener.local_addr().expect("address")
        };
        let error = rewrite_at(
            &format!("http://{address}"),
            Duration::from_millis(500),
            true,
            Provider::OpenRouter,
            "sk-test-key",
            "session",
            &profile(None),
            Mode::Polish,
            "hello",
            "",
        )
        .expect_err("offline");
        assert_eq!(error, RewriteError::Offline);
        assert!(!format!("{error:?}").contains("sk-test-key"));
    }

    #[test]
    fn rewrite_refuses_missing_key_empty_speech_and_control_characters() {
        let profile = profile(None);
        assert_eq!(
            rewrite_at(
                "http://127.0.0.1:1",
                Duration::from_secs(1),
                true,
                Provider::OpenRouter,
                "   ",
                "s",
                &profile,
                Mode::Polish,
                "hello",
                ""
            ),
            Err(RewriteError::NoKey)
        );
        assert_eq!(
            rewrite_at(
                "http://127.0.0.1:1",
                Duration::from_secs(1),
                true,
                Provider::OpenRouter,
                "key",
                "s",
                &profile,
                Mode::Polish,
                " \n ",
                ""
            ),
            Err(RewriteError::Empty)
        );
        assert_eq!(
            rewrite_at(
                "http://127.0.0.1:1",
                Duration::from_secs(1),
                true,
                Provider::OpenRouter,
                "key\ninjected",
                "s",
                &profile,
                Mode::Polish,
                "hello",
                ""
            ),
            Err(RewriteError::BadKey)
        );
    }

    #[test]
    fn list_models_parses_both_provider_shapes_and_sends_auth_when_present() {
        let openrouter = json!({"data": [
            {"id": "openai/gpt-4o-mini"},
            {"id": "anthropic/claude-3.5-haiku"}
        ]})
        .to_string();
        let (base, requests) = fake_server(FakeResponse::json(&openrouter));
        let models = list_models_at(
            &base,
            Duration::from_secs(2),
            true,
            Provider::OpenRouter,
            "sk-list-key",
        )
        .expect("models");
        assert_eq!(
            models,
            vec!["openai/gpt-4o-mini", "anthropic/claude-3.5-haiku"]
        );
        let request = String::from_utf8(requests.recv().expect("request")).expect("utf8");
        let lower = request.to_ascii_lowercase();
        assert!(lower.starts_with("get /models http/1.1"), "{request}");
        assert!(
            lower.contains("authorization: bearer sk-list-key"),
            "{request}"
        );
        assert!(!lower.contains("x-opencode-session"), "{request}");

        let opencode = json!({"data": [
            {"id": "glm-4.5-air", "type": "chat"},
            {"id": "some-image-model", "type": "image"},
            {"id": "other-chat", "type": "chat"}
        ]})
        .to_string();
        let (base, requests) = fake_server(FakeResponse::json(&opencode));
        let models = list_models_at(
            &base,
            Duration::from_secs(2),
            true,
            Provider::OpenCodeGo,
            "",
        )
        .expect("models");
        assert_eq!(models, vec!["glm-4.5-air", "other-chat"]);
        let request = String::from_utf8(requests.recv().expect("request")).expect("utf8");
        let lower = request.to_ascii_lowercase();
        assert!(!lower.contains("authorization:"), "{request}");
        assert!(lower.contains("user-agent: wispr-free/"), "{request}");
    }

    #[test]
    fn list_models_maps_bad_key_status_and_size_limits() {
        let (base, _requests) = fake_server(FakeResponse::status("401 Unauthorized"));
        assert_eq!(
            list_models_at(
                &base,
                Duration::from_secs(2),
                true,
                Provider::OpenRouter,
                "sk-test-key"
            ),
            Err(RewriteError::BadKey)
        );

        let (base, _requests) = fake_server(FakeResponse::json(
            r#"{"data":[{"id":"x","type":"image"}]}"#,
        ));
        assert_eq!(
            list_models_at(
                &base,
                Duration::from_secs(2),
                true,
                Provider::OpenCodeGo,
                "key"
            ),
            Err(RewriteError::Empty)
        );

        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().expect("accept");
            let _ = read_request(&mut stream);
            let _ = stream.write_all(
                b"HTTP/1.1 200 OK\r\nContent-Length: 2097153\r\nConnection: close\r\n\r\n",
            );
        });
        assert_eq!(
            list_models_at(
                &format!("http://{address}"),
                Duration::from_secs(2),
                true,
                Provider::OpenRouter,
                "key"
            ),
            Err(RewriteError::TooLarge {
                limit: MAX_MODEL_LIST_BYTES
            })
        );
        server.join().expect("server");
    }

    #[test]
    fn session_id_is_stable_per_root_and_ignores_bad_files() {
        let root = tempfile::tempdir().expect("root");
        let first = session_id(root.path());
        assert!(first.starts_with("wf-"), "{first}");
        assert_eq!(session_id(root.path()), first);
        assert!(root.path().join(SESSION_FILE).is_file());

        let other = tempfile::tempdir().expect("other root");
        assert_ne!(session_id(other.path()), first);

        let bad = tempfile::tempdir().expect("bad root");
        std::fs::write(bad.path().join(SESSION_FILE), "bad\nnewline").expect("bad session");
        let generated = session_id(bad.path());
        assert_ne!(generated, "bad\nnewline");
        assert_eq!(session_id(bad.path()), generated);
    }

    #[test]
    fn provider_names_are_the_json_contract() {
        assert_eq!(
            serde_json::to_value(Provider::OpenRouter).unwrap(),
            "openrouter"
        );
        assert_eq!(
            serde_json::to_value(Provider::OpenCodeGo).unwrap(),
            "opencode-go"
        );
        assert_eq!(Provider::OpenRouter.as_str(), "openrouter");
        assert_eq!(Provider::OpenCodeGo.as_str(), "opencode-go");
    }

    #[test]
    fn provider_urls_match_the_verified_endpoints() {
        assert_eq!(
            chat_url(Provider::OpenRouter.base_url()),
            "https://openrouter.ai/api/v1/chat/completions"
        );
        assert_eq!(
            models_url(Provider::OpenRouter.base_url()),
            "https://openrouter.ai/api/v1/models"
        );
        assert_eq!(
            chat_url(Provider::OpenCodeGo.base_url()),
            "https://opencode.ai/inference/go/v1/chat/completions"
        );
        assert_eq!(
            models_url(Provider::OpenCodeGo.base_url()),
            "https://opencode.ai/inference/go/v1/models"
        );
    }
}
