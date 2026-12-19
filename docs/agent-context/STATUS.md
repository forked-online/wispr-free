# STATUS — Wispr Free

## Current state
- Every MVP feature is built. The user tried the test APK on a phone (2026-12-18) and reported that it was good; no measurements or step-by-step results yet. GitHub issues track per-ticket progress; those still open need the phone or the user.
- Branches (user, 2026-12-18): `develop` is the development branch, `main` the stable upstream. Rules in [`/AGENTS.md`](../../AGENTS.md).
- **Linux first (user, 2026-12-16):** no more emulator runs. Everything is implemented and verified on Linux (cargo, Vitest, JVM unit tests, Gradle compile). On-device tests wait for the iQOO Neo 10R; until then Gate 1 and Gate 2 are provisional and their issues stay open.

## Working agreement (user, 2026-12-16)
- Orchestrator + reviewer: Claude. Workers, in this order (user, 2026-12-16): 1. a Claude Opus 5.5 subagent on low effort; 2. Codex `gpt-6-luna`, medium effort; 3. OMP with deepseek-v4.1-flash, high effort. Codex and OMP run through **Orca** (`orca orchestration worker-start --worktree current …`), never headless `codex exec`.
- One ticket at a time; never run a worker's tests and the emulator in parallel (old machine).
- Workers edit only. The orchestrator re-runs the checks, reviews, commits and merges into `develop`.
- Learning tickets are implemented by the worker, with a short Rust explanation in the PR.
- Dependency list in #4 approved. Anything beyond it still needs the user.
- Only the user can: test on the iQOO, create the release key, approve a merge to `main`, publish a release.

## Next step
1. **When the user says "go": start with #88**, following [`plans/2026-12-18-after-first-phone-test.md`](plans/2026-12-18-after-first-phone-test.md). It has the order, commands, traps and notes per issue. No app code is written yet.
2. With the phone on USB: `device-test.md` (core path, measurements, `scripts/device-tests.sh`), then fix what comes up and close the phone issues.
3. Final model thresholds (#27, KNOWN-GAPS), then the signing key (#46) and the first release (`docs/release.md`); both are the user's.
4. After the release: F-Droid (#50), AI chip support (#95).

## Ledger
- 2026-11-23 — User decisions: first test device **iQOO Neo 10R**; MVP language **English only**, Indian languages as the **final ticket**; license **GPL-3.0**; name **"Wispr Free" kept** (user accepts the trademark risk of being close to "Wispr Flow"). Proposed stack (pending verification): native Kotlin, sherpa-onnx, push-to-talk non-streaming ASR, ACTION_SET_TEXT splice insertion, Copy fallback, pinned-checksum model downloads, arm64 only.
- 2026-11-23 — New requirement: multi-device. Android first; Windows/macOS/Linux later. Stack impact under discussion (see chat recommendation: keep Android native Kotlin; share engine (sherpa-onnx), model manifest schema and golden test fixtures as platform-neutral contracts; defer a shared code core until desktop starts). Research agents were stopped before running.
- 2026-11-23 — Stack decided: Tauri v2 + React + Rust core → `decisions/0001-tauri-v2-react-rust-core.md`. Research launched: android-platform, speech-stack, tauri-architecture, distribution-device (files in `research/`).
- 2026-11-23 — Research complete (4 files in `research/`). Main session re-verified at source: crates.io `sherpa-onnx` 2.0.3 (2026-11-22, Apache-2.0, k2-fsa repo); tauri issue #15671 open; IzzyOnDroid policy text ("Vibe-coded apps will be rejected", code "should be free of" LLM text); AOSP `android.accessibilityservice.InputMethod` (top-level class, not nested) with `getCurrentInputConnection()` + `commitText`, and `AccessibilityServiceInfo.FLAG_INPUT_METHOD_EDITOR`. Correction: the Android 17 accessibility revocation applies only under opt-in Advanced Protection (low risk). Pending user sign-off: benchmark pass bar, default model size, distribution order.
- 2026-11-23 — User decisions: model tier **recommended at onboarding by device RAM** (user can override); BENCH pass bar **30 s clip ≤ 3 s, ≤ 1.2 GB peak, ≤ 8% WER**; distribution **GitHub → F-Droid → Play**, IzzyOnDroid skipped. Wrote decisions 0002–0005, `MVP-PLAN.md`, `KNOWN-GAPS.md`, agent-context README(.html).
- 2026-11-23 — Broke the MVP into 51 tickets (`tickets/T00`–`T80`, index + dependency graph + Rust learning order in `tickets/README.md`). Ticket headers validated by script: every dependency id exists.
- 2026-11-23 — Tickets migrated to GitHub issues #1–#51 (milestones per phase, 94 `blocked by` links, labels) under pinned epic #52 (https://github.com/forked-online/wispr-free/issues/52); `tickets/` removed from the repo. Issues are now the source of truth for ticket scope/progress.
- 2026-11-24 — T01 (#2) done on `chore/t01-license`, PR #53 (open): GPL-3.0 `LICENSE` downloaded verbatim from gnu.org (35149 bytes, sha256 `3972dc9744f6499f0f9b2dbf76696f2ae7ad8af9b23dde66d6af86c9dfb36986`, matches a second fresh GNU mirror fetch), `NOTICE.md` stub (three sections; filled later by T65/#45 and T22/#15), README License section.
- 2026-12-16 — User decision: on failed insertion the transcript is copied to the clipboard **automatically** (previously only on an explicit Copy tap). Updated `PRODUCT.md`, `MVP-PLAN.md` invariant 3, decision 0004. Trade-off accepted: it replaces the current clipboard content and keyboards may keep it in history.
- 2026-12-16 — T03 (#4): dependency licenses checked at crates.io / Maven Central / npm. `uniffi` 0.33.0 is MPL-2.0; `jna` 5.19.1 is LGPL-2.1-or-later **or** Apache-2.0 (we take Apache-2.0); `typescript` 7.0.2 is Apache-2.0, not MIT as listed. All GPL-3.0-compatible.
- 2026-12-16 — T00 (#1) laptop half done: NDK r28c, SDK 35/36, `aarch64-linux-android` target. Phone half waits for the device.
- 2026-12-16 — T02 (#3): Cargo workspace, pinned toolchain 1.100.1, `wispr-core` with `join` stub + `VERSION`. 1 test green.
- 2026-12-16 — T04 (#5): Tauri v2 + React scaffold in `app/`, identifier `online.forked.wisprfree`. Desktop window verified on Xvfb showing the core version. Open point for T41: `run()` returns `Result`, so check that startup errors surface on Android.
- 2026-12-16 — T05 (#6): GitHub Actions CI (fmt, clippy, cargo test, tsc, vitest). PRs into `develop` now merge only on green.
- 2026-12-16 — T10–T13 (#7–#10): spike app built and run on an API 35 emulator. Mic works without a foreground service; `commitText` works mid-draft and over a selection. Results and design findings in `research/emulator-api35-spikes.md`. The user then stopped emulator work: Linux first, phone later. Issues stay open for the iQOO run.
- 2026-12-16 — T20 (#13): `CoreError` + `Result`; clippy denies unwrap/expect/panic outside tests.
- 2026-12-16 — T21 (#14): validated `ModelManifest` (pinned Hugging Face URLs only, safe file names, size caps). Adds an `engine` field mapping files to recognizer roles.
- 2026-12-16 — T22 (#15): `assets/models.json` with pinned, locally hashed files for all three tiers. Model files cached in `~/.cache/wispr-free/models` for later tests.
- 2026-12-16 — T23 (#16): `install_file` streams, hashes, size-caps and atomically publishes a model file.
- 2026-12-16 — T24 (#17): `download_model` with stall timeout, cancel, progress and directory-level atomic publish. Real Moonshine download verified.
- 2026-12-16 — T25 (#18): `ModelStore` (installed/active/activate/delete/bytes_used) with atomic state file and validated `ModelId`.
- 2026-12-16 — T26 (#19): `AudioBuffer` with 2-minute cap, level meter and silence detection (-55 dBFS, unverified on a phone mic).
- 2026-12-16 — T27 (#20): `join_parts` decides spacing, first-letter case and duplicate full stops around a transcript; 43 shared fixtures. Proper nouns at the start are lower-cased mid-sentence (KNOWN-GAPS).
- 2026-12-16 — T28 (#21): `decide` picks commitText, SET_TEXT or clipboard fallback from two field snapshots; `verify` checks that the text landed; 15 shared fixtures plus an every-offset test.
- 2026-12-16 — T29 (#22): `Transcriber` trait and reusable `Session`; silence never reaches the engine and punctuation-only output means no speech.
- 2026-12-16 — T30 (#23): `SherpaTranscriber` runs all three English models on Linux (one LibriSpeech clip, exact text). Native libraries come only from `scripts/fetch-sherpa.sh`, checked by SHA-256; the engine is behind the `sherpa` feature.
- 2026-12-16 — T35 (#25): 20 licensed benchmark clips (LibriSpeech dev-clean-2) and a word-error scorer behind the `bench` feature. Own-voice clips are still wanted (KNOWN-GAPS).
- 2026-12-16 — T36 (#26): `wispr-bench` plus laptop baselines (`research/bench-laptop-i5-1135g7.md`). One-pass decoding of long clips uses up to 4 GB and makes Moonshine loop, so long recordings will be split (new ticket T32, #72).
- 2026-12-16 — T32 (#72): recordings over 20 s are split at quiet moments. Peak memory on a 2 min clip drops to 1497/504/249 MB (0.6B/110M/Moonshine) and Moonshine stops repeating itself. On the laptop 110M and Moonshine meet the pass bar; 0.6B does not.
- 2026-12-16 — T40 (#28): `wispr-android` exposes decide, verify, active_model and Engine to Kotlin through UniFFI; the `android/dictation` library packs three 16 KB-aligned arm64 libraries. Tested on the desktop JVM; not yet on a phone.
- 2026-12-16 — T41+T42 (#29, #30): Tauri Android project committed; one command builds an unsigned 43 MB arm64 APK with the service library inside, checked by `scripts/check-apk.sh` and built in CI. Both issues stay open for the install test on the iQOO.
- 2026-12-16 — T50-T52 (#31-#33): the accessibility service tracks focus in `:dictation`; field eligibility and the session state machine are pure Kotlin with a 10,000-event random test. Nothing visible yet. T50 stays open for the enable test on the iQOO.
- 2026-12-16 — T54+T58 (#35, #39): `Recording` (in-memory, 120 s cap, mic released on every exit) and `EngineHolder` (one worker thread, reloads when the active model changes). 22 JVM tests with fakes. Not wired into the service yet; both stay open for the iQOO checks.
- 2026-12-16 — T55+T56 (#36, #37): `Inserter` applies Rust's decision, never writes twice, and checks the field up to 600 ms later; failures give a plain reason and a sensitive clipboard copy. 16 JVM tests against the real Rust code. Card and wiring follow with T53 (#34).
- 2026-12-16 — T53 (#34), with the card of T56 and the wiring of T58: bubble, recording bar, busy state and fallback card; `DictationController` runs the whole flow. 18 JVM tests run complete dictations with the real recorder, engine holder, inserter and Rust code. Look, touch, real mic and real apps are unverified until the iQOO session.
- 2026-12-16 — T31+T60 (#24, #40): `recommend` by device memory with provisional laptop thresholds (KNOWN-GAPS), and typed Tauri commands for listing, downloading (one at a time, cancellable), activating and deleting models. Rust and TypeScript share JSON contract fixtures.
- 2026-12-16 — T61 (#41): `SystemPlugin` (Kotlin) behind typed Rust commands: accessibility, microphone, battery, vendor and free space, the microphone dialog, settings pages, keep-screen-on. Built by the first Opus 5.5 low-effort subagent. Not yet run on a phone.
- 2026-12-16 — T62-T64 (#42-#44): onboarding from real phone state, home with one-tap fixes, model library with download/cancel/delete. 54 UI tests; looks checked in Chromium and the real desktop app. First installable test APK built (debug-signed); steps in `device-test.md`.
- 2026-12-16 — T65 (#45): `scripts/licenses.mjs` generates `NOTICE.md` and the in-app licenses screen from cargo, pnpm and Gradle, and CI fails when they are incomplete. Rerun it after every dependency change.
- 2026-12-16 — T72+T73 prepared (#48, #49): tag → check → build → sign → draft release (`release.yml`, `scripts/release.sh`, `docs/release.md`), install guide, README and landing page match the real app. `release.yml` has not run on GitHub yet. Open until the signing key, phone test and merge to `main`.
- 2026-12-17 — T57 (#38) prepared: 15 device tests with a debug-only fake engine (`scripts/device-tests.sh`); they compile but have never run. Fixed on the way: the service now rechecks focus every 0.5 s, because Android 14+ sends no event for sensitive fields.
- 2026-12-18 — The user tried the test APK on a phone, called it good and has one major and a few minor changes. `main` waits until those are done. New `AGENTS.md` with the branch rules.
- 2026-12-18 — The user's changes after the first phone test are planned and filed: #88-#95, and #51 widened to 12 Indian languages. Decisions: own colour wave logo, splash in three languages (full only on the first open), model freed after 10 s, a checked online catalog, NPU later. `main` waits until these are done.
- 2026-12-19 — #88 code: Telegram-style empty boxes (hint as text, no cursor) are checked via getSurroundingText and get the insert; copied text no longer sensitive. 89 JVM tests. Stays open for the phone.
- 2026-12-19 — #91 code: colour wave logo (all icons) and three-language splash (full only on first open, reduced motion skips it). Built by an Orca Antigravity worker. Seen in Chromium; Hindi/Tamil spellings still unconfirmed by the user, kept in SPLASH_WORDMARK.
- 2026-12-19 — New feature planned and approved: Generate & Polish with your own key (#101). Prototype prototypes/ai-rewrite.html, plan plans/2026-12-19-ai-rewrite.md. OpenRouter and OpenCode Go chat endpoints verified; OpenCode Go needs an x-opencode-session header.
- 2026-12-19 — #89 code: the model is freed 10 s after the last transcription (or a cancelled recording); a new tap cancels the release. Built by an Orca Codex gpt-6-luna worker. 86 JVM tests, twice. Stays open for the phone.
- 2026-12-19 — #90 code: floating icon in the logo colours, drags on both axes, slides to the nearer side on release; side and height saved. Built by an Orca Codex gpt-6-luna worker. 91 JVM tests. Look and feel unverified until the phone.
