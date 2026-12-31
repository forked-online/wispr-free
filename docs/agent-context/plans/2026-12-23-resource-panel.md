# Resource panel on the Models screen

Issue: [#125](https://github.com/forked-online/wispr-free/issues/125), part of epic [#124](https://github.com/forked-online/wispr-free/issues/124). Owner: maintainer. Drafted 2026-12-23. Approval: **approved by the maintainer 2026-12-23**.

## WHAT

Today the Models screen (`app/src/Models.tsx`) shows only storage: "X used · Y free on your phone" (`setup.storageBytes`, `SystemStatus.freeBytes`). A model card shows its size, and "0.9 s on your phone" after Compare (`ModelView.measuredMs`). Nothing shows RAM.

Wanted:

1. A panel at the top of the Models screen with:
   - phone RAM: free of total;
   - RAM Wispr Free uses now (app and dictation service together);
   - storage used by models and free (the existing line, moved into the panel).
2. The panel refreshes every 3 s while the Models screen is open and stops when the screen closes.
3. Each model card shows what the model needs:
   - **Download**: `sizeBytes` (already shown as Size; rename the label).
   - **Disk**: `spaceNeeded(model)` (`app/src/setup.ts`, size × 1.1).
   - **Memory**: the peak from the last Compare on this phone when there is one ("about 410 MB, measured on your phone"). Otherwise "at least <sizeBytes>" with the hint "Compare models to measure it". Model weights are loaded into memory, so file size is a floor, not a guess.
4. When the memory figure is higher than the phone's free RAM, the card shows a warning: "Your phone has X free; this model needs about Y. It may be slow or close other apps." The download is not blocked.

## WHY

The maintainer wants users to see what a model costs before they install it (epic #124). Increment 2, adding a model from a Hugging Face link, reuses the same estimate. Compare already measures peak memory (`Measurement.peak_bytes`, `VmHWM` of the helper process) but keeps it out of view.

## HOW

Current flow: `system_status` (Tauri command, `app/src-tauri/src/system.rs`) → on Android `SystemPlugin.resolveStatus` (`app/src-tauri/gen/android/app/src/main/java/online/forked/wisprfree/SystemPlugin.kt`) → `statusFields(...)` (`SystemStatus.kt`) → JSON → `SystemStatus` in Rust and in `app/src/api.ts`. `list_models` (`app/src-tauri/src/models.rs`) builds a `ModelView` per model, including `measuredMs` from `wispr_core::compare::load(root)`.

Changes:

| Value | Source | Why this source |
|---|---|---|
| `ramTotalBytes`, `ramAvailableBytes` | Rust, `/proc/meminfo` `MemTotal` and `MemAvailable`. Generalise the existing `parse_mem_total` in `models.rs` into one parser for both keys, with the same 64 KiB bound and the same `kB` checks. | Already read on Android for the recommendation; also works on desktop, so there is no `null` there. |
| `appRamBytes` | Kotlin. Get the app's own processes from `ActivityManager.runningAppProcesses`: the main process plus `:dictation`; `:compare` only exists during a Compare run. For each pid, read `VmRSS` from `/proc/<pid>/status`, then sum. Reuse the parsing style of `peakBytes()` in `android/dictation/.../compare/CompareRun.kt`, adding a `VmRSS` twin. `null` if no process could be read. | `ActivityManager.getProcessMemoryInfo` is rate-limited since Android Q: called too often, it returns the previous call's data (developer.android.com, ActivityManager reference). That is useless for a 3 s refresh. |
| `peakBytes` on `ModelView` | `models.rs`, from the same `Measurement` that gives `measuredMs`. | Already measured per model in its own process. |

- `SystemStatus` (Rust `system.rs` and TS `api.ts`) gains `ramTotalBytes: number | null`, `ramAvailableBytes: number | null` and `appRamBytes: number | null`. On desktop, `appRamBytes` is `null`.
- Where the Rust RAM values get filled is an implementer's choice. Either way, the existing Android `statusFields` JSON stays the source for the Kotlin fields.
- UI: a `ResourcePanel` in `Models.tsx` (or `ui.tsx` if it is shared). It polls `systemStatus()` every 3 s with `setInterval` and clears the interval on unmount. Put the estimate and warning rule in one pure function in `setup.ts`, next to `spaceNeeded`, so it can be tested without React. Words go in `copy.ts`.
- Not chosen:
  - CPU use. On Android 8+ apps can't read `/proc/stat`, and the maintainer asked for RAM.
  - A live overlay while dictating. The maintainer chose the panel only.
  - A background sampler. Polling happens only while the screen is open.

## Scope and edge cases

- In scope: the three new status fields, the panel, the card needs and the warning.
- Deferred: increments 2 and 3 of #124, and CPU.
- `/proc/meminfo` is missing, too large or malformed → the panel shows "Memory: unknown". No crash, and no `0` passed off as real.
- `MemAvailable` is absent (very old kernels) → `ramAvailableBytes: null`. The warning is skipped.
- A `/proc/<pid>/status` that can't be read (process gone mid-read, or hidden) → that pid is skipped. If none can be read → `null`. Log once; don't swallow silently.
- Measured `peakBytes` exists but `null` (the phone didn't report it) → fall back to the floor.
- A model removed from the catalog but still installed (`inCatalog: false`) shows the same needs.
- The screen is closed during a request → no state update after unmount.
- The 3 s poll must not overlap: skip a tick while a call is still running.

## Acceptance and verification

Red first, for each item:

- **Rust:**
  - A meminfo parser test for `MemTotal` and `MemAvailable`, covering missing key, bad unit, zero and oversize. The extended form of the existing `parses_linux_meminfo_in_kib_with_bounds`.
  - `ModelView` serialises `peakBytes` from a stored measurement; it is absent when not measured.
  - `SystemStatus` round-trips the new fields from the Android JSON. Extend the existing `system.rs` test that parses `freeBytes`.
- **Kotlin:**
  - A `VmRSS` parser test next to the `peakBytes` tests.
  - `statusFields` includes `appRamBytes`. Extend `SystemStatusTest.kt`.
- **TS:**
  - The estimate function: measured beats floor; floor when not measured; warning only when need > available and available is known.
  - `Models.test.tsx`: the panel renders the values, shows "unknown" for nulls, polls, and stops polling on unmount (fake timers).
- **Full checks**, on agent-hub:
  - `cargo fmt --check`, both clippy runs, both `cargo test` runs.
  - In `app/`: `pnpm tsc --noEmit`, `pnpm test`.
  - Android JVM tests and the release APK + `scripts/check-apk.sh`.
  - Same commands as CI and as the hub proof in SELF-HOST-VPS `plan/agent-hub-orca.md`.
- **Maintainer, on the iQOO:**
  - Open Models. The phone RAM numbers are close to Settings → Developer options → Memory.
  - App RAM rises after the first dictation, when the model loads, and falls once the model is freed after use (#89).
  - A model above free RAM shows the warning.

## Risk and rollback

- Read-only. It adds three status fields and a field on `ModelView`; no stored data changes.
- Failure impact: wrong or missing numbers on one screen. Dictation is unaffected.
- Rollback: revert the PR.
- Polling cost: one small IPC call and a few `/proc` reads every 3 s, only while the Models screen is open.

## Decisions and handoff

- 2026-12-23, maintainer:
  - Hugging Face links only for user models (increment 2).
  - The 4 existing engines first.
  - Panel only.
  - Resources first.
- 2026-12-23: maintainer approved this spec ("Approved, go ahead").
- **Unverified until the phone check:** that an app can read `/proc/<pid>/status` of its own `:dictation` process on OriginOS 6. Same uid, so expected yes. If not, the panel shows the main process only and labels it so.
- Next: on approval, an Orca worker on agent-hub implements it on `feature/resource-panel` (Claude Opus 5.5, low effort). The laptop session reviews, checks and merges into `develop`.
