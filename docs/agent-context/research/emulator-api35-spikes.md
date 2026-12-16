# Emulator spike results (API 35, x86_64, Google APIs image)

Run 2026-12-16 with `spikes/android-a11y`. **Provisional:** stock Android only. Nothing here shows how OriginOS on the iQOO behaves. The run was cut short at the user's request; untested rows are marked.

| Spike | Result | Evidence |
|---|---|---|
| AP-S1 mic, no foreground service | **Pass** | Testbed app in front, bubble tapped, pink noise fed to the mic: RMS 4333, peak 17643, `isClientSilenced=false`. Silence baseline RMS 0.1 |
| AP-S2 mic with `microphone` FGS | **Pass** | FGS start allowed from the tap (`isForeground=true`), RMS 4348 |
| Process capability | Pass | `dumpsys activity processes`: `curCapability=LCMNFUA` (includes `M`), procState 5, no FGS |
| AP-S7 bubble | **Pass** | Keyboard stays up, typing continues, tap and drag work |
| AP-S9 sensitive fields | Pass | No bubble on a password field or an `accessibilityDataSensitive` field. Banking app: not tested |
| AP-S5 `commitText`, native EditText, cursor mid-draft | **Pass** | 25 → 41 chars, text matches, cursor at 38 as expected |
| AP-S5 `commitText`, native EditText, replace selection | **Pass** | 25 → 36 chars, text matches, cursor at 16 as expected |
| AP-S5 empty field, Compose, WebView, real apps | Not tested | |
| AP-S6 `ACTION_SET_TEXT` | Not tested | |
| AP-S3 concurrency, AP-S4 screen lock, AP-S8 install paths, SOAK | Not tested | Needs the phone |

## Design findings
1. **Never decide from `event.source`.** Opening the keyboard fires `TYPE_WINDOW_STATE_CHANGED` from a non-editable FrameLayout while the EditText still has focus, so an event-driven bubble hides itself. Treat events as triggers, then ask `findFocus(FOCUS_INPUT)`. A 60 ms coalescing delay worked.
2. A silent mic returns zeros with `isClientSilenced=false`, so that flag alone can't detect a dead mic. Check the level too.
3. Overlay coordinates are relative to the area below the status bar, and the view has no position until it is laid out.
4. `AccessibilityInputConnection.commitText` returns nothing. Success has to be checked by re-reading the field.

## Rig notes
The `-no-window` emulator binary has no PulseAudio support: the mic is silent and the gRPC `injectAudio` call segfaults it. The windowed binary under Xvfb, with a null sink's monitor as `PULSE_SOURCE`, works.
