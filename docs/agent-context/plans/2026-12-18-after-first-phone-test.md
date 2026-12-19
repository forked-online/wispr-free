# Plan: changes after the first phone test (2026-12-18)

Resumable from this file alone. The issues hold each change's scope and acceptance; this file holds the order, how to work, and what the issues don't say.

**State:** planned and approved, no app code written. Start when the user says **"go"**, with #88.

## Order
| Step | Issue | What | Size |
|---|---|---|---|
| 1 | #88 | Insert into empty WhatsApp and Telegram boxes; stop marking copied text as sensitive | S |
| 2 | #89 | Free the speech model 10 s after use | S |
| 3 | #92 | Delete any model, also the one in use | S |
| 4 | #91 | New logo, splash with three languages and zoom | M |
| 5 | #90 | Floating icon: logo colours, drag anywhere, slides to the nearest side | M |
| 6 | | **Test APK** for the user, then wait for their result | |
| 7 | #93 | Compare models on the phone | L |
| 8 | #94 | Online catalog of checked models (option A) | L |
| 9 | #51 | Indian languages, Hindi and Tamil first | L |
| 10 | | **Test APK**, then `develop` → `main` with the user's OK | |
| later | #95 | NPU, TPU or GPU | L |

#93, #94 and #51 have "decide first" points. Give the user a short plan for each before building.

## How to work
- Rules: `/AGENTS.md` and the working agreement in `STATUS.md`. One issue at a time, sequentially: the laptop is old. No emulator.
- **Worker:** a Claude Opus 5.5 subagent on low effort (`subagent_type: claude`, `model: opus`, `effort: low`, background). It edits only. The main session reviews the whole diff, reruns the checks, ships. Fallbacks are in `STATUS.md`.
- Failing test first. The device tests (`android/dictation/src/androidTest`) can only be compiled until a phone is on USB.
- No new dependency without the user. After any dependency change: `node scripts/licenses.mjs`.
- Each PR explains one Kotlin, Rust or TypeScript concept for the user, who is learning. Use the `pr` skill's template.
- Merge into `develop` yourself once CI is green (about 12 minutes). Never into `main` without an OK.

## Commands
```sh
(cd android && ./gradlew :dictation:testDebugUnitTest :dictation:assembleDebugAndroidTest :dictation:lintDebug)   # 82 JVM tests on 2026-12-16
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
(cd app && pnpm test && pnpm exec tsc --noEmit)
(cd app && NDK_HOME=$ANDROID_HOME/ndk/28.2.13676358 pnpm tauri android build --apk --target aarch64)
```

Test APK: sign the unsigned release APK with this laptop's debug key, so that it installs over the one the user has. The password is Android's public default for debug keys.
```sh
ANDROID_KEYSTORE_PASSWORD=android ANDROID_KEY_ALIAS=androiddebugkey scripts/release.sh sign ~/.android/debug.keystore \
  app/src-tauri/gen/android/app/build/outputs/apk/universal/release/app-universal-release-unsigned.apk ~/Downloads/wispr-free-test.apk
scripts/check-apk.sh ~/Downloads/wispr-free-test.apk
```

## Trap: branches after a squash merge
`develop` gets squash merges. A branch started from an unmerged branch conflicts afterwards, and then **CI never starts** (this happened on #87). Either wait for the merge and branch from a fresh `origin/develop`, or run `git rebase --onto origin/develop <old tip>`.

## Notes per issue
**#88**
- Change `AccessibilityField.snapshot()` only. Trigger: text not empty, no hint flag, selection -1/-1. Then ask `getSurroundingText` of the input connection; empty before, after and selected means the box is empty.
- It is a blocking call, so never make it for a box that reports a cursor. Check the focus first: the connection belongs to whatever has focus.
- The snapshot is also used to verify after writing. Right after the write the app may still report its hint.
- Put the decision in a small pure function for JVM tests, and add one through `Inserter` with the real Rust code. Add a Telegram-like box to the testbed.
- Amend decision 0004 and invariant 3 in `MVP-PLAN.md` (sensitive flag, user decision).
- Reproduced on the laptop: text "Message", selection -1/-1 gives `InvalidSelection` in `decide`. The WhatsApp cause is inferred: the user confirmed that it works once the box has a word in it.

**#89**
- `EngineHolder` owns the model on one worker thread. `trimMemory()` already frees it. `warmUp()` runs on the tap.
- Load times on the laptop: 0.3 s Light, 0.7 s Balanced, 1.6 s Most accurate.

**#92**
- `ModelStore::delete` refuses the active model (`crates/wispr-core/src/store.rs`); `app/src/Models.tsx` hides the button. The service runs in another process and may have the files open.

**#91**
- Prototype: `prototypes/splash-languages.html` (open in a browser; it loads fonts from Google, the app must not). The "melt" is a blur plus an SVG threshold filter, switched off while the letters stand still, or they look jagged.
- The spellings विस्पर फ़्री and விஸ்பர் ஃப்ரீ were shown to the user twice; they did not object, but did not confirm them either.

**#90**
- `OverlayWindow.kt`: the window is fixed to the right edge and only the height is saved (`DragListener`, `fractionFor`, `topFor`).

**#93, #94, #51**
- Prototype: `prototypes/model-catalog.html` (made-up numbers). Facts and candidates: `research/model-catalog.md`.

## What the user said about the first test
The app was "so good", and "Most accurate" was good and fast on their iQOO Neo 10R. It runs on the CPU, not the NPU. Nothing was measured, and no step of `device-test.md` has a recorded result.
