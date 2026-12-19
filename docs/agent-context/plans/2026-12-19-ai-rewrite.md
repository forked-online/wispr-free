# Plan: Generate & Polish with your own key (2026-12-19)

Resumable from this file alone. Issue: #101. Visual spec: [`prototypes/ai-rewrite.html`](../../../prototypes/ai-rewrite.html) (open it in a browser).

**State:** approved by the maintainer on 2026-12-19 ("go ahead, implement it"). Built by Orca workers in three tasks, A → (B ∥ C).

## What the user gets
- **Tap the bubble** = speech to text, unchanged.
- **Hold the bubble** (≥ 400 ms) = three actions fan out: **Generate**, **Polish**, **Speech to text**.
- **Generate**: the user *speaks an instruction* ("say yes but I'll be ten minutes late"). The model writes the message, using the field's current text as context.
- **Polish**: the user speaks the message itself; the model rewrites it in the active profile's style.
- The result is **inserted directly**. The card then offers **Regenerate**, **Undo** and a **profile chip** (switch profile → regenerate).
- **Bring your own key**: OpenRouter or OpenCode Go. **Off by default.** Speech to text never leaves the phone.
- **Profiles**: name + guardrail prompt + model. One is active.

## Decisions (maintainer, 2026-12-19)
1. Generate input is **speech only**. No typing box in the overlay: a focusable overlay window takes input focus away from the target field, and the insert has nowhere to go.
2. Tap = STT, hold = the three actions.
3. Insert directly, then Regenerate / Undo. No preview step.
4. Providers for the MVP: OpenRouter and OpenCode Go.

## Verified facts (2026-12-19)
| | OpenRouter | OpenCode Go |
|---|---|---|
| Chat | `POST https://openrouter.ai/api/v1/chat/completions` | `POST https://opencode.ai/inference/go/v1/chat/completions` |
| Auth | `Authorization: Bearer <key>` | `Authorization: Bearer <key>` |
| Required headers | none (`HTTP-Referer`, `X-OpenRouter-Title` optional) | **`x-opencode-session: <stable id>`** (without it: HTTP 400 `MissingSessionID`, observed); a `User-Agent` like `wispr-free/<version>` |
| Models | `GET https://openrouter.ai/api/v1/models` → `data[].id` (auth optional) | `GET https://opencode.ai/inference/go/v1/models` → `data[].id`, `type: "chat"` (observed, no auth) |

Sources: openrouter.ai/docs/api-reference/overview, …/list-available-models, opencode.ai/docs/go, plus live calls without a key. OpenCode says every text model also works through chat completions (Console translates).
- No new dependency: `ureq` 3 (rustls) and `serde_json` are already in `wispr-core`.
- The app already has the `INTERNET` permission. The Tauri app module depends on `:dictation`, so Kotlin code there is shared by the UI and the service.

## Architecture
```mermaid
flowchart LR
  UI[Tauri UI: Settings → AI] -->|profiles: Tauri commands| PS[(profiles.json<br/>wispr-core ProfileStore)]
  UI -->|key: SystemPlugin| KV[(KeyVault<br/>Android Keystore, AES-GCM)]
  UI -->|Test key / models| RW
  SVC[Dictation service] -->|hold → Generate/Polish| STT[EngineHolder transcribe]
  STT --> RW[wispr-core rewrite<br/>via UniFFI]
  KV --> RW
  PS --> RW
  RW -->|text or error| INS[Inserter]
  INS -->|error → raw transcript| INS
```

## Rules
- **Fallback**: no key, AI off, bad key, offline, HTTP error, empty answer, or timeout (15 s total) → insert the **raw transcript**, and the card says why in plain words. Never lose what was said.
- **Context for Generate**: the field's current text, capped at 2,000 chars (keep the end). Polish sends only the spoken text.
- Sensitive or password fields: no AI actions (the bubble already hides).
- The key is never logged, never in an error message, never in backups (`allowBackup=false` already), never sent to the WebView after saving (UI only sees "saved / not saved").
- Size caps (hostile input): response body ≤ 64 KB; model list ≤ 2 MB; profile name ≤ 40 chars; prompt ≤ 4,000 chars; ≤ 20 profiles.
- Prompt: a fixed base system prompt ("Write only the message text. No quotes, no preface. Keep the user's meaning; never invent facts, names, dates or numbers.") + the profile's guardrails + a mode line. Temperature: provider default.
- Undo restores the exact field text from before the insert (SET_TEXT with the saved text).

## Tasks
**A — Rust core + key vault** (one worker)
- `crates/wispr-core/src/rewrite.rs`: `Provider { OpenRouter, OpenCodeGo }` with base URLs; pure `build_request(provider, key, session, profile, mode, spoken, context) -> Request { url, headers, body }`; pure `parse_response(bytes) -> Result<String>`; `rewrite(...)` using `ureq` with a 15 s timeout and the size caps; `list_models(provider, key)`. Errors map to plain kinds: `NoKey`, `BadKey` (401/403), `Offline`, `Timeout`, `Provider(status)`, `Empty`.
- `crates/wispr-core/src/profiles.rs`: `ProfileStore` (`<root>/profiles.json`, atomic replace like `ModelStore`, validated, `enabled`, `provider`, `active` id, profiles list). Two default profiles on first read: Office and Friendly (texts in the prototype).
- `crates/wispr-android`: UniFFI exports `rewrite(root, key, mode, spoken, context)`, `list_models(provider, key)`, `profiles(root)`.
- `app/src-tauri`: typed commands for profiles CRUD, enable/disable, provider, active profile.
- `android/dictation/.../secrets/KeyVault.kt`: AES-GCM key in Android Keystore; encrypted blob in the app's files dir; `save(key)`, `load(): String?`, `clear()`, `has()`.
- Tests: request building per provider (headers incl. `x-opencode-session`), response parsing (good, empty, error JSON, oversize), profile validation and round-trip, a local `TcpListener` fake server for timeout / 401 / oversize.

**B — Dictation service** (after A)
- Hold gesture on the bubble → fan of three actions (OverlayWindow; touch target ≥ 48 dp; tap stays STT; drag from #90 still works).
- `SessionMachine` / `DictationController`: modes `Stt | Generate | Polish`; after transcription, Generate/Polish call `rewrite` on a worker thread; fallback to raw text per the rules.
- Card: "Writing…/Polishing…", then Regenerate, Undo, profile chip; error text when falling back.
- JVM tests with a fake rewriter: each mode, each fallback, Undo, Regenerate, hold vs tap vs drag.

**C — Settings UI** (after A, parallel with B)
- New "AI writing" screen from Home: off switch, the privacy warning, provider, key field (masked; Save, Test, Remove), profiles list, profile editor (name, guardrails, model picker from `list_models`, Save, Delete), active profile.
- `SystemPlugin.kt`: `saveKey`, `hasKey`, `clearKey`, `testKey` (calls `list_models` with the stored key).
- README and landing page: one sentence that Generate and Polish send text to the provider you choose; STT stays on the phone.
- Vitest for the screen; typed API with contract fixtures like the model commands.

## How to work
Same as `plans/2026-12-18-after-first-phone-test.md`: workers edit and commit on their branch, no heavy builds; the coordinator reviews, runs checks one at a time, opens PRs to `develop`, merges on green CI.

## Not verified yet
- Real calls with a key (needs the maintainer's key on the phone).
- Which models are fast enough for a chat reply; the 15 s timeout may need tuning.
