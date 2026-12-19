# Models batch: Hindi and Tamil (#51), online catalog (#94), compare (#93)

Status: decisions taken 2026-12-20 (below); not started. Ships in **one APK** with the hold-menu work (`plans/2026-12-20-hold-menu.md`), as the maintainer asked. Order: T1 → T2 → T3, one worker at a time (the machine is old).

## Decisions (maintainer, 2026-12-20; also on the issues)

| Topic | Decision |
|---|---|
| #93 where compare runs | Each model in its **own short-lived helper process**. A crash fails only that model; memory = that process's peak. |
| #94 signing | **Not signed** for now. HTTPS from this repo, every file pinned by SHA-256. Risk to KNOWN-GAPS. No new dependency. |
| #51 benchmark | Hindi/Tamil models ship marked **Testing**; the maintainer judges them on the phone with Compare. Formal clip benchmark + pass bar later, before the mark goes. |
| Batching | One APK with everything. |

## Facts checked 2026-12-20

sherpa-onnx 2.0.4 Rust crate (`~/.cargo/registry/src/*/sherpa-onnx-2.0.4/src/offline_asr.rs`) has `OfflineNemoEncDecCtcModelConfig { model }` and `OfflineOmnilingualAsrCtcModelConfig { model }`. Our manifest maps only `nemo-transducer` and `moonshine-v2` today. Sizes and SHA-256 below: LFS `oid` from the Hugging Face tree API at the pinned commit; `tokens.txt` hashed by us after download.

| Model | Repo @ commit | Files (bytes, sha256) | License | Notes |
|---|---|---|---|---|
| IndicConformer Hindi, NeMo CTC int8 | `daxpatel235/sherpa-onnx-indicconformer-hi-ctc-int8` @ `a8ffc1367991f55519533c4f83f5bc383a7a35a4` | `model.int8.onnx` 137507239 `00da0b531b40ca5e85047d228be4737d3d2b2a7c3b02cb47b43c74a512a7db3e`; `tokens.txt` 2700 `152e58dc9469feb8f74fb006245616ad7cd91b3f7a5ace72ec53f970db10c981` | MIT, "Copyright (c) AI4Bharat" | Third-party conversion. Devanagari output (card). No WER published. |
| IndicConformer Tamil, NeMo CTC int8 | `csndhanasekar/sherpa-onnx-indicconformer-ta-int8` @ `a41ba03ed8e489eda5e108cb49099b7c9cf83e8b` | `model.int8.onnx` 137563718 `dfedd42ca1a143fa0f08808b6b5d8f03d1a86e904d68375b335e39417128c0de`; `tokens.txt` 3299 `61c6ad5e1d4b28ebbd38853209cf169bdc4dcd62cc32d9ec5185f3530371636d` | LICENSE file is a note: "IndicConformer by AI4Bharat, MIT License", source `ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large` | Third-party conversion. Card: 33.5 % WER / 16.7 % CER on first 100 FLEURS ta_in sentences (converter's own numbers). |
| Omnilingual ASR CTC 300M int8 | `csukuangfj/sherpa-onnx-omnilingual-asr-1600-languages-300M-ctc-int8-2025-11-12` @ `6abf1ece20cd2308bdb7d13cd78ec1c44fa4c094` | `model.int8.onnx` 365352120 `e7c4e54ee4c4c47829cc6667d5d00ed8ea7bef1dcfeef0fce766f77752a2726c`; `tokens.txt` 86423 `a7a044c52cb29cbe8b0dc1953e92cefd4ca16b0ed968177b6beab21f9a7d0b31` | Apache-2.0, Meta | Official k2-fsa conversion. 1600+ languages incl. all 12 Indian ones in #51. Output script for hi/ta not verified. Tamil card above: 57.9 % WER / 17.8 % CER. |

Not chosen now: Whisper (large, language parameter needed, conversion license unchecked), Qwen3-ASR (Hindi only, ~880 MB, conversion license unclear).

## T1 — #51: two new engine types and three Testing models (Rust core)

- `manifest.rs`: `Engine::NemoCtc { model, tokens }` (`"nemo-ctc"`) and `Engine::OmnilingualCtc { model, tokens }` (`"omnilingual-ctc"`); file-name checks as for existing engines.
- `sherpa.rs`: map both (`model_config.nemo_ctc.model`, `model_config.omnilingual.model`, tokens, shared options). Config-mapping tests like the existing two.
- `ModelEntry.status`: optional `"testing"`; default stable. The app shows a "Testing" tag; `recommend()` never picks a Testing model.
- `assets/models.json`: the three models above, `languages` `["hi"]`, `["ta"]`, Omnilingual `["hi","ta","te","kn","ml","bn","mr","gu","pa","or","as","ur","en"]`(verify `en` is in its list before writing it), attribution naming the converter.
- `text.rs`: joining must not add a space before the danda `।`, and must not change case for scripts without capitals. Tests with Devanagari and Tamil strings.
- App Models screen: language filter chips, "Testing" tag.
- Unverified until the phone: that the third-party files load in 2.0.4, speed, accuracy.

## T2 — #94: online catalog

- The list in this repo (`crates/wispr-core/assets/models.json`) gains `"revision": <int>`. The app fetches `https://raw.githubusercontent.com/forked-online/wispr-free/main/crates/wispr-core/assets/models.json` **only** when the user opens the catalog or taps Refresh. Uses `ureq` (already a dependency): HTTPS only, no redirects to other hosts, 1 MiB body limit (`MAX_MANIFEST_BYTES`), 15 s timeout.
- Fetched list = untrusted: same parser and checks as the bundled list. Used only if `revision` > the best of (bundled, last good cached). Last good list cached in the app data dir; offline or any error → last good list, with a quiet "Couldn't refresh" note.
- Unknown engine type → that entry is hidden, not an error (needs a lenient pass in the parser for fetched lists only; the bundled list stays strict).
- A model removed from the list but downloaded stays in My models and keeps working (store reads its own metadata).
- Screens: My models / Catalog tabs, language filter.
- Privacy texts (README, `index.html`, app About): opening the catalog contacts GitHub.
- KNOWN-GAPS: unsigned list.
- Tests: broken, oversized, older revision, unknown engine, offline, removed model.

## T3 — #93: compare on the phone

- Record one sentence in the app (≤ 15 s, 16 kHz mono PCM16, in memory).
- Android: a `CompareService` in its own process (`android:process=":compare"`). The app sends the audio over a `Messenger` (PCM16 15 s ≈ 480 KB, under the Binder limit) plus the model id; the service loads the model, transcribes, reads `VmHWM` from `/proc/self/status`, replies text + load ms + transcribe ms + peak bytes, then ends its process (`stopSelf` + `Process.killProcess(myPid())`) so the next model gets a fresh one. A crash (binder death) = "This model failed" for that row.
- One model at a time, cancel between models; the audio array is zeroed after the last model.
- Results kept as numbers only (`compare-results.json`: model id, ms, peak bytes, date). Model list shows "0.9 s on your phone". `recommend()` prefers a measured result; the RAM rule only as a first guess.
- Tests: order, cancel, failing model, audio wiped (JVM + Rust where the logic lives).
- On the phone: times within ~20 % of the dictation service's own log.

## Open before T3 starts

- Where the compare recording UI lives (Models screen "Compare" tab, per `prototypes/model-catalog.html`).
