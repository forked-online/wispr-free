# KNOWN GAPS

Live list. Remove an entry once it is verified or fixed.

| Gap | Why it matters | Resolves via | Evidence |
|---|---|---|---|
| Background mic from the a11y service works on stock Android 15 (emulator) but is untested on OriginOS | Core UX | AP-S1 on the iQOO | `research/emulator-api35-spikes.md` |
| Insertion checked only in a native EditText through `commitText`; Compose, WebView, `SET_TEXT` and real apps untested | Core UX | AP-S5/AP-S6 on the iQOO | `research/emulator-api35-spikes.md` |
| vivo/OriginOS may disable the a11y service (one vendor reports ≤5 h) | Bubble disappears | SOAK + onboarding whitelist | `research/distribution-device.md` |
| Device facts (Android 16/OriginOS 6, SM8635, 16 KB pages) come from spec sites only | Build targets | `adb getprop` at P1 start | `research/distribution-device.md` |
| No published peak-RAM figure for Parakeet 0.6B int8 | Tier thresholds | BENCH | `research/speech-stack.md` |
| Parakeet release tarballs were re-uploaded under the same names (2026-11-07) | Pinned hashes break | Pin HF commit URLs (0003) | 0.6B pinned at `84b478d541cdbf0c296a7ab5f1e20a6f8f998114`; 110M pinned at `c15c8bf5d4d9b189fb45b423b285a2dffae39064`; `crates/wispr-core/assets/models.json` |
| Play review of a non-`isAccessibilityTool` dictation service | Play launch | Deferred; F-Droid/GitHub first | `decisions/0005` |
| Trademark status of "Wispr"/"Wispr Flow" seen only via aggregators | Name risk (accepted by user) | None planned | `research/distribution-device.md` |
| Landing page model sizes/params predate research (0.6B / 39M Whisper / 61M Moonshine shown) | Page should match 0003 tiers | Update `index.html` model rows | `index.html`, `decisions/0003` |
| The 110M int8 model downloads from a third-party Hugging Face mirror (`akm9191`); the maintainer's own int8 repo is empty | If the mirror is deleted, the Standard tier can't be downloaded. Tampering is already caught by the SHA-256 pin | Host our own mirror (user's HF account) before v0.1 | Files are byte-identical to the k2-fsa release tarball `f628312e…`, checked 2026-12-16 |
| Text join lowercases an initial proper noun mid-sentence (for example, `Maya said…` → `maya said…`) | Transcript capitalization can be wrong when dictating after existing text | Improve capitalization using language-aware context | `crates/wispr-core/tests/fixtures/join.json` (`known_limitation` fixture) |
| Benchmark clip representativeness | LibriSpeech is read American-accented, studio-like speech with synthetic noise, so WER does not show Indian English or real street noise. References spell numbers and titles out while models may output digits or abbreviations; normalization expands only `mr`, `mrs`, and `dr` to `mister`, `missus`, and `doctor`, and does not convert digits | Supplement with the user's own recordings and decide whether broader number/title normalization is justified | `bench/clips/README.md`, `crates/wispr-core/src/bench/wer.rs` |
| A sentence that ends where a long recording is split can lose its full stop | Cosmetic; only recordings over 20 s | Check on real dictation first; overlap or a punctuation rule if it bothers the user | `research/bench-laptop-i5-1135g7.md` |
| Model recommendation thresholds come from laptop results | Phone RAM use and performance may differ | T37 phone benchmark | `decisions/0003-speech-engine-and-models.md`, `research/bench-laptop-i5-1135g7.md` |
| The APK contains the UniFFI/JNA and sherpa libraries, but runtime loading, transcription, and RSS in `:dictation` have not been checked on the iQOO | T41 device acceptance | Load the binding from the service process, transcribe the fixture with the Lite model, and record `dumpsys meminfo` | `android/README.md`, `decisions/0002-android-dictation-architecture.md` |
| `system_status` can say the microphone is "denied" after the user backs out of the first dialog, although Android may ask again. `shouldShowRequestPermissionRationale` is false in both cases | The UI would send the user to settings too early | `request_microphone` still tries the dialog, so the UI should offer it next to the settings link; check on the iQOO | `SystemPlugin.kt` `microphone()`, Tauri's `PluginHandle.validatePermissions` |
| `SystemPlugin` has JVM tests for its parsing and JSON only; its dialog, settings screens and keep-screen-on flag have never run on a phone | Onboarding depends on them | Device test on the iQOO, including which settings screens OriginOS has | `app/src-tauri/gen/android/app/src/main/java/online/forked/wisprfree/SystemPlugin.kt` |
