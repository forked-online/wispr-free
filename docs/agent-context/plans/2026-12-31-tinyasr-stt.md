# Plan — Telegram TinyASR On-Device STT (#147)

State: Approved by maintainer (2026-12-31). Ready for red-first TDD implementation on branch `feature/tinyasr-stt` (PR against `develop`).

## Decisions locked by maintainer (2026-12-31)

1. **Crate source:** crates.io `tinyasr = "=0.1.0"` (169 KiB, `GPL-3.0-or-later`, zero transitive dependencies) + `flate2` (`1.1`, `default-features = false, features = ["rust_backend"]`, already in `Cargo.lock` as `1.1.11`).
   - Do **not** use a git dependency on `dkaraush/tinyasr` (that git repo commits ~1.4 GB of `.tzf.gz` model files).
2. **Bundled catalog (`models.json` revision 4):** 4 `TelegramMessenger/TinyASR` packs pinned to commit `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`, all `status: "testing"` until verified on the iQOO Neo 10, each paired with `silero_vad.onnx.gz` + `tinylid.bin.gz`:
   - `tinyasr-en-es-it-pt` (`en`, `es`, `it`, `pt`)
   - `tinyasr-hi-mr-ur` (`hi`, `mr`, `ur`)
   - `tinyasr-ta-te-kn-ml` (`ta`, `te`, `kn`, `ml`)
   - `tinyasr-gu-bn-pa-si-or-as` (`gu`, `bn`, `pa`, `si`, `or`, `as`)
3. **Hugging Face import:** support `.tzf.gz` / `.tzf` packs (both single-pack repos/folders and direct `/blob/<rev>/<dir>/<file>.tzf.gz` links into multi-pack repos like `TelegramMessenger/TinyASR`).

## Spike evidence (2026-12-31, Linux laptop + Android cross-check)

- `tinyasr = "=0.1.0"` compiled cleanly for `x86_64-unknown-linux-gnu` and `aarch64-linux-android` (`1.11 s`), zero new `.so` libraries.
- Loaded all 4 pinned `.tzf.gz` packs + `silero_vad.onnx.gz` + `tinylid.bin.gz` via `flate2::read::GzDecoder`:
  - `en-es-it-pt.tzf.gz`: `langs=["en", "es", "it", "pt"]`, `tinylid` detected `("en", 0.956)` in 110 ms, transcribed `short-01.wav` in 133 ms (0.0% WER).
  - `hi-mr-ur.tzf.gz`: `langs=["hi", "hi-Deva", "mr", "mr-Deva", "ur"]` (`hi`/`mr` use Devanagari + `.`; `hi-Deva`/`mr-Deva` use Devanagari + danda `।`; `ur` uses Urdu script).
  - `ta-te-kn-ml.tzf.gz`: `langs=["ta", "te", "kn", "ml"]`.
  - `gu-bn-pa-si-or-as.tzf.gz`: `langs=["gu", "bn", "pa", "si", "or", "as"]`.
- Full 20-clip LibriSpeech benchmark on `en-es-it-pt.tzf` (4 threads, `beam=4`, `tinyasr` `c2e03f2`): **5.99% WER**, **0.61 s / 0.91 s** (30 s p50/p95), **4.2 s** on 2-min clip, **164.1 MB peak RSS**, **0** false silence hypotheses — passes all three Wispr Free bars (`<= 8% WER`, `<= 3 s p95`, `<= 1.2 GB RSS`).

## Pinned files (`TelegramMessenger/TinyASR` @ `0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239`)

Base URL: `https://huggingface.co/TelegramMessenger/TinyASR/resolve/0b8ad96c026b90e3d47e20fa2b3d7b0c87a68239/models/`

| File | `size_bytes` | `sha256` | Uncompressed bytes |
|---|---:|---|---:|
| `silero_vad.onnx.gz` | `1936861` | `4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13` | `2204103` |
| `tinylid.bin.gz` | `3877996` | `40237963d6012b31ac8a62a3efe887f0a1a1a07ed6dd99bf0b3e48b739029876` | `4443098` |
| `en-es-it-pt.tzf.gz` | `32201841` | `7f2dcfcf16abd076769291aff538afa48ae08697c1ec69b90c7b9896f28b2e20` | `36923569` |
| `hi-mr-ur.tzf.gz` | `31845582` | `e3e961db0dfb0fc7508b70015280a1e7aae97d5a458840ca08b7d475e59a94ed` | `42916681` |
| `ta-te-kn-ml.tzf.gz` | `38749394` | `650a602c38c3472f0edc7aed79419fa059dc1b8887dc2e49e2333503add04853` | `43324246` |
| `gu-bn-pa-si-or-as.tzf.gz` | `38290793` | `5199fb8981ed019731d7baa1b078043607814b9c10ee76f0ef741a4583d9c83d` | `42788832` |

## Technical design

### 1. Cargo features & dependencies
- `crates/wispr-core/Cargo.toml`:
  - Feature `tinyasr = ["dep:tinyasr", "dep:flate2"]`.
  - `tinyasr = { version = "=0.1.0", optional = true }`
  - `flate2 = { version = "1.1", default-features = false, features = ["rust_backend"], optional = true }`
  - Update `wispr-bench` `required-features = ["bench", "sherpa", "tinyasr"]`.
- `crates/wispr-android/Cargo.toml`:
  - `wispr-core = { path = "../wispr-core", features = ["sherpa", "tinyasr"] }`
- `app/src-tauri/Cargo.toml`: unchanged (no `tinyasr` feature — keeps `libwispr_app_lib.so` lean).
- `.github/workflows/ci.yml`: include `tinyasr` in the feature Clippy and test steps (`--features sherpa,tinyasr,bench`).

### 2. Manifest (`crates/wispr-core/src/manifest.rs`)
- Add variant to `Engine` (`#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]`):
  ```rust
  TinyAsr {
      model: SafeFileName,
      vad: SafeFileName,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      lid: Option<SafeFileName>,
  }
  ```
- `Engine::kind()` returns `ModelKind::Stt` for `Engine::TinyAsr { .. }`.
- Mirror in `RawEngine::TinyAsr` and `referenced_files()` (include `model`, `vad`, and `lid` if `Some`).
- Do **not** add any new top-level fields to `RawEntry` so shipped `v0.1.0` parses `models.json` revision 4 cleanly (ignoring `"tiny-asr"` entries). Verify with a unit test or the tagged `v0.1.0` parser.

### 3. TinyASR transcriber (`crates/wispr-core/src/tinyasr_stt.rs`)
- Gated behind `#[cfg(feature = "tinyasr")]`, exported from `crates/wispr-core/src/lib.rs`.
- Follow `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]` — zero panics on bad/corrupt/oversized inputs.
- **Bounded file loader (`read_model_bytes`):**
  - If filename ends with `.gz`: wrap `File` in `flate2::read::GzDecoder`, read with `.take(max_bytes + 1)`, return `CoreError::TooLarge` (or `CoreError::Transcription` with safe message) if output exceeds `max_bytes`, and return an error on corrupt gzip streams.
  - Otherwise: check file metadata `len() <= max_bytes` and read bounded bytes (`.take(max_bytes + 1)`).
  - Caps: `MAX_TZF_BYTES = 256 MiB`, `MAX_VAD_BYTES = 16 MiB`, `MAX_LID_BYTES = 32 MiB`.
- **`TinyAsrTranscriber::load(store, entry, threads)`:**
  - Reject non-STT entries (`CoreError::WrongModelKind`), uninstalled entries (`CoreError::ModelNotInstalled`), and non-`TinyAsr` engines (`CoreError::Transcription`).
  - Load `tinyasr::Models::load(tinyasr::Files { asr: &asr, vad: &vad })`, call `models.set_threads(usize::from(threads.get()))`.
  - If `lid` is `Some(lid_name)`: load `tinyasr::lid::Model::from_bytes(&lid_bytes)`, call `lid.set_vad(&vad)` and `lid.set_threads(usize::from(threads.get()))`.
  - Compute `candidate_langs: Vec<String>` by intersecting `entry.languages()` against `models.langs()` (case-insensitive exact match, or base subtag match when `entry.languages()` is e.g. `["hi", "mr", "ur"]` — prefer exact code `"hi"` over `"hi-Deva"` when both exist in `models.langs()`, and avoid passing both `"hi"` and `"hi-Deva"` unless requested). If `entry.languages()` is empty, `"und"`, or has no overlap with `models.langs()`, fall back to all `models.langs()`.
- **`impl Transcriber for TinyAsrTranscriber`:**
  - If `samples_16k_mono.is_empty()` → `Ok(String::new())`.
  - Choose languages for `tinyasr::Transcription::new(&self.models, samples_16k_mono, &langs, tinyasr::DEFAULT_BEAM)`:
    - If `candidate_langs.len() == 1`: use that single language directly (skip `tinylid`).
    - Else if `self.lid` is `Some(lid)`:
      - `let speech = lid.speech(samples_16k_mono);`
      - `let input = speech.as_deref().unwrap_or(samples_16k_mono);`
      - `let probs = lid.predict_parallel(input, tinyasr::lid::Mode::Fast);`
      - `let restricted = lid.restrict(&probs, &candidate_refs);`
      - Pick the highest-probability language from `lid.top(&restricted, restricted.len())` that is not `"other"` and matches a code in `candidate_langs` (case-insensitive exact or base-subtag match); if found, pass `&[matched]`, else fall back to `&candidate_refs`.
    - Else: pass `&candidate_refs`.
  - Assemble words: iterate `for piece in transcription { for word in piece { ... } }`, inserting `' '` when `!word.join && !out.is_empty() && !out.ends_with('\n')`, then `out.push_str(&word.text)`. Return `Ok(out.trim().to_owned())`.
  - Never log transcript text.
- **Engine dispatch (`crates/wispr-android/src/lib.rs` & `crates/wispr-core/examples/wispr-bench.rs`):**
  - Change `Engine.session` in `wispr-android/src/lib.rs` from `Mutex<Session<SherpaTranscriber>>` to `Mutex<Session<Box<dyn wispr_core::transcribe::Transcriber>>>`.
  - In `Engine::open(&store, &entry)`: match `entry.engine()`:
    - `Engine::TinyAsr { .. }` → `Box::new(TinyAsrTranscriber::load(store, entry, threads)?)`
    - other STT engines → `Box::new(SherpaTranscriber::load(store, entry, threads)?)`
    - TTS engines → `Err(BindError::WrongModelKind)` (preserving existing behavior!).
  - In `crates/wispr-core/src/sherpa.rs`: return a clean error (`CoreError::Transcription`) for `Engine::TinyAsr { .. }`.
  - In `crates/wispr-core/examples/wispr-bench.rs`: dispatch `Engine::TinyAsr` to `TinyAsrTranscriber` so `wispr-bench` can benchmark TinyASR models directly too.

### 4. Bundled catalog & memory estimates
- `crates/wispr-core/assets/models.json`: bump `"revision": 3` → `"revision": 4`, append the 4 TinyASR entries with exact pinned URLs, SHA-256s, byte sizes, `tier: "lite"`, `status: "testing"`, `recommend_min_ram_bytes: null`, `license: "Apache-2.0"`, and attribution crediting both Telegram TinyASR (Apache-2.0) and Silero VAD (MIT).
- Check `app/src-tauri/src/models.rs` `peak_bytes` / memory estimate helper: ensure TinyASR models estimate ~170 MB (or sensible default from file size / engine type) rather than a wrong high fallback.

### 5. Hugging Face `.tzf(.gz)` import (`crates/wispr-core/src/huggingface.rs`)
- Add `pub file: Option<String>` to `Link` (populated on `/blob/<rev>/<file>` and `/blob/<rev>/<dir>/<file>`; `None` on bare repo and `/tree/...`).
- Keep all existing `parse_link` / `detect` / `build_entry` behavior unchanged for non-TinyASR repos.
- In `detect`:
  - Support optional `file: Option<&str>` (or pass `&Link` / keep `detect` compatible with existing callers and add `detect_for_link` or `file: Option<&str>` parameter).
  - For a folder containing `silero_vad.onnx.gz` or `silero_vad.onnx` (prefer `.gz`):
    - Optional `tinylid.bin.gz` or `tinylid.bin` (prefer `.gz`).
    - Collect `*.tzf.gz` and `*.tzf` in that folder.
    - If `file` is `Some(target)` and `target` ends with `.tzf.gz` or `.tzf`:
      - If `target` is in the folder → `Found::Model` with `{"type": "tiny-asr", "model": target, "vad": vad, "lid": lid}` (omit `"lid"` if absent).
      - Else → `Found::Nothing`.
    - If `file` is `None`:
      - If exactly 1 `.tzf.gz` / `.tzf` candidate (if both `foo.tzf.gz` and `foo.tzf` exist, prefer `.gz`) → `Found::Model`.
      - If >1 distinct `.tzf` models in the folder → return `Problem::SeveralModels` (note: do NOT fall through to `TrainingWeights` because `tinylid.bin` or `.bin` files exist!).
- In `build_entry`:
  - When `link.file` selects a `.tzf.gz` / `.tzf` file, include its stem (stripped of `.tzf.gz` / `.tzf`) in the generated `hf-<slug>` ID and display name so multiple packs from `TelegramMessenger/TinyASR` get distinct IDs and readable names (e.g. `hf-telegrammessenger-tinyasr-fr-de`, `"TinyASR fr-de"`).
  - When `link.file` selects a `.tzf.gz` / `.tzf` file whose stem splits on `-` into 1+ valid BCP-47 language tags (`valid_language_tag`, e.g., `fr-de` → `["fr", "de"]`, `ja` → `["ja"]`), use those tags as `languages` instead of the repo's 75-language `cardData.language` list!
- Add unit tests + real HF tree fixture for `TelegramMessenger/TinyASR` covering:
  - Whole repo / `tree/main/models` → `Problem::SeveralModels`
  - `blob/main/models/fr-de.tzf.gz` → `Engine::TinyAsr` with `fr-de.tzf.gz`, `silero_vad.onnx.gz`, `tinylid.bin.gz`, languages `["fr", "de"]`
  - `blob/main/models/ja.tzf.gz` → distinct `ModelId` from `fr-de.tzf.gz`
  - Single-pack mirror repo without `tinylid` → `Engine::TinyAsr` with `lid: None`
  - Missing `silero_vad.onnx(.gz)` → `Problem::NoEngine`

### 6. UI copy & licenses
- `app/src/copy.ts`:
  - Add `"tiny-asr": "TinyASR"` to `ENGINES`.
  - Add `MODELS_BY_ID.stt` descriptions for `tinyasr-en-es-it-pt`, `tinyasr-hi-mr-ur`, `tinyasr-ta-te-kn-ml`, `tinyasr-gu-bn-pa-si-or-as`.
- `scripts/licenses/texts/silero-vad-mit.txt`: verbatim Silero VAD MIT license (`Copyright (c) 2020-present Silero Team`).
- `scripts/licenses.mjs` + `scripts/licenses.test.mjs`:
  - Allow `"GPL-3.0-or-later"` in `ALLOWED` and match it in `SIGNATURES`.
  - Map all 4 TinyASR catalog model IDs in `MODEL_TEXTS` to `["Apache-2.0.txt", "silero-vad-mit.txt"]`.
  - Run `node scripts/licenses.mjs` and `node scripts/licenses.mjs --check` to update `NOTICE.md` and `app/src/licenses.json`.
- `docs/agent-context/STATUS.md` & `docs/agent-context/KNOWN-GAPS.md`:
  - Update `STATUS.md` (record #147 implementation + note PR #145 merged Slice 5).
  - Add `KNOWN-GAPS.md` row for TinyASR on-device verification (iQOO Neo 10 latency/RAM/Indian speech accuracy + note that crates.io `0.1.0` predates upstream `main`'s 2.5× ARM64 LID speedup and Apache-2.0 relicense).

## Acceptance & verification commands
All must exit 0 (red-first TDD for every behavior change):
1. `cargo fmt --all -- --check`
2. `cargo clippy --workspace --all-targets -- -D warnings`
3. `cargo clippy -p wispr-core --features sherpa,tinyasr,bench --all-targets -- -D warnings`
4. `cargo test --workspace`
5. `cargo test -p wispr-core --features sherpa,tinyasr,bench --all-targets`
6. Real-model integration test (ignored by default, run explicitly with `~/.cache/wispr-free/tinyasr-spike`!): loads `en-es-it-pt.tzf.gz` + `silero_vad.onnx.gz` + `tinylid.bin.gz` via `TinyAsrTranscriber` and `wispr_android::Engine::load_model`, transcribes `bench/clips/short-01.wav` cleanly, and verifies corrupt/oversized gzip rejection.
7. `cd app && pnpm tsc --noEmit && pnpm test`
8. `node --test scripts/licenses.test.mjs`
9. Android build + JVM tests + lint + release APK + `scripts/check-apk.sh` (exact 5 `.so` libraries, 16 KB aligned) + `node scripts/licenses.mjs --check`.
10. Verify `v0.1.0` manifest parser compatibility with `models.json` revision 4.
