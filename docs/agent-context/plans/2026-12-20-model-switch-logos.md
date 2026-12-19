# Model logos and a Model option in the hold menu

Status: **approved by the maintainer 2026-12-20** ("yes implement and build"). Visual spec: `prototypes/hold-menu.html` (functions `GLYPHS`, `glyph`, `menuOptions`, `openPicker`, `radius`, `span`). Branch `feature/model-switch-logos`. Builds on the hold menu (`plans/2026-12-20-hold-menu.md`, merged in #109).

## Wanted

- Every model has a small logo. Shown in the hold menu only, not on the floating icon.
- Hold menu gets a 5th option, **Model**, last on the arc: the active model's logo, label = its name.
- Focusing Model (slide or tap) hides the other options and shows a column of the **downloaded** models beside it: logo, name, "0.9 s" when Compare measured it, "Testing" for Testing models. Current one outlined. Up to 6; with more, the 6th is "More…" → opens the app (Models if a deep link is cheap, else the start screen as "More…" for profiles does). Picking one makes it active; toast "Model: <name>. Loads on your next dictation". Nothing records, and a tap cannot start dictation while the choice is being saved. Same violet focus and haptic tick as everything else; pills take their own taps.
- **AI writing off:** holding opens the menu with only Speech to text and Model (today it does nothing).
- Arc for N options: middle span ±70° for 5, ±60° for 3–4, ±25° for 2; corners 0°..90°. Radius = max(100 dp middle / 104 dp corner, ceil(56 dp / (2 × sin(step / 2)))) so adjacent centres stay at least 56 dp apart in a straight line. While a picker is open, the other options are hidden (not faded) and the column's near edge sits 34 dp from the opening option, clamped 6 dp inside the screen.

## Logos (decided by the maintainer's OK of the prototype)

- Our own drawings, a fixed set: `bird` (Parakeet), `moon` (Moonshine), `deva` (अ, Hindi), `tamil` (அ, Tamil), `globe` (Omnilingual). Vector drawables for bird/moon/globe; the two letters can be text in the pill (the system has Devanagari and Tamil fonts). No company logos.
- `models.json` entries gain optional `"icon"` (one of the set) and optional `"name"` (display name). Fetched lists are parsed leniently: an unknown icon is treated as none. Unknown/none → monogram: the name's first two letters. An older saved entry can inherit the bundled logo and name for its ID. The engine continues to use the saved entry. No SVG or image ever comes from the network.
- The bundled list must name a known icon and a name for every model (test).
- The app keeps its own names in `app/src/copy.ts` (they win); the manifest `name` is the fallback for models the app has no words for (fetched ones) and the source for the dictation service.

## Design

- Core: `manifest.rs` `icon: Option<Icon>` (enum, serde kebab-case) + `name: Option<String>` (trimmed, ≤ 40 chars, validated like other strings). 
- UniFFI (`crates/wispr-android`): `installed_models(root) -> Vec<InstalledModel { id, name, icon: Option<String>, testing: bool, measured_ms: Option<u64>, active: bool }>` (uses `ModelStore::installed` + saved entries + `compare::load`), and `activate_model(root, id)`. The dictation service already reloads when the active id changes (`EngineHolder.engineFor`); check that, don't assume.
- Kotlin: `MenuWindow` gets the Model option and the model picker (reuse the profile pill column code; generalize it rather than copy). `OverlayModel.menuLayout` radius/span rule above. `DictationController` `chooseModel(id)` → activate, `CloseMenu`, toast. AI off → menu with STT + Model.
- Never switch model while recording/transcribing: the menu only opens from Ready/Inserted, which already guarantees it.

## Tests

- Rust: icon/name parsing (bundled strict, fetched lenient), bundled list has icons + names, `installed_models` (active flag, measured ms, testing, dropped-from-catalog model still listed), `activate_model` rejects unknown/`../`.
- JVM: arc radius keeps ≥ 56 dp for 2–5 options in middle and corners; picker column near the option and on screen; controller `chooseModel` activates and returns to Ready without recording; AI off → menu has exactly STT + Model.
- Vitest only if app code changes (names fallback).

## Only the phone can verify

Logo look on the iQOO, the Devanagari/Tamil letters rendering in the overlay, the model actually reloading on the next dictation after a switch.
