# Floating icon: vibrate on touch, on hold, on each option, on pick

Issue: [#117](https://github.com/forked-online/wispr-free/issues/117). Owner: maintainer. Date: 2026-12-20. State: **approved 2026-12-20 ("go haptics"), implemented on `feature/hold-haptics`; device check pending.**

## WHAT

Reported by the maintainer (iQOO, test APK `d8a8ee1`): holding the bubble gives no vibration, and the menu seems to open only when the finger lifts.

Wanted (maintainer, 2026-12-20). Each moment gets one short pulse, never a repeating one:

1. The finger touches the icon, including a plain tap or the start of a drag → light tick.
2. The hold reaches 400 ms and the menu opens → firm buzz.
3. Sliding onto each option → light tick.
4. Lifting on an option → confirm buzz.

When the menu opens stays as it is now. The maintainer chose not to change it: add the vibrations plus a log line that shows which path opened the menu.

## Current code (read on 2026-12-20)

- `ui/OverlayWindow.kt` `DragListener`: `ACTION_DOWN` posts a `hold` runnable at 400 ms → `actions.hold()` → `DictationController.onHold()` → `Event.Hold` → the menu shows. **The menu already opens under the finger.** No haptic fires here.
- `ACTION_MOVE` after hold: `menu.hover(...)` true → `performHapticFeedback(CLOCK_TICK)`. This is the **only** haptic in the overlay.
- `ACTION_UP`: `menu.release(...)` picks the option. No haptic.
- `ACTION_UP` fallback: if the runnable never fired but the touch lasted ≥ 400 ms (`classifyGesture` → `HOLD_MENU`), it calls `actions.hold()` **on release**. That is the "opens when I lift" path. It runs only if the runnable hadn't run by the time the finger lifted, for example when the main thread was busy. When the runnable runs, `holdFired` is set even if `onHold()` ignores the hold (wrong phase or a model saving). In that case nothing opens at all.

Why the maintainer feels nothing: no haptic on open, and `CLOCK_TICK` is a very light effect. Many OEM skins weaken or drop it. That last part is unverified on the iQOO.

## HOW

- `ACTION_DOWN`: `performHapticFeedback(VIRTUAL_KEY)` (light, made for on-screen keys).
- When the menu opens on hold: `performHapticFeedback(LONG_PRESS)`, only when the menu actually opened. Make `actions.hold()` (or `onHold`) return whether it opened.
- Slide tick: `SEGMENT_TICK` on API 34+ (meant for "switching between a series of choices"), `CLOCK_TICK` on 33 (minSdk = 33).
- Lifting on an option (mode, model, profile, pill): `CONFIRM` (API 30+). Lifting on empty space: none.
- Every vibration goes through `View.performHapticFeedback`, which respects the user's system touch-feedback setting. No `VIBRATE` permission, no new dependency.
- Debug log (`platform.log`) when the menu opens, with `fired=runnable|release` and elapsed ms. On the phone, this shows whether the iQOO goes down the release path.

## Scope and edge cases

| Case | Behavior |
|---|---|
| Phone touch feedback off in Settings | No vibration (system setting respected). |
| Hold during recording or a model save | The menu doesn't open, so no buzz. |
| Drag (moved past slop before 400 ms) | Touch tick only; no hold buzz. |
| Plain tap (starts dictation) | Touch tick only. |
| Slide back and forth over the same option | One tick per change of option (existing `hover` contract). |
| Lift outside every option | The menu stays open for a tap (existing). No confirm buzz. |

Out of scope: custom vibration strength or patterns (`Vibrator` + `VibrationEffect`). Upgrade path: if the iQOO still feels too weak with the constants above.

## Acceptance and verification

- JVM: a small pure function `hapticFor(event)` (touch / open / hover-changed / picked → constant, API-aware). Red test first: it doesn't exist yet. Then `./gradlew :dictation:testDebugUnitTest` plus the full checks.
- Device (maintainer, iQOO): tap the bubble → light tick. Hold → firm buzz at about 0.4 s. Slide across options → a tick each. Lift on Polish → confirm buzz, then recording starts. Then turn touch feedback off in Settings → no vibration. Check the `fired=` log line over `adb logcat`.

## Risk and rollback

Haptics only. Revert the commit. No data changes.

## Decisions and handoff

- 2026-12-20 maintainer: vibrate on touch, hold and pick, plus the existing slide tick. Single pulses, no repeating. Open timing unchanged; log the open path.
- Open, after the device check: if the iQOO log shows `fired=release`, decide whether to make the menu open under the finger. That is a separate change.
- Next: approval → issue → TDD.
