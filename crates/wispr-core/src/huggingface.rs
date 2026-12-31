//! Adding a speech model or a voice from a Hugging Face link (#127, #136). Only huggingface.co, pinned to the
//! commit Hugging Face names for the link; the result is an ordinary `ModelEntry`, checked like
//! a list entry, that the existing download installs.
use crate::manifest::{
    is_lower_hex, valid_language_tag, ModelEntry, ModelId, MAX_FILE_BYTES, MAX_MANIFEST_BYTES,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::time::Duration;

const HOST: &str = "https://huggingface.co";
const TIMEOUT: Duration = Duration::from_secs(15);
/// Small files Hugging Face gives no sha256 for (`tokens.txt`) are fetched at Check, up to this.
pub const MAX_PREFETCH_BYTES: u64 = 4 * 1024 * 1024;
const MAX_NAME_CHARS: usize = 40;

/// Why a link can't be added. `kind` is the word the UI picks its message by.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("not a Hugging Face model link")]
    BadLink,
    #[error("repository not found")]
    NotFound,
    #[error("repository is private")]
    Private,
    #[error("repository is gated")]
    Gated,
    #[error("Hugging Face named no commit")]
    NoCommit,
    #[error("a Moonshine v1 model")]
    MoonshineV1,
    #[error("no speech model this app can run")]
    NoEngine,
    #[error("a voice without an English lexicon file")]
    MissingLexicon,
    #[error("repository contains training weights, not a ready-to-run model")]
    TrainingWeights,
    #[error("several models in different folders")]
    SeveralModels,
    #[error("files too large")]
    TooLarge,
    #[error("couldn't reach Hugging Face: {0}")]
    Offline(String),
    #[error("model already added")]
    AlreadyAdded,
    #[error("unexpected answer from Hugging Face: {0}")]
    BadResponse(String),
}

impl Problem {
    pub fn kind(&self) -> &'static str {
        match self {
            Self::BadLink => "badLink",
            Self::NotFound => "notFound",
            Self::Private => "private",
            Self::Gated => "gated",
            Self::NoCommit => "noCommit",
            Self::MoonshineV1 => "moonshineV1",
            Self::NoEngine => "noEngine",
            Self::MissingLexicon => "missingLexicon",
            Self::TrainingWeights => "trainingWeights",
            Self::SeveralModels => "severalModels",
            Self::TooLarge => "tooLarge",
            Self::Offline(_) => "offline",
            Self::AlreadyAdded => "alreadyAdded",
            Self::BadResponse(_) => "badResponse",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub owner: String,
    pub repo: String,
    pub revision: String,
    /// The one subfolder the link points into; `None` for the root or the whole repo.
    pub dir: Option<String>,
    /// The file a `/blob/` link points at.
    pub file: Option<String>,
}

/// A file of the repo tree. `sha256` is known only for LFS files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoFile {
    pub path: String,
    pub size: u64,
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RepoInfo {
    /// The 40-hex commit every file is pinned to.
    pub sha: String,
    pub license: Option<String>,
    pub languages: Vec<String>,
}

/// The files of one model and its engine, as the `engine` object of a list entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Detected {
    pub engine: serde_json::Value,
    pub files: Vec<RepoFile>,
}

/// `https://huggingface.co/<owner>/<repo>[/tree/<rev>[/<dir>] | /blob/<rev>/[<dir>/]<file>]`,
/// or a bare `<owner>/<repo>`. Query and fragment are ignored.
pub fn parse_link(link: &str) -> Result<Link, Problem> {
    let link = link.trim();
    let link = link.split(['?', '#']).next().unwrap_or(link);
    let (path, bare) = match link.strip_prefix("https://huggingface.co/") {
        Some(path) => (path.strip_suffix('/').unwrap_or(path), false),
        None => (link, true),
    };
    let segments: Vec<&str> = path.split('/').collect();
    if !segments.iter().all(|segment| plain_segment(segment)) {
        return Err(Problem::BadLink);
    }
    let (owner, repo, revision, dir, file) = match segments.as_slice() {
        [owner, repo] => (owner, repo, "main", None, None),
        _ if bare => return Err(Problem::BadLink),
        [owner, repo, "tree", revision] => (owner, repo, *revision, None, None),
        [owner, repo, "tree", revision, dir] => (owner, repo, *revision, Some(*dir), None),
        [owner, repo, "blob", revision, file] => (owner, repo, *revision, None, Some(*file)),
        [owner, repo, "blob", revision, dir, file] => {
            (owner, repo, *revision, Some(*dir), Some(*file))
        }
        _ => return Err(Problem::BadLink),
    };
    if !valid_name(owner) || !valid_name(repo) {
        return Err(Problem::BadLink);
    }
    Ok(Link {
        owner: (*owner).to_owned(),
        repo: (*repo).to_owned(),
        revision: revision.to_owned(),
        dir: dir.map(str::to_owned),
        file: file.map(str::to_owned),
    })
}

/// No '%', so nothing can be decoded into a traversal later, and no empty or dot segments.
fn plain_segment(segment: &str) -> bool {
    !matches!(segment, "" | "." | "..")
        && segment
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// `[A-Za-z0-9][A-Za-z0-9._-]{0,95}`
fn valid_name(name: &str) -> bool {
    name.len() <= 96
        && name
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
        && plain_segment(name)
}

#[derive(Deserialize)]
struct RawTreeItem {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    #[serde(default)]
    size: u64,
    #[serde(default)]
    lfs: Option<RawLfs>,
}

#[derive(Deserialize)]
struct RawLfs {
    oid: String,
    size: u64,
}

/// The files of `GET /api/models/<owner>/<repo>/tree/<sha>?recursive=true`.
pub fn parse_tree(json: &str) -> Result<Vec<RepoFile>, Problem> {
    let items: Vec<RawTreeItem> = serde_json::from_str(json).map_err(bad_response)?;
    Ok(items
        .into_iter()
        .filter(|item| item.kind == "file")
        .map(|item| match item.lfs {
            Some(lfs) => RepoFile {
                path: item.path,
                size: lfs.size,
                sha256: Some(lfs.oid),
            },
            None => RepoFile {
                path: item.path,
                size: item.size,
                sha256: None,
            },
        })
        .collect())
}

#[derive(Deserialize)]
struct RawRevision {
    #[serde(default)]
    sha: Option<String>,
    #[serde(default)]
    private: bool,
    /// `false`, or "auto" / "manual".
    #[serde(default)]
    gated: serde_json::Value,
    #[serde(default)]
    disabled: bool,
    #[serde(default, rename = "cardData")]
    card: Option<RawCard>,
}

#[derive(Default, Deserialize)]
struct RawCard {
    #[serde(default)]
    license: serde_json::Value,
    /// A string or a list of strings.
    #[serde(default)]
    language: serde_json::Value,
}

/// `GET /api/models/<owner>/<repo>/revision/<rev>`.
pub fn parse_revision(json: &str) -> Result<RepoInfo, Problem> {
    let raw: RawRevision = serde_json::from_str(json).map_err(bad_response)?;
    if raw.disabled {
        return Err(Problem::NotFound);
    }
    if raw.private {
        return Err(Problem::Private);
    }
    if !matches!(
        raw.gated,
        serde_json::Value::Null | serde_json::Value::Bool(false)
    ) {
        return Err(Problem::Gated);
    }
    let sha = raw
        .sha
        .filter(|sha| sha.len() == 40 && is_lower_hex(sha))
        .ok_or(Problem::NoCommit)?;
    let card = raw.card.unwrap_or_default();
    let license = card
        .license
        .as_str()
        .map(str::trim)
        .filter(|license| !license.is_empty())
        .map(str::to_owned);
    let tags: Vec<&str> = match &card.language {
        serde_json::Value::String(tag) => vec![tag.as_str()],
        serde_json::Value::Array(tags) => tags.iter().filter_map(|t| t.as_str()).collect(),
        _ => Vec::new(),
    };
    let mut languages: Vec<String> = Vec::new();
    for tag in tags.into_iter().filter(|tag| valid_language_tag(tag)) {
        if !languages.iter().any(|known| known == tag) {
            languages.push(tag.to_owned());
        }
    }
    Ok(RepoInfo {
        sha,
        license,
        languages,
    })
}

enum Found {
    Model(serde_json::Value, Vec<String>),
    MoonshineV1,
    /// Kokoro's layout, as KittenTTS shares it, but with no file that spells English words.
    MissingLexicon,
    /// Several TinyASR packs, and the link names none of them.
    SeveralPacks,
    Nothing,
}

/// "fr-de" of "fr-de.tzf.gz" or "fr-de.tzf"; `None` for a file that is no TinyASR pack.
fn tinyasr_stem(name: &str) -> Option<&str> {
    name.strip_suffix(".gz")
        .unwrap_or(name)
        .strip_suffix(".tzf")
        .filter(|stem| !stem.is_empty())
}

/// The TinyASR pack a link points at, without its extension.
fn linked_pack(link: &Link) -> Option<&str> {
    link.file.as_deref().and_then(tinyasr_stem)
}

/// The one model in `dir`, or in the only folder (root or one subfolder) that holds one.
pub fn detect(repo: &str, files: &[RepoFile], dir: Option<&str>) -> Result<Detected, Problem> {
    detect_pack(repo, files, dir, None)
}

/// As `detect`, but a link to a TinyASR pack picks that one: a folder may hold many.
pub fn detect_for_link(link: &Link, files: &[RepoFile]) -> Result<Detected, Problem> {
    let pack = link
        .file
        .as_deref()
        .filter(|file| tinyasr_stem(file).is_some());
    detect_pack(&link.repo, files, link.dir.as_deref(), pack)
}

fn detect_pack(
    repo: &str,
    files: &[RepoFile],
    dir: Option<&str>,
    pack: Option<&str>,
) -> Result<Detected, Problem> {
    let mut folders: BTreeMap<Option<&str>, Vec<&str>> = BTreeMap::new();
    for file in files {
        let (folder, name) = match file.path.split_once('/') {
            Some((folder, name)) if !name.contains('/') => (Some(folder), name),
            Some(_) => continue,
            None => (None, file.path.as_str()),
        };
        folders.entry(folder).or_default().push(name);
    }
    // Names the problem below: its other files look like training weights.
    let mut has_pack = pack.is_some();
    let found: Vec<(Option<&str>, Found)> = folders
        .into_iter()
        .filter(|(folder, _)| (dir.is_none() && pack.is_none()) || *folder == dir)
        .map(|(folder, names)| {
            has_pack |= names.iter().any(|name| tinyasr_stem(name).is_some());
            (folder, classify(repo, &names, pack))
        })
        .collect();
    if found
        .iter()
        .any(|(_, found)| matches!(found, Found::SeveralPacks))
    {
        return Err(Problem::SeveralModels);
    }
    let mut models = found.iter().filter_map(|(folder, found)| match found {
        Found::Model(engine, names) => Some((folder, engine, names)),
        _ => None,
    });
    let Some((folder, engine, names)) = models.next() else {
        return Err(
            if found
                .iter()
                .any(|(_, found)| matches!(found, Found::MoonshineV1))
            {
                Problem::MoonshineV1
            } else if found
                .iter()
                .any(|(_, found)| matches!(found, Found::MissingLexicon))
            {
                Problem::MissingLexicon
            } else if has_pack {
                Problem::NoEngine
            } else if files.iter().any(|file| {
                [".safetensors", ".bin", ".pt", ".pth", ".ckpt", ".nemo"]
                    .iter()
                    .any(|suffix| file.path.ends_with(suffix))
            }) {
                Problem::TrainingWeights
            } else {
                Problem::NoEngine
            },
        );
    };
    if models.next().is_some() {
        return Err(Problem::SeveralModels);
    }
    let paths: Vec<String> = names
        .iter()
        .map(|name| folder.map_or_else(|| name.clone(), |folder| format!("{folder}/{name}")))
        .collect();
    let mut chosen: Vec<RepoFile> = files
        .iter()
        .filter(|file| paths.contains(&file.path))
        .cloned()
        .collect();
    chosen.sort_by(|a, b| a.path.cmp(&b.path));
    let mut total = 0u64;
    for file in &chosen {
        total = total.checked_add(file.size).ok_or(Problem::TooLarge)?;
        if file.size > MAX_FILE_BYTES || total > MAX_FILE_BYTES {
            return Err(Problem::TooLarge);
        }
    }
    Ok(Detected {
        engine: engine.clone(),
        files: chosen,
    })
}

/// The TinyASR pack among `names`: `pack` if given, else the only one.
fn classify_tinyasr(names: &[&str], pack: Option<&str>) -> Found {
    let either = |zipped: &'static str, plain: &'static str| {
        [zipped, plain]
            .into_iter()
            .find(|name| names.contains(name))
    };
    let Some(vad) = either("silero_vad.onnx.gz", "silero_vad.onnx") else {
        return Found::Nothing;
    };
    let model = match pack {
        Some(pack) if names.contains(&pack) => pack,
        Some(_) => return Found::Nothing,
        None => {
            // By stem, so that a pack and its zipped copy count once; the zipped one wins.
            let mut packs: BTreeMap<&str, &str> = BTreeMap::new();
            for name in names {
                if let Some(stem) = tinyasr_stem(name) {
                    let known = packs.entry(stem).or_insert(name);
                    if name.ends_with(".gz") {
                        *known = name;
                    }
                }
            }
            match (packs.pop_first(), packs.is_empty()) {
                (Some((_, only)), true) => only,
                (Some(_), false) => return Found::SeveralPacks,
                (None, _) => return Found::Nothing,
            }
        }
    };
    let mut engine = serde_json::json!({"type": "tiny-asr", "model": model, "vad": vad});
    let mut files = vec![model.to_owned(), vad.to_owned()];
    if let Some(lid) = either("tinylid.bin.gz", "tinylid.bin") {
        engine["lid"] = lid.into();
        files.push(lid.to_owned());
    }
    Found::Model(engine, files)
}

/// `pack`: the TinyASR file the link points at.
fn classify(repo: &str, names: &[&str], pack: Option<&str>) -> Found {
    match classify_tinyasr(names, pack) {
        Found::Nothing if pack.is_none() => {}
        found => return found,
    }
    // The int8 variant when there is one, else the first by name.
    let pick = |prefix: &str, suffix: &str| -> Option<&str> {
        let mut candidates: Vec<&str> = names
            .iter()
            .copied()
            .filter(|name| name.starts_with(prefix) && name.ends_with(suffix))
            .collect();
        candidates.sort_unstable();
        candidates
            .iter()
            .find(|name| name.contains(".int8."))
            .or(candidates.first())
            .copied()
    };
    let has = |name: &str| names.contains(&name);
    // An ONNX file may keep its weights beside it, as the float Parakeet does.
    let with_data = |roles: &[&str]| -> Vec<String> {
        let mut files: Vec<String> = roles.iter().map(|role| (*role).to_owned()).collect();
        for role in roles {
            let stem = role.strip_suffix(".onnx").unwrap_or(role);
            for data in [
                format!("{stem}.weights"),
                format!("{role}.data"),
                format!("{stem}.data"),
            ] {
                if has(&data) && !files.contains(&data) {
                    files.push(data);
                }
            }
        }
        files
    };
    if let (Some(duration), Some(text), Some(vector), Some(vocoder), Some(voice)) = (
        pick("duration_predictor", ".onnx"),
        pick("text_encoder", ".onnx"),
        pick("vector_estimator", ".onnx"),
        pick("vocoder", ".onnx"),
        pick("voice", ".bin"),
    ) {
        if has("tts.json") && has("unicode_indexer.bin") {
            return Found::Model(
                serde_json::json!({"type": "supertonic", "duration_predictor": duration, "text_encoder": text, "vector_estimator": vector, "vocoder": vocoder, "tts_json": "tts.json", "unicode_indexer": "unicode_indexer.bin", "voice_style": voice}),
                with_data(&[
                    duration,
                    text,
                    vector,
                    vocoder,
                    "tts.json",
                    "unicode_indexer.bin",
                    voice,
                ]),
            );
        }
    }
    if has("tokens.txt") {
        // Before NeMo CTC, which has the same model and tokens files but no voices.
        if let (Some(model), true) = (pick("model", ".onnx"), has("voices.bin")) {
            let Some(lexicon) = ["lexicon-us-en.txt", "lexicon-gb-en.txt"]
                .into_iter()
                .find(|name| has(name))
            else {
                return Found::MissingLexicon;
            };
            return Found::Model(
                serde_json::json!({"type": "kokoro", "model": model, "voices": "voices.bin", "tokens": "tokens.txt", "lexicon": lexicon}),
                with_data(&[model, "voices.bin", "tokens.txt", lexicon]),
            );
        }
        if let (Some(encoder), Some(decoder), Some(joiner)) = (
            pick("encoder", ".onnx"),
            pick("decoder", ".onnx"),
            pick("joiner", ".onnx"),
        ) {
            return Found::Model(
                serde_json::json!({"type": "nemo-transducer", "encoder": encoder, "decoder": decoder, "joiner": joiner, "tokens": "tokens.txt"}),
                with_data(&[encoder, decoder, joiner, "tokens.txt"]),
            );
        }
        if let (Some(encoder), Some(decoder)) = (
            pick("encoder_model", ".ort"),
            pick("decoder_model_merged", ".ort"),
        ) {
            return Found::Model(
                serde_json::json!({"type": "moonshine-v2", "encoder": encoder, "merged_decoder": decoder, "tokens": "tokens.txt"}),
                with_data(&[encoder, decoder, "tokens.txt"]),
            );
        }
        if let Some(model) = pick("model", ".onnx") {
            let kind = if repo.to_ascii_lowercase().contains("omnilingual") {
                "omnilingual-ctc"
            } else {
                "nemo-ctc"
            };
            return Found::Model(
                serde_json::json!({"type": kind, "model": model, "tokens": "tokens.txt"}),
                with_data(&[model, "tokens.txt"]),
            );
        }
    }
    // sherpa-onnx Whisper: <prefix>-encoder, <prefix>-decoder and <prefix>-tokens.txt.
    for tokens in names.iter().copied() {
        let Some(prefix) = tokens.strip_suffix("-tokens.txt") else {
            continue;
        };
        if let (Some(encoder), Some(decoder)) = (
            pick(&format!("{prefix}-encoder."), ".onnx"),
            pick(&format!("{prefix}-decoder."), ".onnx"),
        ) {
            return Found::Model(
                serde_json::json!({"type": "whisper", "encoder": encoder, "decoder": decoder, "tokens": tokens}),
                with_data(&[encoder, decoder, tokens]),
            );
        }
    }
    if has("preprocess.onnx") && pick("encode", ".onnx").is_some() {
        return Found::MoonshineV1;
    }
    Found::Nothing
}

const MAX_ID_BYTES: usize = 64;

/// `hf-` and the repo name, lowercased, every other character a single '-', at most 64 bytes.
pub fn model_id(repo: &str) -> Result<ModelId, Problem> {
    let mut id = slug("hf-", repo);
    id.truncate(MAX_ID_BYTES);
    let id = id.trim_end_matches('-').to_owned();
    ModelId::try_from(id).map_err(|_| Problem::BadLink)
}

fn slug(prefix: &str, name: &str) -> String {
    let mut slug = String::from(prefix);
    for c in name.chars() {
        let c = c.to_ascii_lowercase();
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug
}

/// Hex digits of the hash that tells apart ids whose readable part is not exact.
const ID_HASH_CHARS: usize = 8;

/// The id of the model a link adds: `model_id`, or, for a link to one TinyASR pack of many,
/// one with the owner and the pack ("hf-telegrammessenger-tinyasr-fr-de"), and the folder unless
/// it is the usual "models". When the folder's or the pack's name had to be changed or anything
/// cut to fit, a hash of the real names follows, so that "fr_de" is not taken for "fr-de".
/// Two models can still get one id; `free_id` settles that.
pub fn link_id(link: &Link) -> Result<ModelId, Problem> {
    let Some(stem) = linked_pack(link) else {
        return model_id(&link.repo);
    };
    let mut repo = slug("hf-", &format!("{}/{}", link.owner, link.repo));
    let name = match link.dir.as_deref() {
        None | Some("models") => stem.to_owned(),
        Some(dir) => format!("{dir}-{stem}"),
    };
    let mut pack = slug("-", &name);
    let exact = pack.strip_prefix('-') == Some(name.as_str()) && !name.ends_with('-');
    let whole = format!("{}{pack}", repo.trim_end_matches('-'));
    if exact && whole.len() <= MAX_ID_BYTES {
        return ModelId::try_from(whole).map_err(|_| Problem::BadLink);
    }
    // By stem, not file name: the zipped and the plain file are the same pack.
    let dir = link.dir.as_deref().unwrap_or_default();
    let mut hash = sha256_hex(format!("{}/{}/{dir}/{stem}", link.owner, link.repo).as_bytes());
    hash.truncate(ID_HASH_CHARS);
    // The pack says more than the repo, so the repo is cut first. Slugs are ASCII.
    let room = MAX_ID_BYTES - ID_HASH_CHARS - 1;
    pack.truncate(room - "hf".len());
    let pack = pack.trim_end_matches('-');
    repo.truncate(room - pack.len());
    let id = format!("{}{pack}-{hash}", repo.trim_end_matches('-'));
    ModelId::try_from(id).map_err(|_| Problem::BadLink)
}

/// Where on Hugging Face a model comes from, whatever id it got. Without the revision, so that
/// a newer commit of a model is still that model.
#[derive(Debug, PartialEq, Eq)]
struct Source {
    /// "owner/repo", lowercased: ids never told repos apart by case.
    repo: String,
    dir: Option<String>,
    /// The TinyASR pack, without its extension: the zipped and the plain file are the same.
    /// `None` for other engines, of which a folder holds one model.
    pack: Option<String>,
}

impl Source {
    fn new(owner: &str, repo: &str, model_path: &str) -> Self {
        let (dir, name) = match model_path.rsplit_once('/') {
            Some((dir, name)) => (Some(dir), name),
            None => (None, model_path),
        };
        Self {
            repo: format!("{owner}/{repo}").to_ascii_lowercase(),
            dir: dir.map(str::to_owned),
            pack: tinyasr_stem(name).map(str::to_owned),
        }
    }

    /// `None` for a model that isn't from Hugging Face.
    fn of_entry(entry: &ModelEntry) -> Option<Self> {
        let paths = entry.files().iter().filter_map(|file| {
            let path = file.url().as_str().strip_prefix(HOST)?.strip_prefix('/')?;
            let mut parts = path.splitn(5, '/');
            match (parts.next()?, parts.next()?, parts.next()?, parts.next()?) {
                (owner, repo, "resolve", _) => Some((owner, repo, parts.next()?)),
                _ => None,
            }
        });
        Self::of_model(paths)
    }

    fn of_detected(link: &Link, detected: &Detected) -> Option<Self> {
        let files = detected.files.iter();
        Self::of_model(files.map(|file| (link.owner.as_str(), link.repo.as_str(), &*file.path)))
    }

    /// Of the TinyASR pack among the files, else of any file: they share a folder.
    fn of_model<'a>(files: impl Iterator<Item = (&'a str, &'a str, &'a str)>) -> Option<Self> {
        let mut sources = files.map(|(owner, repo, path)| Self::new(owner, repo, path));
        let first = sources.next()?;
        if first.pack.is_some() {
            return Some(first);
        }
        Some(
            sources
                .find(|source| source.pack.is_some())
                .unwrap_or(first),
        )
    }

    /// What a link to one TinyASR pack leads to. `None` for any other link: which model it means
    /// shows only once the files of its revision are known.
    fn of_link(link: &Link) -> Option<Self> {
        linked_pack(link)?;
        let file = link.file.as_deref()?;
        let path = link
            .dir
            .as_deref()
            .map_or_else(|| file.to_owned(), |dir| format!("{dir}/{file}"));
        Some(Self::new(&link.owner, &link.repo, &path))
    }
}

/// `id`, or with "-2", "-3", ... when a model from another source has it.
fn free_id(id: ModelId, source: &Source, known: &[&ModelEntry]) -> Result<ModelId, Problem> {
    let taken = |id: &ModelId| {
        known
            .iter()
            .any(|entry| entry.id() == id && Source::of_entry(entry).as_ref() != Some(source))
    };
    let mut free = id.clone();
    let mut number = 1usize;
    // Ends: each round needs another entry of `known`.
    while taken(&free) {
        number += 1;
        let suffix = format!("-{number}");
        let mut name = id.as_str().to_owned();
        name.truncate(MAX_ID_BYTES.saturating_sub(suffix.len()));
        let name = format!("{}{suffix}", name.trim_end_matches('-'));
        free = ModelId::try_from(name).map_err(|_| Problem::BadLink)?;
    }
    Ok(free)
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The sha256 of a file fetched at Check; its size must be the one the tree gave.
pub fn verify_prefetched(bytes: &[u8], expected: u64) -> Result<String, Problem> {
    if expected > MAX_PREFETCH_BYTES {
        return Err(Problem::TooLarge);
    }
    if u64::try_from(bytes.len()).ok() != Some(expected) {
        return Err(Problem::BadResponse(
            "file size differs from the tree".into(),
        ));
    }
    Ok(sha256_hex(bytes))
}

/// The repo name without the "sherpa-onnx-" prefix most such repos share, cut to 40 characters
/// and never ending on a separator.
fn display_name(repo: &str) -> String {
    let name = repo
        .strip_prefix("sherpa-onnx-")
        .filter(|rest| !rest.is_empty())
        .unwrap_or(repo);
    cut_name(name, MAX_NAME_CHARS)
}

fn cut_name(name: &str, max_chars: usize) -> String {
    let cut: String = name.chars().take(max_chars).collect();
    cut.trim_end_matches(['-', '_', '.']).to_owned()
}

/// "TinyASR fr-de" for a link to one TinyASR pack, whose name is what tells it apart.
fn link_name(link: &Link) -> String {
    let repo = display_name(&link.repo);
    let Some(stem) = linked_pack(link) else {
        return repo;
    };
    let room = MAX_NAME_CHARS.saturating_sub(stem.chars().count() + 1);
    let name = format!("{} {stem}", cut_name(&repo, room));
    cut_name(name.trim_start(), MAX_NAME_CHARS)
}

/// ["fr", "de"] for the TinyASR pack "fr-de": its repo's card lists the languages of all packs.
/// Empty unless every part looks like an ISO 639 code, so "model" is not taken for a language.
fn pack_languages(link: &Link) -> Vec<String> {
    let mut languages: Vec<String> = Vec::new();
    for code in linked_pack(link)
        .into_iter()
        .flat_map(|stem| stem.split('-'))
    {
        let is_code =
            (2..=3).contains(&code.len()) && code.bytes().all(|byte| byte.is_ascii_lowercase());
        if !is_code {
            return Vec::new();
        }
        if !languages.iter().any(|known| known == code) {
            languages.push(code.to_owned());
        }
    }
    languages
}

/// The list entry for a detected model whose files all have their sha256.
pub fn build_entry(
    link: &Link,
    info: &RepoInfo,
    detected: &Detected,
) -> Result<ModelEntry, Problem> {
    let files = detected
        .files
        .iter()
        .map(|file| {
            let sha256 = file
                .sha256
                .as_deref()
                .ok_or_else(|| Problem::BadResponse(format!("no sha256 for {}", file.path)))?;
            let name = file.path.rsplit('/').next().unwrap_or(&file.path);
            Ok(serde_json::json!({
                "name": name,
                "url": format!("{HOST}/{}/{}/resolve/{}/{}", link.owner, link.repo, info.sha, file.path),
                "sha256": sha256,
                "size_bytes": file.size,
            }))
        })
        .collect::<Result<Vec<_>, Problem>>()?;
    let mut languages = pack_languages(link);
    if languages.is_empty() {
        languages.clone_from(&info.languages);
    }
    if languages.is_empty() {
        languages.push("und".to_owned());
    }
    let entry = serde_json::json!({
        "id": link_id(link)?.as_str(),
        "tier": "standard",
        "status": "testing",
        "name": link_name(link),
        "languages": languages,
        "license": info.license.as_deref().unwrap_or("unknown"),
        "attribution": format!("{}/{} on Hugging Face", link.owner, link.repo),
        "recommend_min_ram_bytes": null,
        "engine": detected.engine,
        "files": files,
    });
    ModelEntry::parse(&entry.to_string()).map_err(|error| Problem::BadResponse(error.to_string()))
}

/// Asks Hugging Face about `link` and builds the entry to download. Only when the user taps
/// Check: HTTPS only, 15 s per request, API answers at most 1 MiB and never redirected.
///
/// `installed` are the models on the phone. The answer takes a while, so `reserve` has to look
/// again, and settle the id, before the entry is kept.
pub fn check(link: &str, installed: &[ModelEntry]) -> Result<ModelEntry, Problem> {
    check_at(HOST, false, link, installed)
}

/// `entry` with an id that no other model has. The caller holds the lock on the checked entries
/// from reading them until the answer is one of them, so two checks never get one id.
/// The ids of `reserved` are taken too: the models of the list, and those checked before.
pub fn reserve(
    entry: ModelEntry,
    installed: &[ModelEntry],
    reserved: &[ModelEntry],
) -> Result<ModelEntry, Problem> {
    let source = Source::of_entry(&entry).ok_or(Problem::BadLink)?;
    if installed
        .iter()
        .any(|entry| Source::of_entry(entry).as_ref() == Some(&source))
    {
        return Err(Problem::AlreadyAdded);
    }
    let known: Vec<&ModelEntry> = installed.iter().chain(reserved).collect();
    let id = free_id(entry.id().clone(), &source, &known)?;
    Ok(entry.with_id(id))
}

fn check_at(
    base: &str,
    allow_http: bool,
    link: &str,
    installed: &[ModelEntry],
) -> Result<ModelEntry, Problem> {
    let link = parse_link(link)?;
    let sources: Vec<Source> = installed.iter().filter_map(Source::of_entry).collect();
    if Source::of_link(&link).is_some_and(|source| sources.contains(&source)) {
        return Err(Problem::AlreadyAdded);
    }
    let api_limit = u64::try_from(MAX_MANIFEST_BYTES).map_err(|_| Problem::TooLarge)?;
    let api = agent(allow_http, 0);
    let repo = format!("{base}/api/models/{}/{}", link.owner, link.repo);
    let info = parse_revision(&text(get(
        &api,
        &format!("{repo}/revision/{}", link.revision),
        api_limit,
    )?)?)?;
    let tree = parse_tree(&text(get(
        &api,
        &format!("{repo}/tree/{}?recursive=true", info.sha),
        api_limit,
    )?)?)?;
    let mut detected = detect_for_link(&link, &tree)?;
    let source = Source::of_detected(&link, &detected).ok_or(Problem::NoEngine)?;
    if sources.contains(&source) {
        return Err(Problem::AlreadyAdded);
    }
    // `resolve` answers with a same-host redirect to the file.
    let files = agent(allow_http, 5);
    for file in detected
        .files
        .iter_mut()
        .filter(|file| file.sha256.is_none())
    {
        if file.size > MAX_PREFETCH_BYTES {
            return Err(Problem::TooLarge);
        }
        let url = format!(
            "{base}/{}/{}/resolve/{}/{}",
            link.owner, link.repo, info.sha, file.path
        );
        let bytes = get(&files, &url, MAX_PREFETCH_BYTES)?;
        file.sha256 = Some(verify_prefetched(&bytes, file.size)?);
    }
    build_entry(&link, &info, &detected)
}

fn agent(allow_http: bool, max_redirects: u32) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(!allow_http)
        .http_status_as_error(false)
        .max_redirects(max_redirects)
        .timeout_global(Some(TIMEOUT))
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>, Problem> {
    let response = agent.get(url).call().map_err(|error| transport(&error))?;
    let status = response.status().as_u16();
    // Hugging Face answers 401 for a repo that doesn't exist, as for a private one.
    if matches!(status, 401 | 403 | 404) {
        return Err(Problem::NotFound);
    }
    if !(200..=299).contains(&status) {
        return Err(Problem::BadResponse(format!("status {status}")));
    }
    let too_large = || Problem::BadResponse(format!("answer exceeds {limit} bytes"));
    let content_length = response
        .headers()
        .get("content-length")
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.trim().parse::<u64>().ok());
    if content_length.is_some_and(|length| length > limit) {
        return Err(too_large());
    }
    response
        .into_body()
        .into_with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|error| match error {
            ureq::Error::BodyExceedsLimit(_) => too_large(),
            error => transport(&error),
        })
}

fn text(bytes: Vec<u8>) -> Result<String, Problem> {
    String::from_utf8(bytes).map_err(|_| Problem::BadResponse("answer is not UTF-8".into()))
}

fn bad_response(error: serde_json::Error) -> Problem {
    Problem::BadResponse(error.to_string())
}

/// Never formats the ureq error itself, in line with `catalog.rs`.
fn transport(error: &ureq::Error) -> Problem {
    let cause = match error {
        ureq::Error::Timeout(_) => "timed out",
        ureq::Error::HostNotFound => "host not found",
        ureq::Error::ConnectionFailed => "connection failed",
        ureq::Error::Io(_) => "connection error",
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => "secure connection failed",
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => {
            return Problem::BadResponse("redirect refused".into())
        }
        ureq::Error::RequireHttpsOnly(_) => "plain http refused",
        _ => "request failed",
    };
    Problem::Offline(cause.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::{Engine, ModelKind, Status, Tier};
    use sha2::{Digest, Sha256};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    const V3: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";
    const MOON2: &str = "sherpa-onnx-moonshine-tiny-en-quantized-2026-02-27";
    const HI: &str = "sherpa-onnx-indicconformer-hi-ctc-int8";
    const OMNI: &str = "sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12";
    const WHISPER: &str = "sherpa-onnx-whisper-tiny.en";
    const MOON1: &str = "sherpa-onnx-moonshine-tiny-en-int8";
    const V2_FLOAT: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v2";
    const SUPERTONIC: &str = "sherpa-onnx-supertonic-tts-int8-2026-03-06";
    const KOKORO: &str = "kokoro-int8-multi-lang-v1_0";
    const KITTEN: &str = "kitten-nano-en-v0_8-int8";
    const HI_SHA: &str = "a8ffc1367991f55519533c4f83f5bc383a7a35a4";

    /// The real listings, saved from the Hugging Face API on 2026-12-23 (voices: 2026-12-27).
    fn fixture(repo: &str, kind: &str) -> String {
        let path = format!(
            "{}/tests/fixtures/hf/{repo}.{kind}.json",
            env!("CARGO_MANIFEST_DIR")
        );
        std::fs::read_to_string(path).expect("fixture")
    }

    fn tree(repo: &str) -> Vec<RepoFile> {
        parse_tree(&fixture(repo, "tree")).expect("tree")
    }

    fn link(owner: &str, repo: &str, revision: &str, dir: Option<&str>) -> Link {
        Link {
            owner: owner.into(),
            repo: repo.into(),
            revision: revision.into(),
            dir: dir.map(str::to_owned),
            file: None,
        }
    }

    fn file_link(owner: &str, repo: &str, revision: &str, dir: Option<&str>, file: &str) -> Link {
        Link {
            file: Some(file.into()),
            ..link(owner, repo, revision, dir)
        }
    }

    fn names(detected: &Detected) -> Vec<&str> {
        detected.files.iter().map(|f| f.path.as_str()).collect()
    }

    #[test]
    fn accepts_every_link_form() {
        let cases = [
            (
                "https://huggingface.co/csukuangfj/sherpa-onnx-whisper-tiny.en",
                link("csukuangfj", WHISPER, "main", None),
            ),
            (
                "  https://huggingface.co/a/b/  ",
                link("a", "b", "main", None),
            ),
            (
                "https://huggingface.co/a/b?library=x#top",
                link("a", "b", "main", None),
            ),
            (
                "https://huggingface.co/a/b/tree/v1",
                link("a", "b", "v1", None),
            ),
            (
                "https://huggingface.co/a/b/tree/main/int8",
                link("a", "b", "main", Some("int8")),
            ),
            (
                "https://huggingface.co/a/b/blob/main/tokens.txt",
                file_link("a", "b", "main", None, "tokens.txt"),
            ),
            (
                "https://huggingface.co/a/b/blob/0123abc/int8/model.onnx",
                file_link("a", "b", "0123abc", Some("int8"), "model.onnx"),
            ),
            (
                "Some-Owner/repo_1.x",
                link("Some-Owner", "repo_1.x", "main", None),
            ),
        ];
        for (text, expected) in cases {
            assert_eq!(parse_link(text), Ok(expected), "{text}");
        }
    }

    #[test]
    fn refuses_traversal_percent_other_hosts_and_bad_names() {
        let long = "a".repeat(97);
        let cases = [
            "",
            "a",
            "a/b/c",
            "https://huggingface.co/a",
            "https://huggingface.co/a/b/tree/main/../x",
            "https://huggingface.co/a/b/tree/../x",
            "https://huggingface.co/a/b/tree/main/%2e%2e",
            "https://huggingface.co/a/b/tree/main/x/y",
            "https://huggingface.co/a/b/resolve/main/x",
            "https://huggingface.co/a//b",
            "https://example.com/a/b",
            "http://huggingface.co/a/b",
            "https://huggingface.co.evil.com/a/b",
            "huggingface.co/a/b",
            "-a/b",
            ".a/b",
            "a/b c",
            &format!("{long}/b"),
        ];
        for text in cases {
            assert_eq!(parse_link(text), Err(Problem::BadLink), "{text}");
        }
    }

    #[test]
    fn identifies_training_weights_in_a_real_repo_tree() {
        let files = parse_tree(&fixture("moondream-parakeet-ultra", "tree")).expect("tree");
        assert_eq!(
            detect("moondream/parakeet-ultra", &files, None),
            Err(Problem::TrainingWeights)
        );
        assert_eq!(Problem::TrainingWeights.kind(), "trainingWeights");
        let no_weights = [RepoFile {
            path: "README.md".into(),
            size: 12,
            sha256: None,
        }];
        assert_eq!(
            detect("example/no-weights", &no_weights, None),
            Err(Problem::NoEngine)
        );
    }

    #[test]
    fn detects_the_four_engines_in_the_real_trees() {
        let v3 = detect(V3, &tree(V3), None).expect("transducer");
        assert_eq!(v3.engine["type"], "nemo-transducer");
        assert_eq!(v3.engine["encoder"], "encoder.int8.onnx");
        assert_eq!(v3.engine["joiner"], "joiner.int8.onnx");
        assert_eq!(
            names(&v3),
            [
                "decoder.int8.onnx",
                "encoder.int8.onnx",
                "joiner.int8.onnx",
                "tokens.txt"
            ]
        );
        let moon = detect(MOON2, &tree(MOON2), None).expect("moonshine v2");
        assert_eq!(moon.engine["type"], "moonshine-v2");
        assert_eq!(moon.engine["merged_decoder"], "decoder_model_merged.ort");
        assert_eq!(names(&moon).len(), 3);
        let hi = detect(HI, &tree(HI), None).expect("ctc");
        assert_eq!(
            hi.engine,
            serde_json::json!({"type":"nemo-ctc","model":"model.int8.onnx","tokens":"tokens.txt"})
        );
        let omni = detect(OMNI, &tree(OMNI), None).expect("omnilingual");
        assert_eq!(omni.engine["type"], "omnilingual-ctc");
        let tokens = hi
            .files
            .iter()
            .find(|f| f.path == "tokens.txt")
            .expect("tokens");
        assert_eq!(
            (tokens.size, tokens.sha256.as_deref()),
            (2700, None),
            "not LFS"
        );
        let model = hi
            .files
            .iter()
            .find(|f| f.path == "model.int8.onnx")
            .expect("model");
        assert_eq!(
            model.sha256.as_deref(),
            Some("00da0b531b40ca5e85047d228be4737d3d2b2a7c3b02cb47b43c74a512a7db3e")
        );
    }

    #[test]
    fn prefers_int8_when_float_files_sit_beside_them() {
        let mut files = tree(V3);
        for name in ["encoder.onnx", "decoder.onnx", "joiner.onnx"] {
            files.push(RepoFile {
                path: name.into(),
                size: 10,
                sha256: Some("0".repeat(64)),
            });
        }
        let detected = detect(V3, &files, None).expect("transducer");
        assert_eq!(detected.engine["decoder"], "decoder.int8.onnx");
        assert!(names(&detected).iter().all(|n| !n.ends_with("r.onnx")));
    }

    #[test]
    fn detects_whisper_in_the_real_tree_preferring_int8() {
        let whisper = detect(WHISPER, &tree(WHISPER), None).expect("whisper");
        assert_eq!(
            whisper.engine,
            serde_json::json!({
                "type": "whisper",
                "encoder": "tiny.en-encoder.int8.onnx",
                "decoder": "tiny.en-decoder.int8.onnx",
                "tokens": "tiny.en-tokens.txt"
            })
        );
        assert_eq!(
            names(&whisper),
            [
                "tiny.en-decoder.int8.onnx",
                "tiny.en-encoder.int8.onnx",
                "tiny.en-tokens.txt"
            ]
        );
        let mut whisper = whisper;
        for file in &mut whisper.files {
            file.sha256.get_or_insert_with(|| "1".repeat(64));
        }
        let info = RepoInfo {
            sha: HI_SHA.into(),
            license: None,
            languages: vec!["en".into()],
        };
        let entry = build_entry(&link("csukuangfj", WHISPER, "main", None), &info, &whisper)
            .expect("entry");
        assert!(matches!(entry.engine(), Engine::Whisper { .. }));
    }

    fn small(path: &str) -> RepoFile {
        RepoFile {
            path: path.into(),
            size: 10,
            sha256: Some("0".repeat(64)),
        }
    }

    /// The entry `check` would build, with a made-up sha256 for the files it would fetch.
    fn entry_for(owner: &str, repo: &str, detected: &Detected) -> ModelEntry {
        let mut detected = detected.clone();
        for file in &mut detected.files {
            file.sha256.get_or_insert_with(|| "1".repeat(64));
        }
        let info = RepoInfo {
            sha: HI_SHA.into(),
            license: None,
            languages: Vec::new(),
        };
        build_entry(&link(owner, repo, "main", None), &info, &detected).expect("entry")
    }

    #[test]
    fn detects_supertonic_in_the_real_tree_preferring_int8() {
        let mut files = tree(SUPERTONIC);
        let voice = detect(SUPERTONIC, &files, None).expect("supertonic");
        assert_eq!(
            voice.engine,
            serde_json::json!({
                "type": "supertonic",
                "duration_predictor": "duration_predictor.int8.onnx",
                "text_encoder": "text_encoder.int8.onnx",
                "vector_estimator": "vector_estimator.int8.onnx",
                "vocoder": "vocoder.int8.onnx",
                "tts_json": "tts.json",
                "unicode_indexer": "unicode_indexer.bin",
                "voice_style": "voice.bin"
            })
        );
        assert_eq!(
            names(&voice),
            [
                "duration_predictor.int8.onnx",
                "text_encoder.int8.onnx",
                "tts.json",
                "unicode_indexer.bin",
                "vector_estimator.int8.onnx",
                "vocoder.int8.onnx",
                "voice.bin"
            ]
        );
        let entry = entry_for("csukuangfj2", SUPERTONIC, &voice);
        assert!(matches!(entry.engine(), Engine::Supertonic { .. }));
        assert_eq!(entry.kind(), ModelKind::Tts);

        for role in [
            "duration_predictor",
            "text_encoder",
            "vector_estimator",
            "vocoder",
        ] {
            files.push(small(&format!("{role}.onnx")));
        }
        assert_eq!(detect(SUPERTONIC, &files, None), Ok(voice));
        // Without one of its parts it is no voice we can run.
        files.retain(|file| file.path != "tts.json");
        assert!(detect(SUPERTONIC, &files, None).is_err());
    }

    #[test]
    fn detects_kokoro_in_the_real_tree_preferring_int8_and_us_english() {
        let mut files = tree(KOKORO);
        let voice = detect(KOKORO, &files, None).expect("kokoro");
        assert_eq!(
            voice.engine,
            serde_json::json!({
                "type": "kokoro",
                "model": "model.int8.onnx",
                "voices": "voices.bin",
                "tokens": "tokens.txt",
                "lexicon": "lexicon-us-en.txt"
            })
        );
        assert_eq!(
            names(&voice),
            [
                "lexicon-us-en.txt",
                "model.int8.onnx",
                "tokens.txt",
                "voices.bin"
            ]
        );
        let entry = entry_for("csukuangfj", KOKORO, &voice);
        assert!(matches!(entry.engine(), Engine::Kokoro { .. }));
        assert_eq!(entry.kind(), ModelKind::Tts);

        files.push(small("model.onnx"));
        assert_eq!(detect(KOKORO, &files, None), Ok(voice));
        files.retain(|file| file.path != "lexicon-us-en.txt");
        let british = detect(KOKORO, &files, None).expect("british kokoro");
        assert_eq!(british.engine["lexicon"], "lexicon-gb-en.txt");
        // A Chinese lexicon alone can't speak English.
        files.retain(|file| file.path != "lexicon-gb-en.txt");
        assert_eq!(detect(KOKORO, &files, None), Err(Problem::MissingLexicon));
    }

    #[test]
    fn a_voice_without_a_lexicon_is_refused_and_not_taken_for_speech_to_text() {
        assert_eq!(
            detect(KITTEN, &tree(KITTEN), None),
            Err(Problem::MissingLexicon)
        );
        assert_eq!(Problem::MissingLexicon.kind(), "missingLexicon");
    }

    const TINYASR: &str = "TinyASR";
    const TINYASR_SHA: &str = "0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239";

    fn tinyasr_link(path: &str) -> Link {
        parse_link(&format!(
            "https://huggingface.co/TelegramMessenger/TinyASR{path}"
        ))
        .expect("link")
    }

    fn detect_at(path: &str, files: &[RepoFile]) -> Result<Detected, Problem> {
        detect_for_link(&tinyasr_link(path), files)
    }

    #[test]
    fn a_tinyasr_link_must_name_one_of_several_packs() {
        let files = tree(TINYASR);
        for path in [
            "",
            "/tree/main",
            "/tree/main/models",
            // Another file of the folder says nothing about which pack is meant.
            "/blob/main/models/silero_vad.onnx.gz",
        ] {
            assert_eq!(
                detect_at(path, &files),
                Err(Problem::SeveralModels),
                "{path}"
            );
        }
        for path in [
            "/blob/main/models/xx.tzf.gz",
            "/blob/main/fr-de.tzf.gz",
            "/blob/main/train/fr-de.tzf.gz",
        ] {
            assert_eq!(detect_at(path, &files), Err(Problem::NoEngine), "{path}");
        }
    }

    #[test]
    fn a_link_to_a_tinyasr_file_adds_that_pack() {
        let files = tree(TINYASR);
        let info = parse_revision(&fixture(TINYASR, "revision")).expect("revision");
        assert_eq!(info.languages.len(), 74);
        let add = |file: &str| {
            let link = tinyasr_link(&format!("/blob/main/models/{file}"));
            let detected = detect_for_link(&link, &files).expect("pack");
            (
                build_entry(&link, &info, &detected).expect("entry"),
                detected,
            )
        };
        let (french, detected) = add("fr-de.tzf.gz");
        assert_eq!(
            detected.engine,
            serde_json::json!({
                "type": "tiny-asr", "model": "fr-de.tzf.gz",
                "vad": "silero_vad.onnx.gz", "lid": "tinylid.bin.gz"
            })
        );
        assert_eq!(
            names(&detected),
            [
                "models/fr-de.tzf.gz",
                "models/silero_vad.onnx.gz",
                "models/tinylid.bin.gz"
            ]
        );
        assert!(matches!(french.engine(), Engine::TinyAsr { .. }));
        assert_eq!(french.id().as_str(), "hf-telegrammessenger-tinyasr-fr-de");
        assert_eq!(french.name(), Some("TinyASR fr-de"));
        assert_eq!(french.languages(), ["fr", "de"]);
        assert_eq!(french.license(), "apache-2.0");
        assert_eq!(
            french.files()[0].url().as_str(),
            format!("https://huggingface.co/TelegramMessenger/TinyASR/resolve/{TINYASR_SHA}/models/fr-de.tzf.gz")
        );
        let (japanese, _) = add("ja.tzf.gz");
        assert_eq!(japanese.languages(), ["ja"]);
        assert_ne!(japanese.id(), french.id());
    }

    #[test]
    fn a_repo_with_one_tinyasr_pack_needs_no_file_link() {
        let mut files = vec![
            small("README.md"),
            small("mine.tzf.gz"),
            small("mine.tzf"),
            small("silero_vad.onnx"),
        ];
        let detected = detect("mirror", &files, None).expect("pack");
        assert_eq!(
            detected.engine,
            serde_json::json!({"type": "tiny-asr", "model": "mine.tzf.gz", "vad": "silero_vad.onnx"})
        );
        let entry = entry_for("o", "mirror", &detected);
        assert!(matches!(entry.engine(), Engine::TinyAsr { lid: None, .. }));
        assert_eq!(
            (entry.id().as_str(), entry.name()),
            ("hf-mirror", Some("mirror"))
        );

        files.push(small("tinylid.bin"));
        files.push(small("silero_vad.onnx.gz"));
        let detected = detect("mirror", &files, None).expect("pack");
        assert_eq!(detected.engine["lid"], "tinylid.bin");
        assert_eq!(detected.engine["vad"], "silero_vad.onnx.gz");
        // tinylid.bin must not make several packs, or a missing part, look like training weights.
        files.push(small("other.tzf"));
        assert_eq!(detect("mirror", &files, None), Err(Problem::SeveralModels));
        files.retain(|file| !file.path.starts_with("silero_vad"));
        assert_eq!(detect("mirror", &files, None), Err(Problem::NoEngine));
    }

    #[test]
    fn a_tinyasr_pack_in_the_root_ignores_models_in_folders() {
        let files = [
            small("a.tzf"),
            small("silero_vad.onnx"),
            small("other/a.tzf"),
            small("other/silero_vad.onnx"),
        ];
        let detected = detect_at("/blob/main/a.tzf", &files).expect("root pack");
        assert_eq!(names(&detected), ["a.tzf", "silero_vad.onnx"]);
    }

    #[test]
    fn a_tinyasr_file_name_gives_languages_only_when_made_of_codes() {
        let info = |languages: &[&str]| RepoInfo {
            sha: HI_SHA.into(),
            license: None,
            languages: languages.iter().map(|tag| (*tag).to_owned()).collect(),
        };
        let languages = |stem: &str, card: &[&str]| -> Vec<String> {
            let name = format!("{stem}.tzf");
            let link = file_link("o", "r", "main", None, &name);
            let files = [small(&name), small("silero_vad.onnx")];
            let detected = detect_for_link(&link, &files).expect("pack");
            build_entry(&link, &info(card), &detected)
                .expect("entry")
                .languages()
                .to_vec()
        };
        assert_eq!(languages("yue-en-en", &["fr"]), ["yue", "en"]);
        // Words that pass for BCP-47 tags but name no language.
        for stem in ["model", "tiny", "en-US", "en-v2", "uz_latin"] {
            assert_eq!(languages(stem, &["fr"]), ["fr"], "{stem}");
            assert_eq!(languages(stem, &[]), ["und"], "{stem}");
        }
    }

    #[test]
    fn long_tinyasr_names_keep_the_part_that_tells_packs_apart() {
        let entry = |stem: &str| {
            let name = format!("{stem}.tzf");
            let link = file_link(&"o".repeat(90), &"r".repeat(90), "main", None, &name);
            let files = [small(&name), small("silero_vad.onnx")];
            let info = RepoInfo {
                sha: HI_SHA.into(),
                license: None,
                languages: Vec::new(),
            };
            let detected = detect_for_link(&link, &files).expect("pack");
            build_entry(&link, &info, &detected).expect("entry")
        };
        let (french, japanese) = (entry("fr-de"), entry("ja"));
        assert!(french.id().as_str().contains("-fr-de-"));
        assert_ne!(french.id(), japanese.id());
        assert!(french.name().is_some_and(|name| name.ends_with(" fr-de")));
        entry(&"x".repeat(100));
    }

    #[test]
    fn sibling_tinyasr_packs_never_share_an_id() {
        let id = |file: &str| {
            link_id(&tinyasr_link(&format!("/blob/main/models/{file}")))
                .expect("id")
                .to_string()
        };
        assert_eq!(id("fr-de.tzf.gz"), "hf-telegrammessenger-tinyasr-fr-de");
        let long = "x".repeat(70);
        let stems = [
            "fr-de".to_owned(),
            "fr_de".into(),
            "fr.de".into(),
            "fr--de".into(),
            "FR-DE".into(),
            "fr-de-".into(),
            "-fr-de".into(),
            "_".into(),
            "__".into(),
            format!("{long}a"),
            format!("{long}b"),
        ];
        let ids: Vec<String> = stems.iter().map(|s| id(&format!("{s}.tzf.gz"))).collect();
        for (at, one) in ids.iter().enumerate() {
            assert!(one.starts_with("hf-") && one.len() <= 64, "{one}");
            assert!(!ids[..at].contains(one), "{one} twice, for {}", stems[at]);
        }
        // The zipped and the plain file are the same pack.
        for stem in &stems {
            assert_eq!(id(&format!("{stem}.tzf")), id(&format!("{stem}.tzf.gz")));
        }
    }

    /// Hugging Face with these files in every repo, and a check of a link into it.
    fn hub(
        paths: &[&str],
    ) -> impl Fn(&str, &[ModelEntry], &[ModelEntry]) -> Result<ModelEntry, Problem> {
        let files: Vec<_> = paths
            .iter()
            .map(|path| {
                let lfs = serde_json::json!({"oid": "0".repeat(64), "size": 10});
                serde_json::json!({"type": "file", "path": path, "size": 10, "lfs": lfs})
            })
            .collect();
        let tree = serde_json::Value::from(files).to_string().into_bytes();
        let revision = format!("{{\"sha\":\"{HI_SHA}\"}}").into_bytes();
        let base = serve(
            [
                "TelegramMessenger/TinyASR",
                "a-b/c",
                "a/b-c",
                "one/voice",
                "two/voice",
            ]
            .iter()
            .flat_map(|repo| {
                [
                    ok(&format!("/api/models/{repo}/revision/"), revision.clone()),
                    ok(&format!("/api/models/{repo}/tree/"), tree.clone()),
                ]
            })
            .collect(),
        );
        move |link, installed, reserved| {
            let link = format!("https://huggingface.co/{link}");
            reserve(
                check_at(&base, true, &link, installed)?,
                installed,
                reserved,
            )
        }
    }

    /// Adds both links in both orders: each gets its own id, and neither can be added again.
    fn both_can_be_added(paths: &[&str], links: [&str; 2]) {
        let check = hub(paths);
        for [first, second] in [links, [links[1], links[0]]] {
            let one = check(first, &[], &[]).expect(first);
            // Checked but not downloaded yet: the same link keeps its id, another gets its own.
            assert_eq!(
                check(first, &[], std::slice::from_ref(&one)),
                Ok(one.clone())
            );
            let early = check(second, &[], std::slice::from_ref(&one)).expect(second);
            let two = check(second, std::slice::from_ref(&one), &[]).expect(second);
            assert_eq!(early, two);
            assert_ne!(one.id(), two.id());
            assert_ne!(one.files()[0].url(), two.files()[0].url());
            assert!(two.id().as_str().starts_with("hf-"));
            for installed in [[one.clone(), two.clone()], [two.clone(), one.clone()]] {
                for link in links {
                    assert_eq!(
                        check(link, &installed, &[]),
                        Err(Problem::AlreadyAdded),
                        "{link}"
                    );
                }
            }
            // Its own id is remembered by its source, also without the model that had the first.
            assert_eq!(check(second, &[two], &[]), Err(Problem::AlreadyAdded));
        }
    }

    const PACK: &str = "TelegramMessenger/TinyASR/blob/main";

    #[test]
    fn the_same_pack_name_in_two_folders_is_two_models() {
        let id = |dir: &str| {
            link_id(&tinyasr_link(&format!("/blob/main/{dir}/fr-de.tzf.gz")))
                .expect("id")
                .to_string()
        };
        assert_eq!(id("models"), "hf-telegrammessenger-tinyasr-fr-de");
        assert_eq!(id("int8"), "hf-telegrammessenger-tinyasr-int8-fr-de");
        assert_eq!(id("fp16"), "hf-telegrammessenger-tinyasr-fp16-fr-de");
        assert_ne!(id("int_8"), id("int-8"));
        both_can_be_added(
            &[
                "int8/fr-de.tzf.gz",
                "int8/silero_vad.onnx.gz",
                "fp16/fr-de.tzf.gz",
                "fp16/silero_vad.onnx.gz",
            ],
            [
                &format!("{PACK}/int8/fr-de.tzf.gz"),
                &format!("{PACK}/fp16/fr-de.tzf.gz"),
            ],
        );
        // The root and models/ share the plain id.
        both_can_be_added(
            &[
                "fr-de.tzf.gz",
                "silero_vad.onnx.gz",
                "models/fr-de.tzf.gz",
                "models/silero_vad.onnx.gz",
            ],
            [
                &format!("{PACK}/fr-de.tzf.gz"),
                &format!("{PACK}/models/fr-de.tzf.gz"),
            ],
        );
    }

    #[test]
    fn a_pack_named_like_the_hashed_id_of_another_is_its_own_model() {
        let id = |stem: &str| {
            link_id(&tinyasr_link(&format!("/blob/main/models/{stem}.tzf.gz"))).expect("id")
        };
        assert_eq!(id("fr_de"), id("fr-de-e5d26242"), "the case to handle");
        both_can_be_added(
            &[
                "models/fr_de.tzf.gz",
                "models/fr-de-e5d26242.tzf.gz",
                "models/silero_vad.onnx.gz",
            ],
            [
                &format!("{PACK}/models/fr_de.tzf.gz"),
                &format!("{PACK}/models/fr-de-e5d26242.tzf.gz"),
            ],
        );
    }

    #[test]
    fn repos_whose_names_make_one_id_are_different_models() {
        both_can_be_added(
            &["models/ja.tzf.gz", "models/silero_vad.onnx.gz"],
            [
                "a-b/c/blob/main/models/ja.tzf.gz",
                "a/b-c/blob/main/models/ja.tzf.gz",
            ],
        );
        // Other engines too: their ids leave out the owner.
        both_can_be_added(&["model.onnx", "tokens.txt"], ["one/voice", "two/voice"]);
    }

    #[test]
    fn a_model_in_two_folders_of_a_repo_is_two_models_with_any_engine() {
        both_can_be_added(
            &[
                "int8/model.onnx",
                "int8/tokens.txt",
                "fp16/model.onnx",
                "fp16/tokens.txt",
            ],
            ["one/voice/tree/main/int8", "one/voice/tree/main/fp16"],
        );
    }

    #[test]
    fn a_link_without_a_folder_is_judged_by_the_folder_it_leads_to() {
        let folder = |dir: &str| hub(&[&format!("{dir}model.onnx"), &format!("{dir}tokens.txt")]);
        for (old, new) in [("int8/", "fp16/"), ("", "fp16/"), ("int8/", "")] {
            let installed = [folder(old)("one/voice", &[], &[]).expect("old")];
            for link in ["one/voice", "one/voice/tree/v2"] {
                let entry = folder(new)(link, &installed, &[]).expect(link);
                assert_ne!(entry.id(), installed[0].id());
                assert!(entry.files()[0]
                    .url()
                    .as_str()
                    .ends_with(&format!("/{new}model.onnx")));
                assert_eq!(
                    folder(old)(link, &installed, &[]),
                    Err(Problem::AlreadyAdded)
                );
            }
        }
    }

    #[test]
    fn a_folder_that_now_holds_another_kind_of_model_is_not_already_added() {
        let installed =
            [hub(&["a/model.onnx", "a/tokens.txt"])("one/voice", &[], &[]).expect("old")];
        let entry =
            hub(&["a/ja.tzf.gz", "a/silero_vad.onnx.gz"])("one/voice/tree/v2/a", &installed, &[])
                .expect("a pack");
        assert_ne!(entry.id(), installed[0].id());
    }

    #[test]
    fn a_free_id_fits_the_limit_and_skips_every_taken_one() {
        let detected = detect(HI, &tree(HI), None).expect("ctc");
        let long = "x".repeat(80);
        let source = Source::new("new", &long, "model.onnx");
        let id = model_id(&long).expect("id");
        assert_eq!(id.as_str().len(), MAX_ID_BYTES);
        let mut known: Vec<ModelEntry> = Vec::new();
        for n in 1..=11 {
            let free = free_id(id.clone(), &source, &known.iter().collect::<Vec<_>>()).expect("id");
            assert!(known.iter().all(|entry| entry.id() != &free));
            assert!(
                n == 1 || free.as_str().ends_with(&format!("x-{n}")),
                "{free}"
            );
            let other = link(&format!("other{n}"), &long, "main", None);
            let info = RepoInfo {
                sha: HI_SHA.into(),
                license: None,
                languages: Vec::new(),
            };
            let mut detected = detected.clone();
            for file in &mut detected.files {
                file.sha256.get_or_insert_with(|| "1".repeat(64));
            }
            let entry = build_entry(&other, &info, &detected).expect("entry");
            known.push(entry.with_id(free));
        }
    }

    #[test]
    fn a_pack_is_the_same_model_through_any_link_and_revision() {
        let check = hub(&["ja.tzf.gz", "ja.tzf", "silero_vad.onnx.gz"]);
        let links = [
            "one/voice",
            "one/voice/tree/v2",
            "one/voice/blob/main/ja.tzf.gz",
            "one/voice/blob/v2/ja.tzf",
        ];
        for first in links {
            let installed = [check(first, &[], &[]).expect(first)];
            for link in links {
                assert_eq!(
                    check(link, &installed, &[]),
                    Err(Problem::AlreadyAdded),
                    "{first}, then {link}"
                );
            }
        }
    }

    #[test]
    fn a_pack_of_the_list_is_already_added_once_it_is_on_the_phone() {
        let list = crate::manifest::ModelManifest::bundled().expect("list");
        let check = hub(&["models/hi-mr-ur.tzf.gz", "models/silero_vad.onnx.gz"]);
        let link = format!("{PACK}/models/hi-mr-ur.tzf.gz");
        assert_eq!(check(&link, list.models(), &[]), Err(Problem::AlreadyAdded));
        let entry = check(&link, &[], list.models()).expect("not on the phone");
        assert_eq!(entry.id().as_str(), "hf-telegrammessenger-tinyasr-hi-mr-ur");
    }

    #[test]
    fn whisper_files_must_share_one_prefix() {
        let file = |path: &str| RepoFile {
            path: path.into(),
            size: 10,
            sha256: Some("0".repeat(64)),
        };
        let mixed = [
            file("tiny.en-encoder.onnx"),
            file("base-decoder.onnx"),
            file("tiny.en-tokens.txt"),
        ];
        assert_eq!(detect("x", &mixed, None), Err(Problem::NoEngine));
        let float = [
            file("base-encoder.onnx"),
            file("base-decoder.onnx"),
            file("base-tokens.txt"),
        ];
        assert_eq!(
            detect("x", &float, None).expect("float whisper").engine["encoder"],
            "base-encoder.onnx"
        );
    }

    #[test]
    fn moonshine_v1_is_named_but_refused() {
        assert_eq!(detect(MOON1, &tree(MOON1), None), Err(Problem::MoonshineV1));
        let readme = [RepoFile {
            path: "README.md".into(),
            size: 1,
            sha256: None,
        }];
        assert_eq!(detect("x", &readme, None), Err(Problem::NoEngine));
    }

    #[test]
    fn the_float_model_with_external_weights_is_too_large() {
        assert_eq!(
            detect(V2_FLOAT, &tree(V2_FLOAT), None),
            Err(Problem::TooLarge)
        );
    }

    #[test]
    fn models_in_two_folders_need_a_folder_link() {
        let mut files = tree(V3);
        files.extend(tree(MOON2).into_iter().map(|mut f| {
            f.path = format!("moon/{}", f.path);
            f
        }));
        assert_eq!(detect(V3, &files, None), Err(Problem::SeveralModels));
        let moon = detect(V3, &files, Some("moon")).expect("one folder");
        assert_eq!(moon.engine["type"], "moonshine-v2");
        assert!(names(&moon).iter().all(|n| n.starts_with("moon/")));
        assert_eq!(detect(V3, &files, Some("none")), Err(Problem::NoEngine));
    }

    #[test]
    fn ids_are_slugs_of_the_repo_name() {
        let id = |repo: &str| model_id(repo).expect("id").to_string();
        assert_eq!(id(V3), "hf-sherpa-onnx-nemo-parakeet-tdt-0-6b-v3-int8");
        assert_eq!(id("A..B__c-"), "hf-a-b-c");
        let long = id(&format!("{}-{}", "a".repeat(59), "b".repeat(30)));
        assert!(long.len() <= 64 && !long.ends_with('-'), "{long}");
    }

    #[test]
    fn entries_fall_back_to_und_and_unknown_and_are_testing() {
        let info = RepoInfo {
            sha: HI_SHA.into(),
            license: None,
            languages: Vec::new(),
        };
        let mut detected = detect(HI, &tree(HI), None).expect("ctc");
        for file in &mut detected.files {
            file.sha256.get_or_insert_with(|| "1".repeat(64));
        }
        let entry =
            build_entry(&link("daxpatel235", HI, "main", None), &info, &detected).expect("entry");
        assert_eq!(
            entry.id().as_str(),
            "hf-sherpa-onnx-indicconformer-hi-ctc-int8"
        );
        assert_eq!(
            (entry.status(), entry.tier()),
            (Status::Testing, Tier::Standard)
        );
        assert_eq!(entry.languages(), ["und"]);
        assert_eq!(entry.license(), "unknown");
        // The common "sherpa-onnx-" prefix says nothing about the model.
        assert_eq!(entry.name(), Some("indicconformer-hi-ctc-int8"));
        assert_eq!(
            entry.attribution(),
            format!("daxpatel235/{HI} on Hugging Face")
        );
        assert_eq!(entry.recommend_min_ram_bytes(), None);
        assert!(matches!(entry.engine(), Engine::NemoCtc { .. }));
        assert_eq!(
            entry.files()[0].url().as_str(),
            format!("https://huggingface.co/daxpatel235/{HI}/resolve/{HI_SHA}/model.int8.onnx")
        );
        let card = parse_revision(&fixture(V3, "revision")).expect("revision");
        assert_eq!(card.license.as_deref(), Some("cc-by-4.0"));
        assert!(card.languages.contains(&"en".to_owned()) && card.languages.len() == 25);
        let long = RepoInfo {
            sha: HI_SHA.into(),
            license: Some("mit".into()),
            languages: vec!["hi".into()],
        };
        let entry = build_entry(&link("o", &"x".repeat(50), "main", None), &long, &detected)
            .expect("entry");
        assert_eq!(entry.name().map(|n| n.chars().count()), Some(40));
        // Cut at 40 characters, a name never ends on a separator.
        let cut = build_entry(
            &link(
                "o",
                &format!("{}-{}", "a".repeat(39), "b".repeat(5)),
                "main",
                None,
            ),
            &long,
            &detected,
        )
        .expect("entry");
        assert_eq!(cut.name(), Some("a".repeat(39).as_str()));
        assert_eq!(
            (entry.languages(), entry.license()),
            (&["hi".to_owned()][..], "mit")
        );
    }

    #[test]
    fn revision_refuses_private_gated_and_missing_commits_and_drops_bad_tags() {
        let sha = format!("\"sha\":\"{HI_SHA}\"");
        let parse = |body: String| parse_revision(&body);
        assert_eq!(
            parse(format!("{{{sha},\"private\":true}}")),
            Err(Problem::Private)
        );
        assert_eq!(
            parse(format!("{{{sha},\"gated\":\"manual\"}}")),
            Err(Problem::Gated)
        );
        assert_eq!(
            parse(format!("{{{sha},\"disabled\":true}}")),
            Err(Problem::NotFound)
        );
        assert_eq!(parse("{\"private\":false}".into()), Err(Problem::NoCommit));
        assert_eq!(parse("{\"sha\":\"main\"}".into()), Err(Problem::NoCommit));
        let info = parse(format!(
            "{{{sha},\"gated\":false,\"cardData\":{{\"language\":\"multilingual\",\"license\":\" \"}}}}"
        ))
        .expect("public");
        assert_eq!((info.languages.len(), info.license), (0, None));
    }

    #[test]
    fn prefetched_files_must_match_the_tree_size_and_stay_small() {
        let digest = verify_prefetched(b"abc", 3).expect("hash");
        assert_eq!(
            digest,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(matches!(
            verify_prefetched(b"abc", 4),
            Err(Problem::BadResponse(_))
        ));
        assert_eq!(
            verify_prefetched(b"", MAX_PREFETCH_BYTES + 1),
            Err(Problem::TooLarge)
        );
    }

    /// Serves each request by the first route whose path prefix matches; 404 otherwise.
    fn serve(routes: Vec<(String, String, Vec<u8>)>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").expect("listener");
        let address = listener.local_addr().expect("address");
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.expect("accept");
                let mut request = [0u8; 4096];
                let read = stream.read(&mut request).expect("request");
                let request = String::from_utf8_lossy(&request[..read]);
                let path = request.split(' ').nth(1).unwrap_or("").to_owned();
                let (head, body) = routes
                    .iter()
                    .find(|(prefix, _, _)| path.starts_with(prefix.as_str()))
                    .map(|(_, head, body)| (head.clone(), body.clone()))
                    .unwrap_or_else(|| (status("404 Not Found", 0), Vec::new()));
                stream.write_all(head.as_bytes()).expect("head");
                let _ = stream.write_all(&body);
            }
        });
        format!("http://{address}")
    }

    fn status(line: &str, length: usize) -> String {
        format!("HTTP/1.1 {line}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")
    }

    fn ok(prefix: &str, body: Vec<u8>) -> (String, String, Vec<u8>) {
        (prefix.into(), status("200 OK", body.len()), body)
    }

    const API: &str = "/api/models/daxpatel235/sherpa-onnx-indicconformer-hi-ctc-int8";
    const LINK: &str = "https://huggingface.co/daxpatel235/sherpa-onnx-indicconformer-hi-ctc-int8";

    #[test]
    fn checks_revision_then_tree_then_prefetches_tokens() {
        let tokens = vec![b't'; 2700];
        let resolve = format!("/daxpatel235/{HI}/resolve/{HI_SHA}/tokens.txt");
        let base = serve(vec![
            ok(&format!("{API}/revision/main"), fixture(HI, "revision").into_bytes()),
            ok(&format!("{API}/tree/{HI_SHA}?recursive=true"), fixture(HI, "tree").into_bytes()),
            (resolve, "HTTP/1.1 307 Temporary Redirect\r\nLocation: /cache/tokens.txt\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(), Vec::new()),
            ok("/cache/tokens.txt", tokens.clone()),
        ]);
        let entry = check_at(&base, true, LINK, &[]).expect("entry");
        assert_eq!(
            entry.id().as_str(),
            "hf-sherpa-onnx-indicconformer-hi-ctc-int8"
        );
        assert_eq!(
            (entry.languages(), entry.license()),
            (&["hi".to_owned()][..], "mit")
        );
        let tokens_file = entry
            .files()
            .iter()
            .find(|f| f.name().as_str() == "tokens.txt")
            .expect("tokens");
        let digest: String = Sha256::digest(&tokens)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(tokens_file.sha256().as_str(), digest);
        assert_eq!(tokens_file.size_bytes(), 2700);
    }

    #[test]
    fn refuses_private_gated_missing_oversized_and_redirected_answers() {
        let revision =
            |body: String| serve(vec![ok(&format!("{API}/revision/main"), body.into_bytes())]);
        let check = |base: String| check_at(&base, true, LINK, &[]);
        assert_eq!(
            check(revision(format!(
                "{{\"sha\":\"{HI_SHA}\",\"private\":true}}"
            ))),
            Err(Problem::Private)
        );
        assert_eq!(
            check(revision(format!(
                "{{\"sha\":\"{HI_SHA}\",\"gated\":\"auto\"}}"
            ))),
            Err(Problem::Gated)
        );
        assert_eq!(check(serve(Vec::new())), Err(Problem::NotFound));
        let unauthorized = serve(vec![(
            API.into(),
            status("401 Unauthorized", 0),
            Vec::new(),
        )]);
        assert_eq!(check(unauthorized), Err(Problem::NotFound));
        assert!(matches!(
            check(revision(" ".repeat(1024 * 1024 + 1))),
            Err(Problem::BadResponse(_))
        ));
        let redirect = serve(vec![(
            API.into(),
            "HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
            Vec::new(),
        )]);
        assert!(matches!(check(redirect), Err(Problem::BadResponse(_))));
        assert!(matches!(
            check_at(&serve(Vec::new()), false, LINK, &[]),
            Err(Problem::Offline(_))
        ));
        let closed = TcpListener::bind("127.0.0.1:0").expect("listener");
        let offline = format!("http://{}", closed.local_addr().expect("address"));
        drop(closed);
        assert!(matches!(check(offline), Err(Problem::Offline(_))));
    }

    #[test]
    fn an_installed_pack_is_refused_before_any_network() {
        const JA: &str = "https://huggingface.co/one/voice/blob/main/ja.tzf";
        let pack = hub(&["ja.tzf.gz", "silero_vad.onnx.gz"]);
        let installed = [pack("one/voice/blob/main/ja.tzf.gz", &[], &[]).expect("pack")];
        let closed = TcpListener::bind("127.0.0.1:0").expect("listener");
        let offline = format!("http://{}", closed.local_addr().expect("address"));
        drop(closed);
        assert_eq!(
            check_at(&offline, true, JA, &installed),
            Err(Problem::AlreadyAdded)
        );
        assert_eq!(
            check_at(&offline, true, "bad link", &installed),
            Err(Problem::BadLink)
        );
    }

    #[test]
    fn the_real_api_is_huggingface_over_https() {
        assert_eq!(HOST, "https://huggingface.co");
    }
}
