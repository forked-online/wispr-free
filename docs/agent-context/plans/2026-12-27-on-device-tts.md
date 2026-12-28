# On-device text-to-speech (TTS) for Wispr Free

Issue: Epic [#134](https://github.com/forked-online/wispr-free/issues/134) — Slices [#135](https://github.com/forked-online/wispr-free/issues/135), [#136](https://github.com/forked-online/wispr-free/issues/136), [#137](https://github.com/forked-online/wispr-free/issues/137), [#138](https://github.com/forked-online/wispr-free/issues/138), [#144](https://github.com/forked-online/wispr-free/issues/144). Owner: maintainer. Date: 2026-12-27. State: **the first four slices are reviewed and squash-merged into `develop`: `#135` (PR #139), `#136` (PR #140), `#137` (PR #141), `#138` (PR #142). The polish PR #143 (`18fb46d`) added the Supertonic privacy guard and the Unicode credits. Slice 5 (`#144`, speaker previews and the hold menu's Voice) is implemented on `feature/tts-voice-studio`, not reviewed or pushed. The [on-device checks](#on-device-checks-maintainer-iqoo-neo-10-snapdragon-8s-gen-4) on the iQOO Neo 10 remain before `develop` goes to `main`.** Target branch: `develop`.

## WHAT

Today Wispr Free is one-way: it downloads offline speech-to-text (STT) models (curated catalog or Hugging Face URL), benchmarks them on the user's phone (`:compare`), and dictates into editable Android fields.

Wanted: offline, on-device **text-to-speech (TTS)** built on the same `sherpa-onnx 2.0.4` runtime, model manager, Hugging Face importer, and on-device benchmark loop — specifically tuned for listening to long AI agent replies on a phone without reading fatigue.

1. **Models screen (STT + TTS):**
   - A top switcher toggles **Speech to text** and **Text to speech** in `Models.tsx`.
   - TTS keeps its own active model (`active-tts-model.json`), separate from the active STT model (`active-model.json`).
   - Curated English catalog ships **Supertonic int8** (OpenRAIL-M, 96 MB, recommended default), **Supertonic 3 int8** (OpenRAIL-M, 145 MB, `testing`), and **Kokoro int8 v1.0** (Apache-2.0, 148 MB EN subset, `testing`).
   - **Add from Hugging Face** (`#127`) detects Supertonic and Kokoro repos automatically, hashes non-LFS metadata files, shows Download / Disk / Memory + low-RAM warnings, and downloads through the existing verified pipeline.
   - **Compare** (`#93`) runs one fixed ~15 s agent-style test paragraph through every downloaded TTS model in isolated `:compare` processes, showing load time, time-to-first-audio (TTFA), real-time factor (RTF), peak RAM (`VmHWM`), and a **Play sample** button so the user judges speed and voice quality on their phone.
2. **Trigger from any Android app (no Accessibility expansion):**
   - Selecting text in any app shows **"Speak"** (`ACTION_PROCESS_TEXT`) in Android's text-selection menu.
   - Android's Share sheet shows **"Speak with Wispr"** and **"Add to Wispr queue"** (`ACTION_SEND`, `text/plain`).
   - Neither requires Accessibility permissions or launching the Tauri WebView.
3. **Agent-friendly speech cleanup (offline, 0 ms):**
   - Before synthesis, Rust cleans markdown, skips multi-line fenced code blocks (*"Code block skipped."*), shortens URLs and file paths, splits `camelCase`/`snake_case`, expands numbers to words (required for lexicon models like Kokoro), and splits into sentences so audio starts on sentence 1.
4. **Background playback + compact mini-player:**
   - A native Kotlin translucent bottom-sheet player starts immediately (<100 ms) and binds to a foreground `mediaPlayback` `TtsPlaybackService` (`:tts` process) with Android `MediaSession` controls.
   - Dismissing the sheet or locking the screen keeps audio playing with lock-screen and earbud Play/Pause/Skip/Stop controls.
   - Controls: Play/Pause, Stop, Skip sentence / next queued item, Speed (`1.0x`, `1.25x`, `1.5x`, `1.75x`, `2.0x`), Voice/Speaker picker (`sid`), and a "Queue" toggle when replacing vs stacking replies.
   - Sending a new text while playing **replaces immediately** by default; choosing **"Add to Wispr queue"** (or tapping Queue) appends to an in-memory queue.
   - After playback finishes or stops, the TTS model is unloaded after 10 s idle (mirroring `EngineHolder`).

## WHY

The maintainer runs many concurrent coding/work agents from their phone. Reading dense multi-session agent output on a small screen causes severe brain fatigue and context-switching friction.

### Spike evidence (2026-12-27, verified on `vixyz` laptop `i5-1135G7`, 4 threads, `sherpa-onnx 2.0.4`)

We verified `third_party/sherpa-onnx/sherpa-onnx-v2.0.4-android.tar.bz2` (`arm64-v8a/libsherpa-onnx-c-api.so`) already exports `SherpaOnnxCreateOfflineTts`, `SherpaOnnxOfflineTtsGenerateWithConfig`, `SherpaOnnxOfflineTtsGenerateWithCallback`, `SherpaOnnxOfflineTtsNumSpeakers`, and `SherpaOnnxOfflineTtsSampleRate`. **Zero new native libraries or Gradle/Cargo dependencies are required.**

Running a 4-sentence agent-update clip (~18 s) in isolated Linux processes produced:

| Model | License | Disk | Sample rate | Voices | Load | Synth / Audio | RTF | Peak RSS (`VmHWM`) | Notes |
|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| **Supertonic int8** (`2026-03-06`) | OpenRAIL-M | 92 MB | 44.1 kHz | 10 | 400 ms | 0.73 s / 18.5 s | **0.040** | **265.5 MB** | Zero warnings; reads `131` natively |
| **Kokoro int8** (`v1.0` EN) | Apache-2.0 | 142 MB | 24 kHz | 54 | 1,088 ms | 15.50 s / 15.8 s | 0.981 | 425.5 MB | `OOV word skipped: '131'`; `--kokoro-lang` ignored |
| *Kitten Nano int8 (`v0.8`, deferred)* | Apache-2.0 | 27 MB (+6 MB lex) | 24 kHz | 8 | 959 ms | 4.65 s / 17.6 s | 0.264 | 382.9 MB | No lexicon in repo; Kokoro lexicon triggers `Skip unknown token: 'ᵊ'` |

Key spike findings that shaped this design:
1. **`sherpa-onnx >= 2.0.0` ignores `espeak-ng` (`data_dir`)** (`sherpa-onnx-2.0.4/src/tts.rs`). Lexicon-based models (Kokoro) silently drop numbers (`'131'`) unless normalized into words beforehand.
2. **Supertonic is self-contained** (character/unicode indexer + `tts.json` + `voice.bin`), 25× faster than real-time on laptop CPU, and lowest peak RAM. Its weights are under OpenRAIL-M, which has use restrictions; MIT covers only the sample code (corrected 2026-12-28, first noted as MIT).
3. **Sentence chunking must live in Rust:** Supertonic returned `chunks=1` even with `max_num_sentences = 1`. Calling `generate_with_config` sentence-by-sentence in Rust guarantees `<250 ms` TTFA and immediate cancellation/skip across all engines.
4. **Maintainer listened to all three WAVs (2026-12-27)** and selected **Supertonic** and **Kokoro** ("the first 2 voices") for v1; Kitten is deferred.

## HOW

### Current flow traced (2026-12-27)

- `crates/wispr-core/src/manifest.rs`: `Engine` is a tagged enum (`#[serde(tag = "type", rename_all = "kebab-case", deny_unknown_fields)]`). `RawEntry` uses `#[serde(deny_unknown_fields)]`. `ModelManifest::parse_fetched` filters out entries with `has_unknown_engine(model)` **before** deserializing `RawEntry`.
- `crates/wispr-core/src/store.rs`: `<root>/models/<id>/.entry.json` stores each installed model's entry; `<root>/active-model.json` stores the active STT model ID.
- `crates/wispr-core/src/huggingface.rs`: parses HF URLs, fetches commit SHA + recursive tree, extracts LFS sha256s, prefetches non-LFS files (`<= 4 MiB`), detects engines, and outputs a validated `ModelEntry`.
- `crates/wispr-core/src/compare.rs`: saves numbers only to `<root>/compare-results.json`.
- `crates/wispr-android/src/lib.rs`: UniFFI exports (`Engine`, `installed_models`, `active_model`, `activate_model`, etc.) compiled into `libwispr_android.so`.
- `android/dictation/src/main/kotlin/online/forked/wisprfree/dictation/`:
  - `engine/EngineHolder.kt`: single worker thread, 10 s idle unload, `modelsRoot(context) = File(context.dataDir, "speech")`.
  - `compare/CompareService.kt`: `:compare` isolated service communicating over `Messenger` + read-only `SharedMemory`.
- `app/src-tauri/src/{lib.rs,models.rs,compare.rs}` + `app/src/Models.tsx`: Tauri commands and React Models UI.
- `scripts/check-apk.sh`: asserts the APK contains **exactly 5** `arm64-v8a` `.so` files and 16 KB alignment.
- `scripts/licenses.mjs`: requires every non-CC-BY-4.0 bundled model in `models.json` to have its own license text file in `scripts/licenses/texts/` mapped in `MODEL_TEXTS`.

### End-to-end architecture

```mermaid
flowchart TD
  subgraph Triggers["Android Triggers (zero WebView boot)"]
    PT["ACTION_PROCESS_TEXT ('Speak')"]
    SH1["ACTION_SEND ('Speak with Wispr')"]
    SH2["ACTION_SEND ('Add to Wispr queue')"]
  end

  subgraph TtsProc["Android :tts Process"]
    Act["SpeakActivity\n(translucent mini-player sheet)"]
    Svc["TtsPlaybackService\n(Foreground mediaPlayback + MediaSession)"]
    Ctrl["TtsController + TtsQueue\n(pure Kotlin state machine)"]
    Hold["TtsEngineHolder\n(worker thread, 10s idle unload)"]
    Track["AudioTrack (PCM_FLOAT / PCM_16BIT)"]
  end

  subgraph Core["Rust (wispr-core + wispr-android UniFFI)"]
    Clean["tts_text::prepare_for_speech()\nMD strip, code skip, numbers, sentences"]
    Synth["sherpa_tts::SherpaTts\n(OfflineTts Supertonic / Kokoro)"]
    Store["ModelStore\nactive-model.json (STT)\nactive-tts-model.json (TTS)"]
    Prefs["tts_prefs::TtsSettingsStore\nspeech/tts-settings.json"]
  end

  subgraph App["Tauri App (Models screen)"]
    UI["Models.tsx\nSTT | TTS switch + Add HF + Compare"]
    Cmp["CompareService (:compare)\nMSG_RUN_TTS + SharedMemory PCM"]
  end

  PT --> Act
  SH1 --> Act
  SH2 --> Svc
  Act <--> Svc
  Svc --> Ctrl
  Ctrl --> Clean
  Ctrl --> Hold
  Hold --> Synth
  Hold --> Track
  Store -.-> Synth
  Prefs -.-> Ctrl
  UI <--> Store
  UI <--> Cmp
  Cmp --> Synth
```

### Critical backwards-compatibility & safety invariants

1. **`models.json` stays 100% compatible with v0.1.0 online catalog refresh (`catalog.rs`):**
   - Do **not** add a new top-level JSON field (like `"kind"`) to `RawEntry` in `models.json`, because shipped v0.1.0 uses `#[serde(deny_unknown_fields)]` on `RawEntry`.
   - Derive `ModelKind` (`Stt` | `Tts`) purely from `Engine::kind(&self)`:
     - `NemoTransducer | MoonshineV2 | NemoCtc | OmnilingualCtc | Whisper => ModelKind::Stt`
     - `Supertonic | Kokoro => ModelKind::Tts`
   - When v0.1.0 phones fetch `models.json` from `main`, `parse_fetched` filters out `"type": "supertonic"` and `"type": "kokoro"` via `has_unknown_engine` and continues loading all STT entries cleanly.
2. **Recommendation thresholds scoped per `ModelKind`:**
   - Update `TryFrom<RawManifest>` in `crates/wispr-core/src/manifest.rs` so `recommend_min_ram_bytes` distinctness is checked per `(model.kind(), threshold)` and at least one stable STT model has a threshold (allowing both `moonshine-tiny-en-v2` and `supertonic-tts-int8` to have `recommend_min_ram_bytes: 0`).
   - Add `ModelManifest::recommend_for(kind, total_ram_bytes)` and `compare::recommend_for(kind, ...)` so TTS models never affect STT onboarding recommendations and vice versa.
3. **Separate active state, zero interference with STT dictation:**
   - `ModelStore`:
     - `active-model.json` remains STT-only (`active_for(catalog, ModelKind::Stt)`).
     - `active-tts-model.json` stores active TTS ID (`active_for(catalog, ModelKind::Tts)`).
     - `activate_for(catalog, kind, id)` rejects cross-kind activation (`CoreError::WrongModelKind` or `UnknownModel`).
     - `delete(catalog, id)` clears whichever active file references `id`.
   - `wispr-android::installed_models(root)` filters to `ModelKind::Stt` so TTS models never appear in the dictation bubble's hold menu.
4. **Zero new native/Gradle/Cargo dependencies:**
   - `check-apk.sh` continues verifying the exact same 5 `.so` files.
   - `TtsPlaybackService` uses platform `android.media.session.MediaSession`, `android.app.Notification.MediaStyle`, `android.media.AudioTrack`, and `android.media.AudioFocusRequest` (`minSdk = 33` already in `android/dictation/build.gradle.kts`).
5. **Process isolation (`:tts`):**
   - `TtsPlaybackService` and `SpeakActivity` run in `android:process=":tts"`, separate from `:dictation` (`DictationAccessibilityService`) and the main WebView process. A bad user-supplied ONNX TTS model can never kill the Accessibility service.

### Pinned curated TTS models (verified 2026-12-27 from Hugging Face)

All large files are LFS with verified SHA-256; small git blobs (`tts.json`, `tokens.txt`) were fetched and hashed locally.

1. **`supertonic-tts-int8`** (`name: "Supertonic"`, `tier: "standard"`, `status: "stable"`, `recommend_min_ram_bytes: 0`, `languages: ["en"]`, `license: "OpenRAIL-M"`):
   - Repo: `csukuangfj2/sherpa-onnx-supertonic-tts-int8-2026-03-06` @ `5dec5897b86e2b293790eedb5e1f561a3295651f` (96.4 MB total)
   - Attribution: `Supertonic TTS by Supertone Inc. (https://huggingface.co/Supertone/supertonic), model weights under OpenRAIL-M, sample code under MIT, int8 ONNX packaged by k2-fsa/sherpa-onnx.`
   - Engine: `{"type": "supertonic", "duration_predictor": "duration_predictor.int8.onnx", "text_encoder": "text_encoder.int8.onnx", "vector_estimator": "vector_estimator.int8.onnx", "vocoder": "vocoder.int8.onnx", "tts_json": "tts.json", "unicode_indexer": "unicode_indexer.bin", "voice_style": "voice.bin"}`
   - Files:
     - `duration_predictor.int8.onnx`: `1521526` B, sha256 `6d556b3691165c364be91dc0bd894656b5949f5acd2750d8ec2f954010845011`
     - `text_encoder.int8.onnx`: `27431318` B, sha256 `dd5f535ed629f7df86071043e15f541ce1b2ab7f1bdbce4c7892b307bca79fa3`
     - `vector_estimator.int8.onnx`: `40686657` B, sha256 `9cce89801068dc998719fbc91777f99f3f4d16ee36592281f8703f32e305daa2`
     - `vocoder.int8.onnx`: `25977132` B, sha256 `db99c36fb871fbfb128b903662995f2e22213e875f2434f319f8d10ee0f10e90`
     - `tts.json`: `8699` B, sha256 `ee531d9af9b80438a2ed703e22155ee6c83b12595ab22fd3bb6de94c7502fe96`
     - `unicode_indexer.bin`: `262144` B, sha256 `06557ec23778a2c67130a99e28f5f550b9598fc1f04049cbb35d864549913154`
     - `voice.bin`: `517168` B, sha256 `12e0919ffc641ff20858026a4c655fbd9e5c414800bb1b756c9d4011e2536325`
2. **`supertonic-3-tts-int8`** (`name: "Supertonic 3"`, `tier: "high"`, `status: "testing"`, `recommend_min_ram_bytes: null`, `languages: ["en"]`, `license: "OpenRAIL-M"`):
   - Repo: `csukuangfj2/sherpa-onnx-supertonic-3-tts-int8-2026-05-11` @ `cca5a0e6c96e1d2c720986bf7e75fcc81dee3ae4` (145.3 MB total)
   - Same 7-file `supertonic` engine schema:
     - `duration_predictor.int8.onnx`: `3700147` B, sha256 `c3eb91414d5ff8a7a239b7fe9e34e7e2bf8a8140d8375ffb14718b1c639325db`
     - `text_encoder.int8.onnx`: `36416150` B, sha256 `c7befd5ea8c3119769e8a6c1486c4edc6a3bc8365c67621c881bbb774b9902ff`
     - `vector_estimator.int8.onnx`: `78400833` B, sha256 `20cd86fa5c6effedfda0e7cffe5b0569ca401c440a0c3a1d72bf39286c0db3fd`
     - `vocoder.int8.onnx`: `25991073` B, sha256 `e923d60f53f95eb1ce235f1dc33ec56d9c057823c96fa6f8acf98f32b0da6152`
     - `tts.json`: `8253` B, sha256 `42078d3aef1cd43ab43021f3c54f47d2d75ceb4e75f627f118890128b06a0d09`
     - `unicode_indexer.bin`: `262144` B, sha256 `8402ca48e5189a8950138580b0fff64db6f072f24ac07cd54ba8b2fbb9883b30`
     - `voice.bin`: `517168` B, sha256 `67d5209b0ee8ce6c74105ffbe12fe6a7628aea3b4ba2fcb308a4a67938a93ce8`
3. **`kokoro-int8-en-v1-0`** (`name: "Kokoro"`, `tier: "high"`, `status: "testing"`, `recommend_min_ram_bytes: null`, `languages: ["en"]`, `license: "Apache-2.0"`):
   - Repo: `csukuangfj/kokoro-int8-multi-lang-v1_0` @ `d384ef19c482b7ada4a247f3441a652c9c3a7c87` (148.4 MB EN subset)
   - Attribution: `Kokoro-82M by hexgrad, Apache-2.0 (https://huggingface.co/hexgrad/Kokoro-82M), converted to int8 ONNX with US English lexicon by k2-fsa/sherpa-onnx.`
   - Engine: `{"type": "kokoro", "model": "model.int8.onnx", "voices": "voices.bin", "tokens": "tokens.txt", "lexicon": "lexicon-us-en.txt"}`
   - Files:
     - `model.int8.onnx`: `114260535` B, sha256 `6bd8278f9da7ef00b4efba1478b05a8d284187dc3de441685ffe23e96c13ec61`
     - `voices.bin`: `28200960` B, sha256 `1c5a5b983d3d50d8586d437a51f3faa2da7919ce76a013c081e65671a3447c29`
     - `tokens.txt`: `687` B, sha256 `6ebb6bb288f20f3ae8d004d3c2ca27697da27c037d75e81a60e2a6a663f95425`
     - `lexicon-us-en.txt`: `5956885` B, sha256 `7daaab53a181be9885b853a8582bf1838186317e5dadacbcef9c426d6fa0da14`

### Five incremental slices (one PR each to `develop`)

#### Slice 1 — Rust TTS core, agent-text cleaner, and Linux bench (`feature/tts-core`)
- **`crates/wispr-core/src/manifest.rs`:**
  - Add `ModelKind { Stt, Tts }` and `Engine::kind(&self) -> ModelKind`.
  - Add `Engine::Supertonic { duration_predictor, text_encoder, vector_estimator, vocoder, tts_json, unicode_indexer, voice_style }` and `Engine::Kokoro { model, voices, tokens, lexicon }`.
  - Scope recommendation threshold uniqueness & `recommend_for(kind, ram)` by `ModelKind`.
  - Update `store.rs`: `active_for(catalog, kind)`, `activate_for(catalog, kind, id)`, `installed_for(catalog, kind)`, `active-tts-model.json` alongside `active-model.json`, and `delete()` clearing the matching active file.
- **`crates/wispr-core/src/tts_text.rs`:**
  - `MAX_TTS_INPUT_CHARS = 50_000`; `DEFAULT_SENTENCE_MAX_CHARS = 240`.
  - `clean_for_speech(raw: &str, clean_markdown: bool) -> String`:
    - Fenced code blocks (` ```...``` `): replace multi-line blocks with `" Code block skipped. "`; unwrap single-line inline backticks.
    - Markdown syntax: strip headings (`#`), emphasis (`**`, `*`, `__`), blockquotes (`>`), list bullets (`- `, `* `, `• `), horizontal rules (`---`), markdown table separator rows; convert `[label](url)` → `label`.
    - URLs: `https?://...` → `"link to <host>"` (host stripped of `www.`).
    - Unix/Windows paths (≥2 slashes, e.g. `/home/vixyz/.../sherpa.rs` or `crates/wispr-core/src/manifest.rs`) → basename (`manifest.rs`, or `"manifest dot r s"`? Keep `"manifest.rs"` → `"manifest dot rs"` or `"manifest rs"` — test pronunciation on Supertonic + Kokoro; prefer basename without path noise).
    - Dev identifiers: split `camelCase` (`EngineHolder` → `Engine Holder`) and `snake_case` (`active_model` → `active model`).
    - Numbers → English words (critical for Kokoro): integers up to 999,999,999, version strings (`v0.1.0` → `"version zero point one point zero"`), decimals (`0.04` → `"zero point zero four"`), percentages (`85%` → `"eighty five percent"`), PR/issue numbers (`#131` → `"number one hundred thirty one"`).
    - Collapse whitespace; if input exceeded `MAX_TTS_INPUT_CHARS`, truncate at sentence boundary and append `"Text truncated."`.
  - `split_sentences(cleaned: &str, max_chars: usize) -> Vec<String>`: splits on `. ! ? \n`, merges tiny fragments, breaks overly long sentences at `, ; :` or whitespace.
  - Shared fixture file `crates/wispr-core/tests/fixtures/tts_text.json`.
- **`crates/wispr-core/src/tts_prefs.rs`:**
  - `TtsSettingsStore` (`<root>/tts-settings.json`, `version: 1`, atomic write, `MAX_PREFS_BYTES = 16 KiB`): `speed: f32` (clamped `0.5..=2.5`, default `1.0`), `clean_markdown: bool` (default `true`), `speakers: BTreeMap<String, i32>` (per-model `sid`, default `0`).
- **`crates/wispr-core/src/sherpa_tts.rs`** (behind existing `sherpa` feature):
  - `TtsSynthesizer` trait + `SherpaTts` wrapping `sherpa_onnx::OfflineTts`.
  - `SherpaTts::load(store, entry, threads)` validates `store.is_installed(entry)` and `entry.kind() == ModelKind::Tts` before calling `OfflineTts::create`.
  - For `Supertonic`: passes `GenerationConfig { speed, sid, num_steps: 5, extra: {"lang": "en"} }`.
  - For `Kokoro`: passes `GenerationConfig { speed, sid }`, leaves `lang` unset (avoids deprecated warning).
  - Exposes `sample_rate() -> u32`, `num_speakers() -> u32`, `synthesize_sentence(text, speed, sid) -> Result<Vec<f32>>` (returning PCM f32 samples for one sentence so callers stream sentence-by-sentence and can cancel between sentences immediately).
- **`crates/wispr-core/examples/wispr-tts-bench.rs`** (behind `bench` + `sherpa`): runs cached TTS models on Linux, reports load ms, TTFA, total synth ms, audio ms, RTF, `VmHWM`, and optionally writes a WAV.

#### Slice 2 — Catalog, Hugging Face TTS import, licenses, and Models UI (`feature/tts-models-ui`)
- **`crates/wispr-core/assets/models.json`**: bump `revision` to `3`, add `supertonic-tts-int8`, `supertonic-3-tts-int8`, and `kokoro-int8-en-v1-0` with the verified SHAs above.
- **`scripts/licenses/texts/supertonic-openrail-m.txt`, `supertonic.txt` + `scripts/licenses.mjs`**: add Supertone's OpenRAIL-M text (weights) and MIT text (sample code), map `supertonic-tts-int8` and `supertonic-3-tts-int8` to `["supertonic-openrail-m.txt", "supertonic.txt"]`, map `kokoro-int8-en-v1-0` to `["Apache-2.0.txt"]`, run `node scripts/licenses.mjs`, verify `node scripts/licenses.mjs --check`.
- **`crates/wispr-core/src/huggingface.rs`:**
  - Extend `detect()` to recognize TTS repos alongside STT (preferring `.int8.onnx`):
    - `supertonic`: `duration_predictor*.onnx` + `text_encoder*.onnx` + `vector_estimator*.onnx` + `vocoder*.onnx` + `tts.json` + `unicode_indexer.bin` + `voice*.bin`.
    - `kokoro`: `model*.onnx` + `voices.bin` + `tokens.txt` + `lexicon-us-en.txt` (or `lexicon-gb-en.txt`, preferring US EN when both exist).
  - Save real HF tree fixtures in `crates/wispr-core/tests/fixtures/hf/` for Supertonic and Kokoro.
  - Refuse Kitten repos without a lexicon with a clear `Problem::MissingLexicon` (or `NoEngine` with plain wording) until lexicon pairing is built.
- **`app/src-tauri/src/models.rs` + `app/src/api.ts` + `app/src/Models.tsx`:**
  - Add `kind: "stt" | "tts"` to `ModelView` and `HfPreview`.
  - Add `list_models` returning both kinds (or filtered) and `activate_model` routing by the model's `kind` (`store.activate_for(catalog, entry.kind(), id)`).
  - Add `tts_settings` / `save_tts_settings` Tauri commands (and `test_tts_sample` or keep sample playback in Compare).
  - In `Models.tsx`: add a clean 2-option segmented toggle at the top (`Speech to text` | `Text to speech`). Switching shows only that kind's `My models`, `Add a model` (Catalog + HF link), and `Compare` tabs, sharing the existing `ResourcePanel` and download slot.
  - In `Home.tsx`: show active TTS voice status card alongside dictation status, plus a quick "How to speak text" tip (Select text → Speak / Share).

#### Slice 3 — UniFFI TTS bridge, Android triggers, `:tts` foreground service, and mini-player (`feature/tts-android-player`)
- **`crates/wispr-android/src/lib.rs`:**
  - Export `prepare_tts_sentences(raw: String, clean_markdown: bool) -> Vec<String>`.
  - Export `active_tts_model(root: String) -> Option<String>`, `installed_tts_models(root: String) -> Vec<InstalledModel>`, `activate_tts_model(root: String, id: String)`.
  - Export `tts_settings(root: String) -> TtsSettings` and `save_tts_settings(root: String, settings: TtsSettings)`.
  - Export `#[derive(uniffi::Object)] pub struct TtsEngine`:
    - `TtsEngine::load(root: String)` / `TtsEngine::load_model(root: String, model_id: String)`
    - `model_id(&self) -> String`, `sample_rate(&self) -> u32`, `num_speakers(&self) -> u32`
    - `synthesize_sentence_pcm16(&self, text: String, speed: f32, sid: i32) -> Result<Vec<u8>, BindError>` (converts `f32` `[-1, 1]` to little-endian `PCM16` in Rust so Kotlin feeds `AudioTrack` directly without per-sample JNI array boxing).
- **`android/dictation/src/main/kotlin/online/forked/wisprfree/dictation/tts/`:**
  - `TtsEngineHolder.kt`: mirrors `EngineHolder.kt` — single worker thread (`wispr-tts-engine`), reloads on active model change, unloads 10 s after playback ends, `trimMemory()` frees immediately.
  - `TtsQueue.kt` & `TtsController.kt`: pure Kotlin state machine (`Idle`, `Loading`, `Speaking`, `Paused`, `Error`), queue of up to 20 items, replace-now vs enqueue-next, sentence index tracking, cancellation token checked before every sentence and during `AudioTrack.write` chunks, never logs spoken text.
  - `TtsAudioPlayer.kt`: wraps `AudioTrack` (`USAGE_MEDIA`, `CONTENT_TYPE_SPEECH`, `MODE_STREAM`) + `AudioManager.requestAudioFocus` (`AUDIOFOCUS_GAIN`, pauses on transient loss / phone call, ducks on nav prompts, resumes on regain).
  - `TtsPlaybackService.kt`: foreground `Service` (`android:process=":tts"`, `foregroundServiceType="mediaPlayback"`), owns `MediaSession` + `Notification.MediaStyle` (Play/Pause, Skip Next, Stop), handles `ACTION_SPEAK` (replace), `ACTION_ENQUEUE` (append), `ACTION_STOP`, binds to `SpeakActivity` for live progress updates, stops foreground and self-stops after 10 s idle.
  - `SpeakActivity.kt`: translucent native Kotlin Activity (`Theme.Translucent.NoTitleBar`, `android:process=":tts"`, `noHistory` / `excludeFromRecents`), handles:
    - `android.intent.action.PROCESS_TEXT` (`text/plain`, `android:label="Speak"`) — reads `EXTRA_PROCESS_TEXT`, starts `TtsPlaybackService` with `ACTION_SPEAK`, shows compact dismissible bottom-sheet mini-player.
    - `android.intent.action.SEND` (`text/plain`, `android:label="Speak with Wispr"`) — starts `ACTION_SPEAK`, shows mini-player.
    - Activity-alias `QueueActivity` (`ACTION_SEND`, `text/plain`, `android:label="Add to Wispr queue"`) — starts `ACTION_ENQUEUE`, shows a brief toast (`"Added to Wispr queue (N)"`) and finishes immediately without stealing screen focus!
  - Mini-player UI (native Android XML layout, zero WebView):
    - Current model name + sentence progress (`3 / 12`), queue badge if items queued.
    - Play/Pause, Skip next, Stop buttons.
    - Speed chip cycling `1.0x → 1.25x → 1.5x → 1.75x → 2.0x` (persisted via `save_tts_settings`).
    - Speaker chip (`Voice 1 / 10` or speaker selector dialog, persisted per model via `save_tts_settings`).
    - Markdown-clean toggle chip (`Clean` / `Raw`).
    - Tapping outside or swiping down dismisses the sheet while `TtsPlaybackService` keeps playing in the background notification.
    - If no TTS model is downloaded yet: shows a friendly 1-tap **"Download a voice in Wispr Free"** button opening `MainActivity` to the TTS Models tab.
- **`android/dictation/src/main/AndroidManifest.xml`:**
  - Add `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`, `POST_NOTIFICATIONS`.
  - Register `TtsPlaybackService`, `SpeakActivity`, and `QueueActivity` alias.

#### Slice 4 — Isolated on-device TTS Compare (`feature/tts-compare`)
- **`crates/wispr-core/src/tts_compare.rs`:**
  - Separate file `<root>/tts-compare-results.json` (`version: 1`, keeps `compare-results.json` unchanged): `{ id, load_ms, ttfa_ms, synth_ms, audio_ms, peak_bytes, date }`.
  - `recommend_tts(manifest, total_ram_bytes, measured)`: a measured stable TTS model with `synth_ms <= audio_ms` (`RTF <= 1.0`) beats the RAM rule; ties broken by tier (`High > Standard > Lite`).
- **`android/dictation/src/main/kotlin/online/forked/wisprfree/dictation/compare/CompareService.kt`:**
  - Add `MSG_RUN_TTS` alongside existing `MSG_RUN` (STT).
  - Loads one TTS model in `:compare`, runs the fixed cleaned agent snippet (~15 s) sentence-by-sentence, records `loadMs`, `ttfaMs`, `synthMs`, `audioMs`, `peakBytes` (`VmHWM`), `sampleRate`, writes PCM16 into a `SharedMemory` buffer sealed read-only (`PROT_READ`), replies to caller, and kills `:compare`.
- **`app/src-tauri/src/compare.rs` + `SystemPlugin.kt` + `app/src/Models.tsx`:**
  - Add `tts_compare_run`, `tts_compare_play(id)`, `tts_compare_stop`, `tts_compare_cancel`.
  - Samples stay in memory inside `SystemPlugin` (wiped and closed on `tts_compare_stop`, new run, or screen exit — never written to disk).
  - Compare tab in TTS mode shows per-model **RTF** (e.g. `0.12× — 8× faster than speech`), **TTFA**, **Peak RAM**, and a **Play / Stop** button.

#### Slice 5 — Speaker previews, names, reading settings, and the hold menu's Voice (`feature/tts-voice-studio`, #144)
- **Names:** `crates/wispr-core/src/tts_speakers.rs` reads a voice's speakers from its own files (Kokoro: `speaker_names` in the ONNX metadata, with a bounded reader and no new dependency; Supertonic: the count in `voice.bin`) and gives "Heart · US F", or "Voice N" when the files name nobody. Exposed as the Tauri command and the UniFFI function `tts_model_speakers`.
- **Preview:** `ttsPreviewPlay` in `api.ts` → `tts_preview_play` / `_wait` / `_stop` (`preview.rs`) → `SystemPlugin` → `TtsPreviewSlot` → `ServiceTtsPreviewLink` → `TtsPreview` in `:tts`.
  - The app only **binds** to `TtsPlaybackService` (`ACTION_PREVIEW`, a `Messenger`). It never starts it, so a preview has no notification and no foreground-service rule to break. The connection stays 10 s after the last preview, as long as the voice, and goes at once when the app is left.
  - It uses the same `TtsEngineHolder` as reading, so two voices are never in memory together. A text being read is paused and stays paused; reading that starts ends the preview.
  - Order: `nextSeq()` numbers each command when it is called; `TtsPreviewGate` (Rust) and `TtsPreviewSlot` (Kotlin) both refuse one that a later command overtook.
  - A voice that ends the `:tts` process shows as "That voice didn't play".
- **Models → Text to speech → My models** (`Voices.tsx`): Reading settings (speed, Clean / Raw) and, per voice, the default speaker and "Preview voices (54)" with English / All. "Set default" saves the speaker, then makes the voice the one in use. Home shows "Kokoro · Heart · 1.25×".
- **Hold menu:** `MenuChoice.Voice` when a voice is downloaded: at most four voices (always with the one in use), the speed, and "Preview voices…", which opens the app. It closes the menu and never starts the microphone.
- **Settings file:** three processes write `tts-settings.json`. Each sends only the setting it changes (`TtsSettingsPatch`, `update_tts_settings`); Rust reads, edits and replaces the file under a lock on `tts-settings.lock` (`File::lock`, which is `flock` on Android). `atomic_write` gives every writer its own temporary file and removes ones a killed process left more than an hour ago.
- **Limits:** a preview that fails, in Rust or on the way to Kotlin, ends the one before it (`attempt` in `preview.rs`); an imported voice lists at most 256 speakers; where the hold menu's usual arc would leave the screen, as in landscape, `fittingArc` finds one that fits.

### Alternatives considered and rejected

- **Android `TextToSpeechService` (OS system engine) in v1:** Rejected for v1 because other apps pass raw text with no control over markdown/code cleanup, queue, or speed UI. Easy to add later as a thin wrapper around `TtsEngineHolder`.
- **Accessibility screen-scraping ("Read screen") in v1:** Rejected for v1 because chat/terminal node trees vary wildly across apps and expanding Accessibility behavior increases Google Play policy risk (`PRODUCT.md`).
- **Launching Tauri WebView for playback:** Rejected because WebView cold boot takes 1–2 s and disrupts the user's agent app; native Kotlin `SpeakActivity` + `:tts` service starts in <100 ms.
- **Bundling Kitten Nano in v1:** Deferred after Linux spike showed missing lexicon in HF repo, `'ᵊ'` token mismatch with Kokoro's lexicon, and 383 MB peak RSS (higher than Supertonic's 265 MB).

## Scope and edge cases

### In scope
- Offline English TTS via `sherpa-onnx 2.0.4` (`Supertonic` and `Kokoro` engines).
- Shared Models screen (`STT | TTS`), curated catalog, Hugging Face import, isolated `:compare` benchmarking.
- `ACTION_PROCESS_TEXT` ("Speak") + `ACTION_SEND` ("Speak with Wispr" / "Add to Wispr queue").
- Offline agent-text cleaner + sentence streaming + foreground `MediaSession` service + compact native mini-player.
- Android (`arm64-v8a`, `minSdk = 33`) + Linux core/CLI verification.

### Deferred
- KittenTTS / VITS / Piper / Pocket TTS engines and Indian-language TTS models.
- Android System `TextToSpeechService` integration.
- Accessibility 1-tap "Read screen".
- Optional BYOK AI "20-second spoken TL;DR" before TTS (can plug cleanly ahead of `clean_for_speech` later using existing `AiRewriter`).
- Desktop playback UI.

### Edge cases

| Case | Behavior |
|---|---|
| No TTS model installed when user taps Speak / Share | Mini-player opens with message *"No voice downloaded yet"* and a button to open Wispr Free's TTS Models tab. No crash, no foreground service started. |
| Empty / whitespace-only / code-only selection | Code-only selection speaks *"Code block skipped."* (or user can toggle `Raw`); empty/whitespace shows a short toast *"Nothing to speak"* and exits. |
| Huge selection (>50,000 chars) | Bounds-checked before allocation/processing; truncated at sentence boundary with *"Text truncated."* appended. |
| Queue full (>20 items) | Refuses 21st item with toast *"Queue is full"*; existing playback unaffected. |
| `POST_NOTIFICATIONS` denied on Android 13+ | Service still plays audio in foreground and mini-player works; shows a non-blocking hint once that enabling notifications unlocks lock-screen controls. |
| Phone call / another media app starts | `AudioFocusRequest` pauses playback on transient loss, ducks on short nav cues, stops on permanent loss, resumes if paused by transient loss. |
| Earbuds disconnected (`ACTION_AUDIO_BECOMING_NOISY`) | Immediately pauses playback (standard Android audio UX — never blasts agent output out of phone speaker!). |
| User taps Stop or replaces while sentence N is synthesizing | Cancel flag stops after current sentence (or mid-`AudioTrack.write` chunk) and drops stale audio; new request starts from sentence 0 without overlap. |
| Active TTS model deleted while playing | `ModelStore::delete` clears `active-tts-model.json` first; next playback sees no active model and prompts cleanly; in-flight session finishes or stops gracefully on error. |
| User switches speed or voice mid-playback | Applies starting on the **next sentence** immediately and persists to `tts-settings.json`. |
| Bad / corrupted HF TTS model crashes native `sherpa-onnx` | Crash is isolated to `:tts` (or `:compare`); `:dictation` Accessibility service and main UI process survive untouched. |
| Shipped v0.1.0 refreshes updated `models.json` | Unknown engines (`supertonic`, `kokoro`) are stripped by v0.1.0's `parse_fetched` before `RawEntry` validation; zero breakage. |
| Privacy | Our code **never** logs spoken text or PCM audio, caches them on disk, or sends them over the network. `tts-compare-results.json` stores model IDs and measurements only. The native library is the official prebuilt `sherpa-onnx 2.0.4`, pinned by SHA-256 (`scripts/fetch-sherpa.sh`), not a C++ fork, so its own log messages are kept clean from Rust. **Kokoro** gets only phoneme codepoints computed in Rust, never the text. **Supertonic** needs text: it gets only characters in the voice's `unicode_indexer.bin`, and loading speaks "hi" first. One narrow case is left: a Supertonic model imported from Hugging Face, hostile or broken, that passes "hi" and fails on a later sentence could make `sherpa-onnx` log that sentence. It is tracked in [KNOWN-GAPS](../KNOWN-GAPS.md) for a fix upstream. |

## Acceptance and verification

### Red-first TDD checkpoints (per slice)

**Slice 1 (`feature/tts-core`):**
1. Red: `manifest.rs` test parsing `supertonic` + `kokoro` entries with `recommend_min_ram_bytes: 0` alongside `moonshine-tiny-en-v2` fails (variants unknown + duplicate threshold). Green: both parse, `recommend_for(Stt)` ignores TTS, `recommend_for(Tts)` picks Supertonic.
2. Red: `store.rs` test activating an STT model and a TTS model simultaneously fails (`active-model.json` overwrites). Green: independent active models, cross-kind activation rejected, delete clears only the matching active file.
3. Red: `tts_text.rs` golden fixture tests (fenced code blocks, markdown links, file paths, URLs, `camelCase`/`snake_case`, numbers `#131` / `v0.1.0` / `85%`, 60,000-char truncation, sentence splitting) fail (module absent). Green: all fixtures pass.
4. Red: `sherpa_tts.rs` test rejecting missing/truncated files and STT models passed to `SherpaTts::load` fails. Green: passes without touching native FFI; optional Linux `wispr-tts-bench` run verifies real Supertonic + Kokoro synthesis with zero `'131'` OOV warnings on Kokoro!

**Slice 2 (`feature/tts-models-ui`):**
1. Red: `huggingface.rs` tests against saved Supertonic and Kokoro HF tree fixtures fail (`Problem::NoEngine`). Green: detects both engines with int8 preference and valid `ModelEntry`; Kitten without lexicon rejected cleanly.
2. Red: `manifest.rs` backwards-compat test simulating v0.1.0 `parse_fetched` on new `models.json` (verifying no unknown top-level fields on `RawEntry`) fails if any new field leaks. Green: passes.
3. Red: `Models.test.tsx` tests for `Speech to text | Text to speech` switch, separate active badges, and TTS HF import preview fail. Green: full Vitest suite passes; `node scripts/licenses.mjs --check` passes.

**Slice 3 (`feature/tts-android-player`):**
1. Red: `wispr-android` Rust tests for `prepare_tts_sentences`, `active_tts_model`, `installed_tts_models` (and asserting `installed_models` excludes TTS!). Green: passes.
2. Red: Kotlin JVM unit tests (`TtsQueueTest`, `TtsControllerTest`, `TtsEngineHolderTest`) with fake `TtsEngine` covering: immediate replace, enqueue, queue cap 20, cancel mid-stream, audio becoming noisy pauses, 10 s idle unload, no-model state, never logging text. Green: `./gradlew :dictation:testDebugUnitTest` passes.
3. Full Android release APK build + `scripts/check-apk.sh` (verifies exact 5 `.so` libs + 16 KB alignment).

**Slice 4 (`feature/tts-compare`):**
1. Red: `tts_compare.rs` tests (numbers-only persistence, RTF `<= 1.0` recommendation rule, failed model clears old result) + Kotlin JVM `TtsCompareRunTest` (timeout, crash isolation, cancel, `SharedMemory` wipe). Green: all Rust, Vitest, and JVM tests pass.

**Slice 5 (`feature/tts-voice-studio`):**
1. Red: Rust tests for the speaker list, the gate and the value checks; JVM `TtsPreviewTest`, `TtsPreviewSlotTest`, `SpeakersTest`, plus new cases in `OverlayModelTest`, `DictationControllerTest`, `TtsControllerTest` and `TtsEngineHolderTest`; Vitest "Voice studio", the Home card and the preview calls in `api.test.ts`. Green: all suites.

### Verification commands (Linux CI + local)
- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo clippy --workspace --all-targets --features wispr-core/sherpa -- -D warnings`
- `cargo test --workspace`
- `cargo test --workspace --features wispr-core/sherpa`
- `pnpm --dir app exec tsc --noEmit && pnpm --dir app test`
- `cd android && ./gradlew :dictation:testDebugUnitTest`
- `node scripts/licenses.mjs --check`
- Release APK build + `scripts/check-apk.sh <apk>`

### On-device checks (maintainer, iQOO Neo 10, Snapdragon 8s Gen 4)
1. Install test APK; confirm existing STT dictation, hold menu, and active STT model are untouched.
2. Open **Models → Text to speech**, download **Supertonic** (and optionally **Kokoro** / **Supertonic 3** via Catalog or HF URL).
3. Open **Compare** (TTS), run benchmark, record Neo 10 load time, TTFA, RTF, and `VmHWM` for each model, and verify **Play sample** works and cleans up memory on exit.
4. In Orca / Telegram / Chrome: select a real multi-paragraph agent reply containing markdown + a code block + `#131` → tap **Speak**. Verify audio begins in <1 s, skips the code block, reads `131` cleanly, and keeps playing after dismissing the sheet and locking the screen.
5. Test **Add to Wispr queue** on two agent messages; test speed (`1.5x`), voice switch (`sid`), earbud disconnect pause (`ACTION_AUDIO_BECOMING_NOISY`), and incoming call focus pause.
6. Voice previews (#144): play several Kokoro speakers quickly, one while an agent reply is read, and leave the app during one. Hold the round button: the Voice option fits on the screen, changes voice and speed, "Preview voices…" opens the list, and the microphone stays off.
7. Confirm airplane mode playback works 100% offline and `:tts` RAM drops after 10 s idle.

## Risk and rollback

- **Risk — Kokoro RTF on phone:** On the laptop i5-1135G7, Kokoro int8 ran at `0.981` RTF (borderline real-time). On Snapdragon 8s Gen 4 it may be faster or slower; keeping Kokoro marked `status: "testing"` prevents auto-recommending it until Neo 10 `:compare` numbers confirm `RTF < 1.0`.
- **Risk — Android 14+/OriginOS foreground service / background limits:** Starting `TtsPlaybackService` from `SpeakActivity` (foreground user interaction) satisfies Android background-start rules, while `QueueActivity` also runs as a user-launched Activity. Still must be verified on OriginOS 6 (iQOO Neo 10).
- **Risk — `models.json` online refresh on v0.1.0:** Mitigated by keeping zero new top-level fields on `RawEntry`; verified by a dedicated Rust unit test.
- **Rollback:** Each slice lands as one squash commit on `develop`. Rolling back any slice (or the whole epic) is a clean revert; `active-tts-model.json`, `tts-settings.json`, and `tts-compare-results.json` are isolated files that older versions ignore.

## Decisions and handoff

### Recorded decisions (maintainer, 2026-12-27)
- Trigger UX: `ACTION_PROCESS_TEXT` ("Speak") + `ACTION_SEND` ("Speak with Wispr" / "Add to Wispr queue") + compact native mini-player (no Accessibility expansion).
- Background playback: foreground `mediaPlayback` `MediaSession` service (keeps playing with screen locked and earbud controls).
- Multi-message behavior: replace immediately by default, plus explicit "Add to Wispr queue".
- Agent text handling: offline deterministic cleaner (strip markdown, skip code blocks, shorten URLs/paths, split identifiers, expand numbers for lexicon models).
- Models for v1: **Supertonic** (default, OpenRAIL-M; the maintainer kept it on 2026-12-28 knowing this) and **Kokoro** (Apache-2.0, `testing`) — confirmed after listening to the Linux spike WAVs; Kitten deferred.

### Approval & handoff
- **Approved 2026-12-27 (maintainer):** confirmed **Supertonic** (v1 default + v3 `testing`) + **Kokoro int8** (`testing`), Epic `#134` + Slices `#135`–`#138` filed, Slice 1 (`feature/tts-core`) started.
