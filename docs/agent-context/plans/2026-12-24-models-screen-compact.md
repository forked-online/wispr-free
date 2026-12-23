# Models screen: compact rows, one "Add a model" tab, and a search link for models that work

Issue: [#131](https://github.com/forked-online/wispr-free/issues/131), part of epic [#124](https://github.com/forked-online/wispr-free/issues/124). Owner: maintainer. Drafted 2026-12-24. Approval: **the maintainer picked layout A of three phone prototypes and asked for it to be implemented, 2026-12-24.**

## WHAT

Today `app/src/Models.tsx` shows:

- a `ResourcePanel` (Memory · Wispr Free uses · Storage) always open at the top;
- tabs `My models` · `Catalog` · `Compare` (`TABS`, default tab `catalog`);
- in My models, an "Add from Hugging Face" button that opens the link form (`AddFromHuggingFace`);
- every model as a full `ModelCard`: up to 5 badges, name, exact name, description, 5 facts, up to 3 hint lines, download progress, buttons and the delete confirmation.

The maintainer finds it crowded. Wanted (layout A):

1. **Resource strip.** One line, closed by default: `Memory <free> free · App <appRam> · Disk <storage used>`. Tapping it opens three bars:
   - Memory: free of total;
   - Wispr Free uses;
   - Storage: used by models · free on the phone.

   Same values and the same 3 s poll as today (`useLiveStatus`). Unknown values show `UNKNOWN`, as today.
2. **Tabs: `My models` · `Add a model` · `Compare`.**
   - Default tab: `My models` when at least one model is downloaded, else `Add a model`.
   - `Compare` is unchanged.
3. **Compact model rows,** used in My models and in Add a model.
   - **Closed row:** name, one status badge (`In use` / `On your phone` / none), and one line: `<download size> · about <memory>`, using `memoryText(need)`.
   - **Open row** (tap): the rest of today's card content: exact name, description, the other badges (Best for your phone, Testing, Added by you), the facts, the hints and warning, the actions, the progress and the delete confirmation.
   - The in-use row starts open.
   - A row stays open, and cannot be closed, while its download runs or its delete confirmation is showing.
   - While a download runs, the closed-row line shows the progress instead of the sizes, in case the user scrolled.
4. **Add a model tab:**
   - **"From our catalog" section:** the language chips and catalog rows (what the Catalog tab shows today), plus the GitHub privacy line and the Refresh button. The catalog check now runs when this tab opens (it used to run when Catalog opened). Nothing else contacts GitHub.
   - **"From Hugging Face" section:** the link form, always visible (no "Add from Hugging Face" button first). Above the field:
     - help text: "Only sherpa-onnx speech models work here: NeMo transducer or CTC, Moonshine v2 and Whisper."
     - a **"Find models that work"** button that opens `https://huggingface.co/models?other=sherpa-onnx&pipeline_tag=automatic-speech-recognition` in the phone's browser.
   - Then the existing Check, preview card and download, unchanged in behaviour.
5. **New refusal for training weights.**
   - When `detect` finds no engine, and the repo has a file ending in `.safetensors`, `.bin`, `.pt`, `.pth`, `.ckpt` or `.nemo`, refuse with the new problem `trainingWeights`.
   - Text: "These are training weights, not a ready-to-run model. Tap Find models that work and look for a sherpa-onnx version."
   - All other no-engine cases keep `noEngine`.

## WHY

- The maintainer finds the screen too congested and picked A of three prototypes: compact rows, phone numbers on one line, and one place for getting models.
- On 2026-12-24 the maintainer pasted `moondream/parakeet-ultra` (only `model.safetensors`, 1.26 GB) and got "no speech model we can run" with no next step. A sherpa-onnx export, `mldecode/parakeet-ultra-onnx-int8`, works.
- Checked 2026-12-24:
  - The search link above reports `numTotalItems: 535` on the web page.
  - The API with `filter=sherpa-onnx&filter=automatic-speech-recognition` returns 537 and includes `mldecode/parakeet-ultra-onnx-int8`.
  - A name search (`search=sherpa-onnx`) returns only 224 and misses it, so don't use the name search.
- The tag also covers streaming models and engines we don't run, which is why the help text names the engines.

## HOW

**Opening the link (no new dependency).**

- The app has no opener plugin.
- Reuse the existing settings-intent path:
  - `openSettings(target)` in `app/src/api.ts`;
  - `system::open_settings` with `SettingsTarget` in `app/src-tauri/src/system.rs`;
  - `SystemPlugin.openSettings` in `app/src-tauri/gen/android/app/src/main/java/online/forked/wisprfree/SystemPlugin.kt`.
- Add a target `modelSearch`:
  - Kotlin builds `Intent(Intent.ACTION_VIEW, Uri.parse(<the fixed URL>))`.
  - The URL is a constant in Kotlin, never passed from the web view, so the web view can't open an arbitrary URL.
  - On desktop it does what the other targets do there.
  - If no browser handles it, the existing error path shows its message.
- Do not use `<a target="_blank">`: what the Tauri Android web view does with it is unverified.

**Rows.**

- Use native `<details>`/`<summary>`. The summary holds only text and badges: no buttons inside `<summary>`.
- Keep `ModelCard`'s logic (`useAction`, `fromButton` focus handling, delete confirmation, `DownloadProgress`, `DownloadResult`, `Notice`) and change only how it is laid out.
  - Use a controlled `open` so the in-use, download and confirm rules hold.
  - Closing a row cancels a pending delete confirmation.
- Bars: native `<meter>`, styled in `app/src/style.css` next to `.storage`.
- Remove or restyle `.storage` styles left unused.

**Words** go in `app/src/copy.ts`:

- the help text;
- "Find models that work";
- the `trainingWeights` text;
- the section titles "From our catalog" and "From Hugging Face";
- the tab label "Add a model".

Keep the existing `HF_PRIVACY` line.

**Rust:**

- `crates/wispr-core/src/huggingface.rs`: add `Problem::TrainingWeights` (kind `trainingWeights`), decided in `detect` only when no engine matched.
- TS `HfProblem` and `HF_PROBLEMS` gain the kind.

**Follow the prototype.** The maintainer chose it on the phone, and the spec text above wins where the two differ. It lives at `docs/agent-context/plans/2026-12-24-models-screen-prototype.html`: layout A is the first `<section class="phone">`, and it links `app/src/style.css` by relative path.

**Not chosen:**

- Layout B (in-use hero and sub-pages) and layout C (trimmed cards, a 4th tab).
- Fetching search results inside the app.
- An opener plugin, which would be a new dependency.

## Scope and edge cases

- In scope: items 1 to 5 above.
- Out of scope:
  - Compare;
  - dictation;
  - catalog contents;
  - unpacking `.tar.bz2` repos;
  - any public release (v0.1.1 needs the maintainer's OK).
- No downloaded models → the default tab is Add a model, and My models shows its existing empty text pointing to "Add a model" (replacing "Get one from the Catalog").
- After a download finishes in Add a model, the model appears in My models, as today.
- The Hugging Face preview card is a compact row that starts open.
- Language chips appear only when the catalog has more than one language, as today.
- Screen readers:
  - each row's summary reads the name and status;
  - focus handling after a tapped button disappears stays as today (`fromButton`).
- Dark mode: bars and rows use the existing CSS variables.

## Acceptance and verification

Red first, for each item. Existing tests that name the old `Catalog` tab or the "Add from Hugging Face" button change because the behaviour changes. Update them to the new labels, and say so in the PR; don't weaken their assertions.

- **Rust:** `detect` returns `TrainingWeights` for a tree with only `model.safetensors` + `config.json` + `tokenizer.json`, the shape of `moondream/parakeet-ultra`. Use a real tree fixture fetched from the API into `crates/wispr-core/tests/fixtures/hf/`, like the existing ones. It still returns `NoEngine` for a tree with no weights at all.
- **Rust/Kotlin:** `SettingsTarget` deserialises `modelSearch`. If the Kotlin test setup allows it, a JVM test that the intent is ACTION_VIEW with the fixed URL.
- **TS (`app/src/Models.test.tsx`):**
  - The strip shows the one-line summary and opens to the three bars.
  - Default tab: My models with a downloaded model; Add a model without.
  - The catalog check runs on opening Add a model, and not on opening My models.
  - A row is closed by default, except the in-use one. Opening it shows the actions.
  - A row stays open during a download and a delete confirmation.
  - "Find models that work" calls `openSettings("modelSearch")`.
  - `trainingWeights` shows its text.
  - All existing HF, download, delete and Compare tests still pass.
- **Full checks** on agent-hub (same as CI):
  - `cargo fmt --check`, both clippy runs, both `cargo test` runs;
  - in `app/`: `pnpm tsc --noEmit`, `pnpm test`;
  - Android JVM tests;
  - the release APK + `scripts/check-apk.sh`.
- **Run the changed UI:**
  - Render the Models screen in a headless browser with Tauri `mockIPC`.
  - Screenshot: strip closed and open, My models, Add a model, a row open, the HF refusal.
  - Attach or describe them in the PR.
- **Maintainer, on the iQOO:**
  - The screen reads clearly.
  - "Find models that work" opens the browser on the search.
  - `moondream/parakeet-ultra` shows the training-weights text.
  - `mldecode/parakeet-ultra-onnx-int8` still checks and downloads.

## Risk and rollback

- UI and one new refusal kind; no stored data changes.
- Failure impact: the Models screen looks or behaves wrong. Dictation is unaffected.
- Rollback: revert the PR.

## Decisions and handoff

- 2026-12-24, maintainer: layout A, out of the three prototypes; focus on the deep link and a less congested Models screen.
- 2026-12-24, orchestrator, cheap to reverse:
  - the default-tab rule;
  - the catalog check moves to Add a model;
  - the intent target instead of an opener plugin;
  - the list of weight-file extensions.
- Implementer: an Orca worker on agent-hub, Codex `gpt-6-luna`, medium effort (maintainer's choice for this ticket).
  - Branch `feature/models-compact` from `develop`.
  - Open a PR to `develop` with `Closes #131` left out: the issue stays open for the phone check.
  - The worker never merges.
- The laptop session reviews and merges into `develop`. That push publishes the signed `test` pre-release: https://github.com/forked-online/wispr-free/releases/download/test/wispr-free-test-arm64.apk
