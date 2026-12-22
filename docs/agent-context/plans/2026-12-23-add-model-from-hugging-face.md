# Add a speech model from a Hugging Face link

Issue: [#127](https://github.com/forked-online/wispr-free/issues/127), step 2 of epic [#124](https://github.com/forked-online/wispr-free/issues/124). Owner: maintainer. Drafted 2026-12-23. Approval: **approved by the maintainer 2026-12-23**. The maintainer said "implement the entire feature and then release". Choices made by the coordinator under that approval are marked *(default)*.

## WHAT

Today a user can only install models from the curated list (`crates/wispr-core/assets/models.json`, refreshed online by `catalog.rs`).

Wanted:

1. In **Models → My models**, an **Add from Hugging Face** button opens a form. The user pastes a link and taps **Check**. Accepted link forms:
   - `https://huggingface.co/<owner>/<repo>`
   - `…/tree/<rev>[/<dir>]`
   - `…/blob/<rev>/<path>`
   - a bare `<owner>/<repo>`
2. The app asks the Hugging Face API about the repo, at the commit the link names (default `main`). It then shows a preview card:
   - name and the repo;
   - the detected engine;
   - the files it will download;
   - Download / Disk / Memory, using `memoryNeed()` from #125, plus the low-RAM warning;
   - license.
3. **Download** uses the existing download path, with the existing progress, cancel and low-space check. Afterwards the model is in **My models** with an **Added by you** badge (and **Testing**), can be made active, appears in **Compare**, and can be deleted.
4. When the repo can't be used, the form says why in plain words:
   - not found;
   - private or gated;
   - no supported engine (name what was found, e.g. "looks like Whisper: coming in the next update", "Moonshine v1 is not supported");
   - files too large;
   - offline.

## WHY

Epic #124: the maintainer wants to try models beyond the curated six, because the best one gets about 80–85% right for them.

## HOW

Current flow, traced 2026-12-23:
- `download::download_model(entry, models_dir, …)` downloads each `ModelFile`, checking each file's sha256 and size. It writes the entry to `<model dir>/ENTRY_FILE`, then publishes the directory.
- `ModelStore::installed`/`entry` (`store.rs`) list any model directory with a valid saved entry, even if the current list doesn't include it.
- `list_models_at` (`app/src-tauri/src/models.rs`) already shows such models with `inCatalog: false`.
- So a user model is **a `ModelEntry` built from Hugging Face, handed to the existing download**. No new store or second list is needed.

### Hugging Face API

Facts observed 2026-12-23 with `curl`:
- `GET https://huggingface.co/api/models/<owner>/<repo>/revision/<rev>` returns `sha` (the 40-hex commit), `private`, `gated`, `disabled`, and `cardData.license` / `cardData.language` when the model card sets them.
- `GET https://huggingface.co/api/models/<owner>/<repo>/tree/<sha>?recursive=true` returns entries `{type, path, size, oid, lfs?: {oid: <sha256>, size}}`.
- Large files are LFS and carry their sha256 in `lfs.oid`. Small text files like `tokens.txt` are **not** LFS: they have only a git SHA-1 `oid`.
- `…/resolve/<sha>/<path>` answers with a same-host 307, which the existing download already follows for curated `tokens.txt`.

### Files and checks

- **LFS files:** sha256 and size come from `lfs`.
- **Non-LFS files** (only `tokens.txt`-like ones are needed):
  - Fetch them first, from the pinned `resolve` URL, at most 4 MiB each *(default)*.
  - The size must equal the tree `size`.
  - Compute the sha256 locally and put it into the entry.
  - The download path then checks them again like any file.
  - The pinned commit plus HTTPS is the trust root here, the same as for the LFS hash, which also comes from Hugging Face. No SHA-1 is computed, because that would need a new dependency.
- **Network:** HTTPS only; host `huggingface.co`, and no redirects for API calls; 15 s timeout; API JSON at most 1 MiB. Mirror `catalog.rs::fetch_from` and its tests that use a local TCP server.
- **Owner and repo:** each must match `[A-Za-z0-9][A-Za-z0-9._-]{0,95}`; refuse anything else, which also rules out path traversal.
- **Paths:** `<rev>` and `<dir>` are percent-free and have no `.`/`..` segments.
- **Folder:** all needed files must sit in the same folder, the root or one subfolder. The local name is the file's basename and must pass `SafeFileName`. Each URL is `https://huggingface.co/<owner>/<repo>/resolve/<sha>/<path>` and must pass `PinnedUrl`.
- **Size:** each file is at most the manifest's existing `MAX_FILE_BYTES` (2 GiB).

### Engine detection

A pure function of the file list, with unit tests from the real trees above. Prefer `*.int8.onnx` when both int8 and float variants exist *(default)*.

| Engine | Files |
|---|---|
| `nemo-transducer` | `encoder*.onnx` + `decoder*.onnx` + `joiner*.onnx` + `tokens.txt` |
| `moonshine-v2` | `encoder_model*.ort` + `decoder_model_merged*.ort` + `tokens.txt` |
| `nemo-ctc` / `omnilingual-ctc` | one `model*.onnx` + `tokens.txt` |

- **CTC case:** the repo name containing `omnilingual` means Omnilingual; otherwise NeMo CTC. Show the engine in the preview so the user can tell *(default)*.
- **Recognised but unsupported:**
  - Whisper (`*-encoder*.onnx` + `*-decoder*.onnx` + `*-tokens.txt`) → "coming in the next update" (#128).
  - Moonshine v1 (`preprocess.onnx` + `encode*.onnx`) → not supported.
- Anything else → "no speech model we can run".

### The entry

| Field | Value |
|---|---|
| `id` | `hf-` + the repo name lowercased, with every other character mapped to `-`, collapsed, cut to 64 bytes and valid as a `ModelId`. If that id is already installed → "already added". |
| `name` | The repo name without a leading `sherpa-onnx-`, cut to `MAX_NAME_CHARS` (40), with trailing `-` `_` `.` trimmed (review change 2026-12-23: the plain cut showed "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-"). |
| `tier` | `standard` |
| `status` | `testing`, so it is never "Best for your phone" *(default)*. |
| `icon` | none |
| `languages` | Valid tags from `cardData.language`, a string or a list. Otherwise `["und"]` (BCP-47 "undetermined"), shown as "Unknown language". Don't invent "en". |
| `license` | `cardData.license`, else `unknown`. |
| `attribution` | `<owner>/<repo> on Hugging Face` |
| `recommend_min_ram_bytes` | `null` |

- Validate the entry with the same checks as list entries. Expose a constructor or `ModelEntry::parse` on its JSON rather than skipping validation.

### Where it lives

- **`wispr-core`:** a new `huggingface.rs` with link parsing, the API fetch, engine detection, the non-LFS prefetch and entry building. Pure parts are unit-tested and network parts are tested against a local server, like `catalog.rs`.
- **Tauri:** two commands in `app/src-tauri/src/models.rs`.
  - `check_hf_model(link)` returns a preview `ModelView` plus the files; it keeps the built entry in `ModelsState` under its id.
  - `download_model` accepts that id: look up the pending user entry when the id is not in the list, and reuse the existing download + progress code.
- **UI:**
  - `app/src/Models.tsx`: the form on the My models tab, the preview card (reuse `ModelCard` where possible) and the badge "Added by you" for `id` starting `hf-` and `inCatalog: false`.
  - Words in `copy.ts`.
  - `languageName("und")` returns "Unknown language".
- **Kotlin:** nothing expected. The dictation engine and Compare read the saved entry through the store. Verify that Compare accepts a user model; if not, fix it there.

## Scope and edge cases

- **In scope:** the 4 existing engines, public repos, one model per repo.
- **Deferred:** Whisper (#128), local files, private or gated repos, and other hosts.
- Hugging Face gives no commit → the link is refused, nothing is downloaded.
- The link names a file (`/blob/<rev>/x.onnx`) → use its folder.
- Two candidate sets in different folders → refuse with "this repo holds several models; link to one folder".
- Offline or timeout → the form says "couldn't reach Hugging Face".
- The download fails or is cancelled → the existing cleanup (`PartialDirectory`); nothing is left in My models.
- The repo changes after Check → no effect, because files are pinned to the checked commit.
- Deleting a user model → it disappears (it isn't in the list); its Compare numbers are dropped by the existing `record` logic, or stay harmlessly.
- The app restarts between Check and Download → the pending entry is gone; Check again. No persistence of unchecked entries.
- **Privacy:** Hugging Face is contacted only when the user taps Check. The form says "Checking contacts Hugging Face; it sees your IP address", like the catalog note.

## Acceptance and verification

Red first, for every item.

- **Rust unit tests:**
  - Link parsing: all accepted forms; rejects traversal, `%`, other hosts, bad owner or repo.
  - Engine detection: the 4 engines, int8 preference, Whisper and Moonshine v1 recognised as unsupported, a mixed-folder refusal, using the real trees recorded above.
  - Entry building: id slug and collision, `und` fallback, license fallback, `testing` status.
  - Non-LFS prefetch: size mismatch fails; over 4 MiB fails.
- **Rust network tests (local server):**
  - The revision → tree → entry happy path.
  - private / gated / 404 / oversize JSON / redirect refused.
- **Tauri test:** a checked entry can be downloaded through the `download_model` path into a temp root (a local server serves the files), then appears in `list_models_at` with `inCatalog: false`.
- **TS:** the form states (idle, checking, preview, error kinds), the badge, "Unknown language", and Download calling the API with the checked id.
- **Full checks on agent-hub:** the same set as #125, including the release APK and `check-apk.sh`.
- **Maintainer, on the iQOO:**
  - Add `https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8`, or any public sherpa-onnx NeMo transducer repo.
  - Download it, make it active and dictate.
  - Compare it against Parakeet 0.6B v2.
  - Delete it.

## Risk and rollback

- **Risk:** this downloads files a user chose, not files we checked. The mitigations:
  - Only huggingface.co.
  - Pinned commit, with sha256 and size verified.
  - The existing per-file 2 GiB cap and space check.
  - Engines limited to the 4 we run.
- **What could still go wrong:** a model that crashes sherpa-onnx. In dictation that ends the `:dictation` process, which restarts; in Compare each model runs in its own process (#93).
- **Data:** user models live in the existing models folder with their saved entry. Rolling back the code leaves them installed and still working, because the store reads the saved entry.
- **Rollback:** revert the PR.

## Decisions and handoff

- 2026-12-23, maintainer: Hugging Face links only; 4 engines first; pin the commit and use Hugging Face's sha256.
- The *(default)* choices above were made by the coordinator.
- Next: an Orca worker on agent-hub (Claude Opus 5.5, low effort) implements it on `feature/add-model-hf`. The laptop session reviews, checks and merges into `develop`. Then #128.
