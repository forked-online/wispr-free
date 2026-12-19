# First test on the iQOO Neo 10R

**2026-12-18:** the user tried the test APK on a phone and reported that it was good, with improvements to follow. No step below has a recorded result yet. Record each result here with the date. "Agent" steps need the phone on USB with USB debugging on.

Test APK: the release build signed with this machine's Android debug key (`~/.android/debug.keystore`). It must be uninstalled before a properly signed release can be installed.

## 1. Core path (about 10 minutes)

| # | Who | Step | Expected | Result |
|---|---|---|---|---|
| 1 | Agent | `adb install`, then `adb logcat -s WisprFree RustStdoutStderr AndroidRuntime` | Installs, no crash | |
| 2 | User | Open the app, go through the setup | Every step notices the return from Settings; nothing sits under the status bar | |
| 3 | User | Download "Balanced" on Wi-Fi | Progress moves, ends "ready and in use" | |
| 4 | User | Open a notes app, tap a text box | Round button on the right, keyboard stays up | |
| 5 | User | Tap it, say a sentence, tap ✓ | Bars move, spinner, text lands at the cursor, green ring | |
| 6 | User | Same, but tap × | Nothing is inserted | |
| 7 | User | Start, switch to another text box while talking | Recording is thrown away | |
| 8 | User | Start, type a letter by hand while talking, tap ✓ | Card with the text and the reason; paste works | |
| 9 | User | Password box | No round button | |
| 10 | User | WhatsApp, Gmail, Chrome | Same as 5 | |

## 2. Measurements (agent)

- `dumpsys meminfo` for `online.forked.wisprfree:dictation` idle and after a dictation (bar: 1.2 GB peak).
- Log lines `load model=… ms=` and `transcribe ms=` for a 5 s and a 30 s dictation (bar: 30 s of speech in 3 s).
- `dumpsys audio` after ✓, × and screen off: no active recording.
- `getprop` for Android version, page size and ABI (#1).

## 3. Automatic insertion tests (agent)

`InsertionDeviceTest` (`android/dictation/src/androidTest`) dictates into the testbed app with the real service, overlay and microphone. Only the recognition is fake, so no speech model is needed. **It compiles, but has never run on a phone.**

```sh
scripts/device-tests.sh
```

- Connect exactly one phone, unlock it, and don't touch it during the run. The script needs `adb` on the `PATH`, and `ANDROID_HOME` or a `local.properties` in `android/` and `spikes/android-a11y/`.
- Enter nothing private: the report shows the text of the testbed's fields. The test transcript stays on the phone's clipboard.
- The tests turn off our own accessibility services (packages starting with `online.forked.wispr`), so that only one bubble shows, and leave all others on. Afterwards the old list is put back, by the tests and again by the script.
- Gradle removes the test app at the end. The testbed stays; remove it with `adb uninstall online.forked.wispr.testbed`.
- vivo/iQOO phones usually have extra switches in Developer options that allow installs, simulated input and settings changes over USB. Their names, and whether this phone needs them, are unverified. Signs that one is missing: "timed out waiting for the accessibility service to start", a `SecurityException` about `INJECT_EVENTS`, or an install that is refused.
- If OriginOS asks whether the testbed may read the clipboard, allow it. The card tests paste to check the clipboard.

How the fake works: debug builds use it only while `fake-engine.txt` exists in the app's own data directory. Its first line is the delay in milliseconds, the rest is the transcript. Release builds don't contain this code.

### Edge cases and what covers them

From the checklist in `MVP-PLAN.md`. "Device" tests are in `InsertionDeviceTest`. "Manual" means nobody has automated it; do it by hand on the phone.

| Edge case | Covered by |
|---|---|
| Focus lost mid-recording | JVM `SessionMachineTest.focusLossCancelsAndTranscribingKeepsItsSnapshot`, `DictationControllerTest.movingToAnotherFieldDiscards`, `FocusLossGraceTest.onlyAnUnbrokenGapOf700MillisCounts`; device `switchingFieldsWhileRecordingDiscards` |
| App switch mid-transcribe | JVM `InserterTest.fieldGone`, `SessionMachineTest.focusLossCancelsAndTranscribingKeepsItsSnapshot`; the switch itself is manual |
| User edits the draft while transcribing | JVM `InserterTest.editedWhileSpeaking`, `DictationControllerTest.editedWhileSpeakingGoesToTheClipboard`; device `editWhileTranscribingIsKeptAndTheTranscriptCopied` |
| Selection replace | JVM `InserterTest.replacesTheSelection`; device `selectionIsReplaced` |
| Empty field showing a hint | JVM `InserterTest.hintIsNotText`; device `emptyFieldWithAHint`, `composeEmptyField`, `webTextarea` |
| Emoji/surrogate pairs at the cursor | Rust `every_utf16_selection_is_either_spliced_exactly_or_rejected`; device `cursorBetweenTwoEmoji` |
| RTL text | Rust `join.json` fixture "Arabic RTL"; in a real field: manual |
| Compose `getString` clearing | Device `composeEmptyField` and `composeCursorInTheMiddleOfADraft`, but they normally go through `commitText`. `SET_TEXT` in Compose: manual |
| Chrome contenteditable rejecting `SET_TEXT` | JVM `InserterTest.refusedSetTextIsUnusable`; device `webContenteditableInsertsAtTheCursorOrCopies` (WebView; Chrome itself is manual) |
| Password and sensitive fields | JVM `FieldEligibilityTest.allowsOnlyEditableFocusedSafeFields`; device `passwordFieldHasNoBubble`, `composePasswordFieldHasNoBubble`, `webPasswordFieldHasNoBubble`, `sensitiveFieldHasNoBubble`, `bubbleGoesWhenASensitiveFieldIsFocused` |
| Incoming call or Gboard voice typing holding the mic | JVM `DictationControllerTest.busyMicrophone`, `RecordingTest.readErrorReleasesTheMic`; a real call or Gboard: manual |
| Screen lock mid-recording | JVM `DictationControllerTest.screenOffDiscards`; real lock: manual |
| Accessibility service killed by vivo | Manual (SOAK) |
| Service disabled after reboot | Manual (SOAK) |
| 2-minute cap reached | JVM `RecordingTest.stopsItselfAtExactly120Seconds`, `DictationControllerTest.twoMinutesConfirmsByItself` |
| Silence-only clip | Rust `empty_and_silent_audio_do_not_call_the_engine`; JVM `DictationControllerTest.nothingHeard` |
| Model file deleted or corrupt on disk | JVM `DictationControllerTest.modelDeletedMeanwhile`, `EngineHolderTest.loadFailureZeroesTheAudioAndIsRetried`; Rust `truncated_manifest_file_is_rejected_before_native_load` |
| Low storage during download | Rust `reader_error_midstream_cleans_up`, `error_mapping_covers_core_errors`; a full phone: manual |
| Download interrupted | Rust `truncated_body_removes_partial_directory`, `stalled_response_times_out_and_cleans_partial_directory` |
| Switching models while a session is active | JVM `EngineHolderTest.closesTheOldModelBeforeLoadingTheNewOne`; during a real dictation: manual |
| Restricted-settings block on first enable | Manual (AP-S8) |

## 4. Later

- Install from the file manager instead of USB: does "Allow restricted settings" work as written in the app?
- Leave it installed overnight: is the service still on (#11)?
- Accuracy with the user's own voice (#27).
