# First test on the iQOO Neo 10R

Nothing in the Android app has run on a real phone yet. Record each result here with the date. "Agent" steps need the phone on USB with USB debugging on.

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

## 3. Later

- Install from the file manager instead of USB: does "Allow restricted settings" work as written in the app?
- Leave it installed overnight: is the service still on (#11)?
- Accuracy with the user's own voice (#27).
