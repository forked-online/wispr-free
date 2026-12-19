# Wispr Free v0.1.0 release readiness

## Baseline

- On 2026-12-20, `origin/develop` was `d8a8ee1` with Rust, Web and Android CI green. Its debug-signed arm64 APK is `~/Downloads/wispr-free-test.apk`. SHA-256 `86668f8e5a702de5f804f39ed9cfa7a81f214b3e62802f5d8abc658152fdd302`.
- `Cargo.toml`, `app/package.json` and `app/src-tauri/tauri.conf.json` all specify `0.1.0`. Local release preflight stops because [tested-devices.txt](../../tested-devices.txt) has no device row for this version. GitHub shows no release, and the repository has no Actions signing secrets or certificate variable configured.
- The maintainer reported the previous APK was going well. The current model picker and formal release QA still need device evidence. No device was attached over ADB during this review.

## Proposed scope

Use the current feature set for the first GitHub release. Fix release-blocking regressions with a failing test first. Keep the existing Testing labels on Hindi, Tamil and Omnilingual unless their device evidence supports a change. F-Droid and AI chip support stay on the existing post-release track.

## Gate 1. Device smoke test and soak

1. On the unlocked iQOO Neo 10R, start with the current debug-signed APK and the [device checklist](../device-test.md). Record the APK commit, device and OS, and each pass or fail. Use test text in Notes, WhatsApp, Telegram, Gmail and Chrome.
2. Verify onboarding, return from Settings, microphone permission, model download and failure recovery, offline dictation, cancel, focus changes, edited drafts, and password and sensitive fields. Check that the mic indicator goes away. Run the instrumented insertion suite over USB with the maintainer.
3. Check the recent features explicitly. Switch a downloaded model by tap and by slide, with AI writing both on and off, then dictate. Compare at least two installed models and try cancel. Refresh Catalog online and offline. Exercise Generate and Polish with a configured provider and with the network off.
4. Run the iQOO idle and reboot soak in [#11](https://github.com/forked-online/wispr-free/issues/11). Record any crash or loss of dictation, and collect the device facts in [#1](https://github.com/forked-online/wispr-free/issues/1).

## Gate 2. Model performance

Run [#27](https://github.com/forked-online/wispr-free/issues/27) on the iQOO against the existing targets for 30 seconds of audio. Record time to text, peak RSS and word error rate by tier. Use the results to validate the default model and thresholds. The in-app Compare screen is a smoke test and omits the reference accuracy measurements in #27.

## Gate 3. First signed release

1. The maintainer sets up [release signing](../../release.md) under [#46](https://github.com/forked-online/wispr-free/issues/46). Signing preparation can run alongside device QA. Only the public certificate fingerprint belongs in this repository.
2. After release-blocking fixes land on `develop`, record the exact release-signed candidate and run the browser-install checklist in [#47](https://github.com/forked-online/wispr-free/issues/47). Coordinate removal of the debug build with the maintainer because uninstalling clears its local data. Verify installation over a build signed with the release key as well. Record the QA results in `research/qa-v0.1-iqoo.md` and add the tested-device row after testing.
3. With critical device checks passing and the maintainer's explicit approval, merge `develop` into `main` with a merge commit. Run CI on `main`, then follow [release.md](../../release.md) for the tag and draft. Validate the APK and checksum downloaded from the draft before the maintainer publishes. Update the install guide and landing page in [#49](https://github.com/forked-online/wispr-free/issues/49).

The license inventory and all 10 license-generator tests passed locally. A local release rehearsal used an isolated test-device fixture and the debug certificate to exercise version checks, signing, checksum and note generation. It supplies no handset or production-signing evidence.

Resume with the iQOO pass on the current APK and maintainer setup of the release identity. No release code changed during this readiness review.
