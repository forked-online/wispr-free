# Run Whisper models

Issue: [#128](https://github.com/forked-online/wispr-free/issues/128), step 3 of epic [#124](https://github.com/forked-online/wispr-free/issues/124). Owner: maintainer. Drafted 2026-12-23. Approval: **approved by the maintainer 2026-12-23**. The maintainer said "implement the entire feature and then release" and earlier chose "one engine per PR". Choices made by the coordinator are marked *(default)*.

## WHAT

After #127 a user can add Hugging Face models, but only the 4 engines the app runs. Whisper repos are recognised but refused ("coming in the next update"). With this change, sherpa-onnx Whisper repos can be added, used for dictation and compared. Examples:

| Repo | Files (int8) |
|---|---|
| `csukuangfj/sherpa-onnx-whisper-tiny.en` | `tiny.en-encoder.int8.onnx` 12 MB, `tiny.en-decoder.int8.onnx` 89 MB, `tiny.en-tokens.txt` |
| `csukuangfj/sherpa-onnx-whisper-base` | encoder 29 MB, decoder 130 MB |
| `csukuangfj/sherpa-onnx-whisper-small.en` | encoder 112 MB, decoder 262 MB |

All observed through the Hugging Face tree API on 2026-12-23.

The curated list does not change. Whisper is only reachable through "Add from Hugging Face" *(default)*: a curated entry needs the maintainer's judgement on a phone first.

## WHY

Whisper is the most widely published open speech model family, and it is what the maintainer named. The bundled sherpa-onnx 2.0.4 already supports it (`OfflineWhisperModelConfig` in `sherpa-onnx-2.0.4/src/offline_asr.rs`), so no new library is needed.

## HOW

Current flow:
- `manifest.rs` `Engine` has 4 variants, each with typed `SafeFileName` fields, validated on parse.
- `sherpa.rs::build_config` maps each variant onto `OfflineModelConfig`. It has a unit test per engine (`nemo_config_maps_all_files_and_shared_options`, …).
- `transcribe.rs` already splits audio into pieces of at most 20 s (`split_at_pauses`). That is under Whisper's 30 s window, so dictations up to the 120 s recording cap are fine.

Changes:

1. **`manifest.rs`**
   - Add `Engine::Whisper { encoder, decoder, tokens }`, serde type `whisper`.
   - Its validation matches the others: every named file exists in `files`.
   - Round-trip tests, like the existing engines.
2. **`sherpa.rs`**
   - Map to `OfflineWhisperModelConfig { encoder, decoder, language, task: "transcribe", tail_paddings }` plus `tokens` on the shared config.
   - **`language`:** if the entry's `languages` is exactly one tag, and its primary subtag is a 2-letter code, pass that code. Otherwise pass `""` (auto-detect) *(default)*. English-only `.en` models carry `en` on their card, or get `und` → `""`, which those models accept.
   - **`tail_paddings`:** read the sherpa-onnx source and docs for the recommended value; don't guess. Record the source in a comment.
   - Test the mapping like the other engines.
3. **`huggingface.rs`** (#127)
   - The Whisper pattern moves from "recognised, unsupported" to detected: `<prefix>-encoder[.int8].onnx` + `<prefix>-decoder[.int8].onnx` + `<prefix>-tokens.txt`, all with the same `<prefix>`. Prefer int8.
   - Update that test.
4. **UI**
   - `copy.ts`: an engine label "Whisper".
   - Remove the "coming in the next update" text.
5. **Model-run test** (feature `model-tests`, if the repo has a pattern for it: see `crates/wispr-core/tests/`)
   - Transcribe the bundled test WAV with `whisper-tiny.en`, fetched by the same pinned-download helper that tests already use.
   - Expect non-empty English text.
   - If the existing model tests run only on demand, follow that, and say so in the PR.

## Scope and edge cases

- **In scope:** the Whisper engine and its detection.
- **Deferred:** other engines (SenseVoice, Paraformer, Canary, FireRed, Dolphin), one per later PR if wanted; and curated Whisper entries.
- **Silence:** Whisper may invent text on silence or noise. The existing "nothing said" handling applies unchanged. Mention it in KNOWN-GAPS if it is seen in the model-run test.
- **Large Whisper models** (medium, large, turbo): allowed when each file is ≤ 2 GiB. Loading time on a phone may be long; Compare shows it.
- **Multilingual models** with `und` use auto-detect.
- **Old saved entries:** curated models with other engines are unaffected. An entry written by a newer app with `whisper` and read by an older app is refused by the older parser (`deny_unknown_fields`, unknown tag). That is acceptable because downgrades aren't supported. Record it in the PR.

## Acceptance and verification

Red first, for every item.

- Manifest round-trip for a Whisper entry.
- `build_config` mapping test, including both `language` rules.
- Detection test using the real tree listings above.
- The model-run test, if it applies.
- Full checks on agent-hub, the same set as #125.
- **Maintainer, on the iQOO:**
  - Add `csukuangfj/sherpa-onnx-whisper-base` (or `small.en`) and download it.
  - Compare it against Parakeet with the same sentence, including filler words.
  - Make it active and dictate a sentence of 30 s or more, to check the 20 s pieces join cleanly.

## Risk and rollback

- Only Whisper is new: a new engine path, reachable only through user-added models.
- Failure impact: a Whisper model fails to load or transcribe. Compare marks that model failed, and dictation shows the existing error. Other engines are untouched.
- Rollback: revert the PR. Installed Whisper models then fail to parse and drop out of My models; their files stay until the model folder is deleted. Note this in the PR.

## Decisions and handoff

- 2026-12-23, maintainer: Whisper first, one engine per PR.
- Coordinator *(default)* choices are marked above.
- Next: after #127 merges, an Orca worker on agent-hub implements it on `feature/whisper-engine`. The laptop session reviews, checks and merges. Then a test build for the maintainer.
