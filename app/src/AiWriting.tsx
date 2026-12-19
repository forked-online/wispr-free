import { useCallback, useEffect, useRef, useState } from "react";
import {
  aiSettings, clearAiKey, deleteProfile, hasAiKey, saveAiKey, saveProfile, setActiveProfile, setAiEnabled,
  setAiProvider, testAiKey, toApiError, type AiProfile, type AiProvider, type AiSettings, type SaveProfileInput,
} from "./api";
import {
  AI_MAX_NAME_CHARS, AI_MAX_PROFILES, AI_MAX_PROMPT_CHARS, AI_PROVIDERS, aiKeyErrorText, errorText, firstUnusedColor,
  PROFILE_COLORS, profileColor, providerName,
} from "./copy";
import { BackButton, Notice, Title } from "./ui";

interface ProfileDraft {
  id: string | null;
  title: string;
  name: string;
  guardrails: string;
  model: string;
  color: string;
}

function modelCountText(count: number): string {
  return count === 1 ? "Key works. 1 model available." : `Key works. ${count} models available.`;
}

export function AiWriting({ onBack }: { onBack: () => void }) {
  const [loadState, setLoadState] = useState<"loading" | "ready" | "failed">("loading");
  const [settings, setSettings] = useState<AiSettings | null>(null);
  const [keySaved, setKeySaved] = useState(false);
  const [keyDraft, setKeyDraft] = useState("");
  const [busy, setBusy] = useState(false);
  const [testingKey, setTestingKey] = useState(false);
  const [loadingModels, setLoadingModels] = useState(false);
  const [modelsByProvider, setModelsByProvider] = useState<Partial<Record<AiProvider, string[]>>>({});
  const [modelsProblem, setModelsProblem] = useState<string | null>(null);
  const [keyNotice, setKeyNotice] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<ProfileDraft | null>(null);

  const loadTurn = useRef(0);
  const testTurn = useRef(0);

  const load = useCallback(() => {
    const turn = ++loadTurn.current;
    setLoadState("loading");
    setProblem(null);
    void Promise.all([aiSettings(), hasAiKey()]).then(
      ([loadedSettings, saved]) => {
        if (turn !== loadTurn.current) return;
        setSettings(loadedSettings);
        setKeySaved(saved);
        setLoadState("ready");
      },
      () => {
        if (turn !== loadTurn.current) return;
        setLoadState("failed");
      },
    );
  }, []);

  useEffect(load, [load]);

  const fetchProviderModels = useCallback(async (provider: AiProvider, fromEditor: boolean) => {
    const turn = ++testTurn.current;
    if (fromEditor) {
      setLoadingModels(true);
      setModelsProblem(null);
    } else {
      setTestingKey(true);
      setKeyNotice(null);
    }
    try {
      const result = await testAiKey(provider);
      if (turn !== testTurn.current) return;
      if (result.ok) {
        setModelsByProvider((prev) => ({ ...prev, [provider]: result.models }));
        setModelsProblem(null);
        if (!fromEditor) setKeyNotice(modelCountText(result.models.length));
      } else {
        setModelsByProvider((prev) => {
          const next = { ...prev };
          delete next[provider];
          return next;
        });
        const message = aiKeyErrorText(result.error, provider, result.status);
        if (fromEditor) setModelsProblem(message);
        else setKeyNotice(message);
      }
    } catch (reason: unknown) {
      if (turn !== testTurn.current) return;
      const message = errorText(toApiError(reason));
      if (fromEditor) setModelsProblem(message);
      else setKeyNotice(message);
    } finally {
      if (turn === testTurn.current) {
        if (fromEditor) setLoadingModels(false);
        else setTestingKey(false);
      }
    }
  }, []);

  async function runSettingsChange(action: () => Promise<AiSettings>, after?: () => void) {
    setBusy(true);
    setProblem(null);
    try {
      const updated = await action();
      setSettings(updated);
      after?.();
    } catch (reason: unknown) {
      setProblem(errorText(toApiError(reason)));
    } finally {
      setBusy(false);
    }
  }

  async function onToggleEnabled(enabled: boolean) {
    await runSettingsChange(() => setAiEnabled(enabled));
  }

  async function onChangeProvider(provider: AiProvider) {
    await runSettingsChange(
      () => setAiProvider(provider),
      () => {
        testTurn.current += 1;
        setTestingKey(false);
        setLoadingModels(false);
        setKeyNotice(null);
        setModelsProblem(null);
      },
    );
  }

  async function onSetActive(id: string) {
    await runSettingsChange(() => setActiveProfile(id));
  }

  async function onSaveKey() {
    const trimmed = keyDraft.trim();
    if (!trimmed) return;
    setBusy(true);
    setKeyNotice(null);
    try {
      await saveAiKey(trimmed);
      testTurn.current += 1;
      setKeySaved(true);
      setKeyDraft("");
      setModelsByProvider({});
      setModelsProblem(null);
      setKeyNotice("API key saved.");
    } catch (reason: unknown) {
      setKeyNotice(errorText(toApiError(reason)));
    } finally {
      setBusy(false);
    }
  }

  async function onRemoveKey() {
    setBusy(true);
    setKeyNotice(null);
    try {
      await clearAiKey();
      testTurn.current += 1;
      setKeySaved(false);
      setKeyDraft("");
      setModelsByProvider({});
      setModelsProblem(null);
      setKeyNotice("API key removed.");
    } catch (reason: unknown) {
      setKeyNotice(errorText(toApiError(reason)));
    } finally {
      setBusy(false);
    }
  }

  function openEditor(profile: AiProfile | null) {
    if (!settings) return;
    setProblem(null);
    setModelsProblem(null);
    setEditing(
      profile
        ? {
          id: profile.id, title: profile.name, name: profile.name, guardrails: profile.guardrails,
          model: profile.model ?? "", color: profileColor(profile, settings.profiles.indexOf(profile)),
        }
        : { id: null, title: "", name: "", guardrails: "", model: "", color: firstUnusedColor(settings.profiles) },
    );
  }

  async function onSaveProfile(input: SaveProfileInput) {
    const updated = await saveProfile(input);
    setSettings(updated);
    setEditing(null);
  }

  async function onDeleteProfile(id: string) {
    const updated = await deleteProfile(id);
    setSettings(updated);
    setEditing(null);
  }

  if (loadState === "loading") {
    return (
      <main className="page">
        <header className="top"><BackButton onClick={onBack} /></header>
        <Title>AI writing</Title>
        <p role="status">Loading AI writing…</p>
      </main>
    );
  }

  if (loadState === "failed" || !settings) {
    return (
      <main className="page">
        <header className="top"><BackButton onClick={onBack} /></header>
        <Title>AI writing</Title>
        <p role="alert" className="notice">We couldn’t load your AI writing settings.</p>
        <button type="button" className="btn" onClick={load}>Try again</button>
      </main>
    );
  }

  if (editing) {
    return (
      <ProfileEditor
        draft={editing}
        provider={settings.provider}
        keySaved={keySaved}
        models={modelsByProvider[settings.provider]}
        loadingModels={loadingModels}
        modelsProblem={modelsProblem}
        canDelete={settings.profiles.length > 1}
        others={settings.profiles
          .map((profile, index) => ({ id: profile.id, name: profile.name, color: profileColor(profile, index) }))
          .filter((profile) => profile.id !== editing.id)}
        onRefreshModels={() => fetchProviderModels(settings.provider, true)}
        onSave={onSaveProfile}
        onDelete={onDeleteProfile}
        onBack={() => setEditing(null)}
      />
    );
  }

  return (
    <main className="page">
      <header className="top"><BackButton onClick={onBack} /></header>
      <Title>AI writing</Title>
      <div className="warn">
        Off by default. Generate and Polish send your words to the provider you choose. Speech to text always stays on your phone.
      </div>
      <Notice>{problem}</Notice>

      <label className="card switch-row">
        <span>
          <b>Enable AI writing</b>
          <span className="fine">
            {settings.enabled
              ? "On. Hold the round button for Generate and Polish."
              : "Off. Only on-device speech to text runs."}
          </span>
        </span>
        <input
          type="checkbox"
          role="switch"
          aria-label="Enable AI writing"
          checked={settings.enabled}
          disabled={busy}
          onChange={(event) => void onToggleEnabled(event.currentTarget.checked)}
        />
      </label>

      <section className="section">
        <div className="field-group">
          <label htmlFor="ai-provider">Provider</label>
          <select
            id="ai-provider"
            value={settings.provider}
            disabled={busy || testingKey}
            onChange={(event) => void onChangeProvider(event.currentTarget.value as AiProvider)}
          >
            {AI_PROVIDERS.map((item) => (
              <option key={item.id} value={item.id}>{item.name}</option>
            ))}
          </select>
        </div>

        <div className="field-group">
          <label htmlFor="ai-key">API key</label>
          <p className="fine" data-testid="key-status">
            {keySaved ? "Key saved on this phone." : "No key saved yet."}
          </p>
          <input
            id="ai-key"
            type="password"
            autoComplete="off"
            spellCheck={false}
            value={keyDraft}
            disabled={busy || testingKey}
            placeholder={keySaved ? "Saved — enter a new key to replace it" : "Paste your API key"}
            onChange={(event) => setKeyDraft(event.currentTarget.value)}
          />
          <div className="key-actions">
            <button
              type="button"
              className="btn go"
              disabled={busy || testingKey || keyDraft.trim().length === 0}
              onClick={() => void onSaveKey()}
            >Save key</button>
            <button
              type="button"
              className="btn"
              disabled={busy || testingKey || !keySaved}
              onClick={() => void fetchProviderModels(settings.provider, false)}
            >{testingKey ? "Testing…" : "Test key"}</button>
            <button
              type="button"
              className="btn danger"
              disabled={busy || testingKey || !keySaved}
              onClick={() => void onRemoveKey()}
            >Remove key</button>
          </div>
          <Notice>{keyNotice}</Notice>
          <p className="fine">
            Stored encrypted on this phone (Android Keystore). Never logged, never backed up.
          </p>
        </div>
      </section>

      <section className="section">
        <h2>Profiles</h2>
        <div className="cards">
          {settings.profiles.map((profile) => {
            const active = profile.id === settings.active;
            const titleId = `profile-${profile.id}`;
            return (
              <article key={profile.id} className="card" aria-labelledby={titleId} data-active={active}>
                <p className="badges">
                  {active && <span className="badge on">Active</span>}
                </p>
                <h3 id={titleId}>{profile.name}</h3>
                <p className="fine profile-preview">
                  {profile.guardrails.trim() || "No extra guardrails."}
                </p>
                <p className="fine">Model: {profile.model ?? "Provider default"}</p>
                <div className={active ? "single-action" : "pair"}>
                  {!active && (
                    <button
                      type="button"
                      className="btn go"
                      aria-describedby={titleId}
                      disabled={busy}
                      onClick={() => void onSetActive(profile.id)}
                    >Use this profile</button>
                  )}
                  <button
                    type="button"
                    className="btn"
                    aria-describedby={titleId}
                    disabled={busy}
                    onClick={() => openEditor(profile)}
                  >Edit</button>
                </div>
              </article>
            );
          })}
        </div>
        <button
          type="button"
          className="btn"
          disabled={busy || settings.profiles.length >= AI_MAX_PROFILES}
          onClick={() => openEditor(null)}
        >+ New profile</button>
        {settings.profiles.length >= AI_MAX_PROFILES && (
          <p className="fine">You can keep up to {AI_MAX_PROFILES} profiles.</p>
        )}
      </section>
    </main>
  );
}

interface EditorProps {
  draft: ProfileDraft;
  provider: AiProvider;
  keySaved: boolean;
  models: string[] | undefined;
  loadingModels: boolean;
  modelsProblem: string | null;
  canDelete: boolean;
  /** The other profiles and their colours, to dim the swatches they use. */
  others: ReadonlyArray<{ id: string; name: string; color: string }>;
  onRefreshModels: () => Promise<void>;
  onSave: (input: SaveProfileInput) => Promise<void>;
  onDelete: (id: string) => Promise<void>;
  onBack: () => void;
}

function ProfileEditor({
  draft, provider, keySaved, models, loadingModels, modelsProblem, canDelete, others, onRefreshModels, onSave, onDelete,
  onBack,
}: EditorProps) {
  const [name, setName] = useState(draft.name);
  const [guardrails, setGuardrails] = useState(draft.guardrails);
  const [model, setModel] = useState(draft.model);
  const [color, setColor] = useState(draft.color);
  const [saving, setSaving] = useState(false);
  const [confirming, setConfirming] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const autoFetched = useRef(false);

  useEffect(() => {
    if (autoFetched.current || !keySaved || models !== undefined) return;
    autoFetched.current = true;
    void onRefreshModels();
  }, [keySaved, models, onRefreshModels]);

  const modelOptions: string[] = [];
  const seen = new Set<string>();
  if (model && !(models ?? []).includes(model)) {
    seen.add(model);
    modelOptions.push(model);
  }
  for (const item of models ?? []) {
    if (!seen.has(item)) {
      seen.add(item);
      modelOptions.push(item);
    }
  }

  async function submit() {
    const trimmed = name.trim();
    if (!trimmed) {
      setProblem("Give this profile a name.");
      return;
    }
    setSaving(true);
    setProblem(null);
    try {
      await onSave({
        id: draft.id,
        name: trimmed,
        guardrails,
        model: model || null,
        ...(color !== draft.color ? { color } : {}),
      });
    } catch (reason: unknown) {
      setProblem(errorText(toApiError(reason)));
      setSaving(false);
    }
  }

  async function confirmDelete() {
    if (!draft.id) return;
    setSaving(true);
    setProblem(null);
    try {
      await onDelete(draft.id);
    } catch (reason: unknown) {
      setProblem(errorText(toApiError(reason)));
      setConfirming(false);
      setSaving(false);
    }
  }

  return (
    <main className="page">
      <header className="top"><BackButton onClick={onBack} /></header>
      <Title>{draft.id ? `Profile: ${draft.title}` : "New profile"}</Title>

      <div className="field-group">
        <label htmlFor="profile-name">Name</label>
        <input
          id="profile-name"
          type="text"
          maxLength={AI_MAX_NAME_CHARS}
          value={name}
          disabled={saving}
          onChange={(event) => setName(event.currentTarget.value)}
        />
      </div>

      <div className="field-group">
        <label htmlFor="profile-guardrails">How should it write? (your guardrails)</label>
        <textarea
          id="profile-guardrails"
          rows={5}
          maxLength={AI_MAX_PROMPT_CHARS}
          value={guardrails}
          disabled={saving}
          onChange={(event) => setGuardrails(event.currentTarget.value)}
        />
      </div>

      <div className="field-group">
        <span id="profile-colour">Colour</span>
        <div className="swatches" role="radiogroup" aria-labelledby="profile-colour">
          {PROFILE_COLORS.map((swatch) => {
            const user = others.find((profile) => profile.color === swatch.value);
            return (
              <button
                key={swatch.value}
                type="button"
                role="radio"
                className="swatch"
                aria-checked={color === swatch.value}
                aria-label={user ? `${swatch.name} (used by ${user.name})` : swatch.name}
                data-used={user !== undefined}
                disabled={saving}
                style={{ background: swatch.value }}
                onClick={() => setColor(swatch.value)}
              />
            );
          })}
        </div>
      </div>

      <div className="field-group">
        <label htmlFor="profile-model">Model</label>
        <select
          id="profile-model"
          value={model}
          disabled={saving}
          onChange={(event) => setModel(event.currentTarget.value)}
        >
          <option value="">Provider default</option>
          {modelOptions.map((item) => (
            <option key={item} value={item}>{item}</option>
          ))}
        </select>
        {loadingModels ? (
          <p className="fine" role="status">Loading models from {providerName(provider)}…</p>
        ) : modelsProblem ? (
          <p className="fine">{modelsProblem}</p>
        ) : models ? (
          <p className="fine">Models from {providerName(provider)}.</p>
        ) : (
          <p className="fine">Model list comes from the provider once the key works.</p>
        )}
        {keySaved && (
          <button
            type="button"
            className="btn"
            disabled={loadingModels || saving}
            onClick={() => void onRefreshModels()}
          >{loadingModels ? "Loading models…" : "Refresh models"}</button>
        )}
      </div>

      <Notice>{problem}</Notice>

      {confirming && draft.id ? (
        <div className="confirm-box" role="group" aria-label={`Delete ${draft.title}?`}>
          <p role="alert">Delete {draft.title}? You can create it again later.</p>
          <div className="pair">
            <button type="button" className="btn danger" disabled={saving} onClick={() => void confirmDelete()}>
              Delete profile
            </button>
            <button type="button" className="btn" disabled={saving} onClick={() => setConfirming(false)}>
              Keep it
            </button>
          </div>
        </div>
      ) : (
        <>
          <div className={draft.id ? "pair" : "single-action"}>
            <button type="button" className="btn go" disabled={saving} onClick={() => void submit()}>
              Save
            </button>
            {draft.id && (
              <button
                type="button"
                className="btn"
                disabled={saving || !canDelete}
                onClick={() => setConfirming(true)}
              >Delete</button>
            )}
          </div>
          {draft.id && !canDelete && <p className="fine">Keep at least one profile.</p>}
        </>
      )}
    </main>
  );
}
