import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useAction, type Download } from "./actions";
import {
  activateModel, checkHfModel, compareCancel, compareRecord, compareRun, deleteModel, keepScreenOn, refreshCatalog,
  systemStatus, toApiError, ttsCompareCancel, ttsComparePlay, ttsCompareRun, ttsCompareStop, openSettings,
  type CompareRow, type CompareRun, type HfPreview, type HfProblem, type ModelKind, type ModelView,
  type SystemStatus, type TtsCompareRow, type TtsCompareRun,
} from "./api";
import {
  COMPARE_VOICES, deleteText, engineName, errorText, formatBytes, HF_PRIVACY, hfProblemText, isUserModel, KINDS,
  languageName, languageNames,
  MEASURE_HINT, memoryText, memoryWarning, modelInfo, ramText, UNKNOWN,
  MODEL_CATALOG_TITLE, MODEL_HF_TITLE, MODEL_TAB_ADD, NO_SAMPLE, SAMPLE_GONE, SAMPLE_PROBLEM, VOICE_SLOW, voiceSpeed,
} from "./copy";
import { memoryNeed, spaceNeeded, type Setup } from "./setup";
import { BackButton, DownloadProgress, DownloadResult, Notice, Title } from "./ui";
import { ReadingSettings, SpeakerPicker, usePreview, useTtsSettings } from "./Voices";

interface Props {
  setup: Setup;
  download: Download;
  refresh: () => Promise<void>;
}

const TABS = [["mine", "My models"], ["add", MODEL_TAB_ADD], ["compare", "Compare"]] as const;
/** The same limit as COMPARE_MAX_SECONDS in SystemPlugin.kt. */
const COMPARE_MAX_MS = 15_000;
const RESOURCES_POLL_MS = 3_000;
type Tab = (typeof TABS)[number][0];

export function Models({ setup, download, refresh, onBack, initialKind = "stt" }: Props & {
  onBack: () => void; initialKind?: ModelKind;
}) {
  const status = useLiveStatus(setup.status);
  const [kind, setKind] = useState(initialKind);
  const models = setup.models.filter((model) => model.kind === kind);
  const [tab, setTab] = useState<Tab>(() => models.some((model) => model.state !== "notDownloaded") ? "mine" : "add");
  const [language, setLanguage] = useState<string | null>(null);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [checking, setChecking] = useState(false);
  const catalog = models.filter((model) => model.inCatalog);
  const mine = models.filter((model) => model.state !== "notDownloaded");
  const codes = [...new Set(catalog.flatMap((model) => model.languages))];
  const shown = tab === "mine" ? mine
    : language === null ? catalog : catalog.filter((model) => model.languages.includes(language));

  // The tab stays: switching to an empty kind must not contact GitHub by itself.
  function show(next: ModelKind) {
    setKind(next);
    setLanguage(null);
  }

  async function check() {
    setChecking(true);
    try {
      await refreshCatalog();
      setRefreshFailed(false);
      await refresh();
    } catch (reason: unknown) {
      console.error(reason);
      setRefreshFailed(true);
    }
    setChecking(false);
  }

  // Only opening Add a model contacts GitHub; nothing is fetched in the background.
  useEffect(() => {
    if (tab === "add") void check();
  }, [tab]);

  return (
    <main className="page">
      <header className="top"><BackButton onClick={onBack} /></header>
      <Title>Speech models</Title>
      <div className="segmented" role="group" aria-label="Kind of model">
        {(["stt", "tts"] as const).map((id) => (
          <button key={id} type="button" aria-pressed={kind === id} onClick={() => show(id)}>{KINDS[id].label}</button>
        ))}
      </div>
      <p className="lead">{KINDS[kind].lead}</p>
      <ResourcePanel status={status} storageBytes={setup.storageBytes} />
      <div className="chips" role="tablist" aria-label="Models">
        {TABS.map(([id, label]) => (
          <button key={id} type="button" role="tab" className="chip" aria-selected={tab === id}
            onClick={() => setTab(id)}>{label}</button>
        ))}
      </div>
      {tab === "add" && (
        <>
          <section className="section" aria-labelledby="catalog-title">
            <h2 id="catalog-title">{MODEL_CATALOG_TITLE}</h2>
            <p className="fine">
              Opening the catalog contacts GitHub to check for new models. GitHub sees your IP address, as with any website.{" "}
              <button type="button" className="chip" disabled={checking} onClick={() => void check()}>Refresh</button>
            </p>
            {refreshFailed && <p role="status" className="fine">Couldn’t refresh. This is the last list we got.</p>}
            {codes.length > 1 && (
              <div className="chips" role="group" aria-label="Language">
                {[null, ...codes].map((code) => (
                  <button key={code ?? ""} type="button" className="chip" aria-pressed={language === code}
                    onClick={() => setLanguage(code)}>{code === null ? "All languages" : languageName(code)}</button>
                ))}
              </div>
            )}
            <div className="cards">
              {shown.map((model) => (
                <ModelCard key={model.id} model={model} setup={setup} download={download} refresh={refresh}
                  ramAvailableBytes={status.ramAvailableBytes} />
              ))}
            </div>
          </section>
          <section className="section" aria-labelledby="hf-title">
            <h2 id="hf-title">{MODEL_HF_TITLE}</h2>
            <AddFromHuggingFace kind={kind} setup={setup} download={download} refresh={refresh}
              ramAvailableBytes={status.ramAvailableBytes} />
          </section>
        </>
      )}
      {tab === "mine" && mine.length === 0 && <p>{KINDS[kind].none}</p>}
      {tab === "mine" && kind === "tts" && mine.length > 0 && (
        <MyVoices voices={mine} setup={setup} download={download} refresh={refresh}
          ramAvailableBytes={status.ramAvailableBytes} />
      )}
      {tab === "mine" && kind === "stt" && (
        <div className="cards">
          {mine.map((model) => (
            <ModelCard key={model.id} model={model} setup={setup} download={download} refresh={refresh}
              ramAvailableBytes={status.ramAvailableBytes} />
          ))}
        </div>
      )}
      {tab === "compare" && kind === "stt" && <Compare setup={setup} models={mine} refresh={refresh} />}
      {tab === "compare" && kind === "tts" && <CompareVoices setup={setup} voices={mine} refresh={refresh} />}
    </main>
  );
}

/** Its own component, so that a preview ends when another tab or kind is shown. */
function MyVoices({ voices, ramAvailableBytes, ...props }: Props & { voices: ModelView[]; ramAvailableBytes: number | null }) {
  const { settings, change } = useTtsSettings();
  const preview = usePreview();
  return (
    <>
      {settings && <ReadingSettings settings={settings} change={change} />}
      <div className="cards">
        {voices.map((voice) => (
          <ModelCard key={voice.id} model={voice} ramAvailableBytes={ramAvailableBytes} {...props}>
            {settings && (
              <SpeakerPicker model={voice} settings={settings} change={change} preview={preview} refresh={props.refresh} />
            )}
          </ModelCard>
        ))}
      </div>
    </>
  );
}

/** The status, asked again every 3 s while the screen is open; a slow answer skips ticks. */
function useLiveStatus(initial: SystemStatus): SystemStatus {
  const [status, setStatus] = useState(initial);
  useEffect(() => {
    let open = true;
    let asking = false;
    const timer = window.setInterval(() => {
      if (asking) return;
      asking = true;
      systemStatus()
        .then((next) => { if (open) setStatus(next); })
        .catch((reason: unknown) => console.error(reason))
        .finally(() => { asking = false; });
    }, RESOURCES_POLL_MS);
    return () => {
      open = false;
      window.clearInterval(timer);
    };
  }, []);
  return status;
}

function ResourcePanel({ status, storageBytes }: { status: SystemStatus; storageBytes: number }) {
  const memory = status.ramTotalBytes === null || status.ramAvailableBytes === null
    ? UNKNOWN : `${formatBytes(status.ramAvailableBytes)} free`;
  const app = status.appRamBytes === null ? UNKNOWN : formatBytes(status.appRamBytes);
  const disk = formatBytes(storageBytes);
  return (
    <details className="resource-strip" role="group" aria-label="Phone resources">
      <summary><span><b>Memory</b> {memory} · <b>App</b> {app} · <b>Disk</b> {disk} used</span></summary>
      <div className="resource-bars">
        <div><label htmlFor="ram-meter">Memory</label><span>{ramText(status.ramAvailableBytes, status.ramTotalBytes)}</span>
          {status.ramTotalBytes !== null && status.ramAvailableBytes !== null
            && <meter id="ram-meter" min="0" max={status.ramTotalBytes} value={status.ramAvailableBytes} />}</div>
        <div><label htmlFor="app-meter">Wispr Free uses</label><span>{app}</span>
          {status.ramTotalBytes !== null && status.appRamBytes !== null
            && <meter id="app-meter" min="0" max={status.ramTotalBytes} value={status.appRamBytes} />}</div>
        <div><label htmlFor="disk-meter">Storage</label><span>{disk} used · {status.freeBytes === null ? UNKNOWN : `${formatBytes(status.freeBytes)} free on the phone`}</span>
          {status.freeBytes !== null && <meter id="disk-meter" min="0" max={status.freeBytes + storageBytes || 1} value={storageBytes} />}</div>
      </div>
    </details>
  );
}

type HfState =
  | { phase: "idle" }
  | { phase: "checking" }
  | { phase: "preview"; preview: HfPreview }
  | { phase: "refused"; problem: HfProblem }
  | { phase: "problem"; text: string };

/** Hugging Face is contacted only when the user taps Check. */
function AddFromHuggingFace({ kind, setup, download, refresh, ramAvailableBytes }: Props & {
  kind: ModelKind; ramAvailableBytes: number | null;
}) {
  const { hfHelp, search: { label, target, error } } = KINDS[kind];
  const search = useAction(refresh);
  const [link, setLink] = useState("");
  const [state, setState] = useState<HfState>({ phase: "idle" });
  // Once downloaded, the model shows in My models like any other.
  const installed = state.phase === "preview"
    && setup.models.some((model) => model.id === state.preview.model.id && model.state !== "notDownloaded");

  async function check(event: FormEvent) {
    event.preventDefault();
    setState({ phase: "checking" });
    try {
      const answer = await checkHfModel(link.trim());
      setState("preview" in answer ? { phase: "preview", preview: answer.preview }
        : { phase: "refused", problem: answer.problem });
    } catch (reason: unknown) {
      console.error(reason);
      setState({ phase: "problem", text: errorText(toApiError(reason)) });
    }
  }

  return (
    <>
      <form aria-label="Add from Hugging Face" onSubmit={(event) => void check(event)}>
        <p className="fine">{hfHelp}</p>
        <button type="button" className="btn" disabled={search.busy}
          onClick={() => void search.run(() => openSettings(target), () => error)}>{label}</button>
        <div className="field-group">
          <label htmlFor="hf-link">Hugging Face link</label>
          <input id="hf-link" type="text" inputMode="url" autoCapitalize="none" spellCheck={false} value={link}
            placeholder="https://huggingface.co/owner/model" onChange={(event) => setLink(event.target.value)} />
          <p className="fine">{HF_PRIVACY}</p>
        </div>
        <button type="submit" className="btn go" disabled={state.phase === "checking" || link.trim() === ""}>Check</button>
        {state.phase === "checking" && <p role="status">Checking the link…</p>}
        {state.phase === "refused" && <p role="status" className="fine">{hfProblemText(state.problem, kind)}</p>}
        {state.phase === "problem" && <p role="status" className="fine">{state.text}</p>}
      </form>
      <Notice>{search.problem}</Notice>
      {state.phase === "preview" && !installed && (
        <div className="cards">
          <ModelCard model={state.preview.model} setup={setup} download={download} refresh={refresh}
            ramAvailableBytes={ramAvailableBytes} defaultOpen>
            {state.preview.kind !== kind && <p className="fine">{KINDS[state.preview.kind].elsewhere}</p>}
            <dl className="facts">
              <div><dt>From</dt><dd>{state.preview.repo}</dd></div>
              <div><dt>Engine</dt><dd>{engineName(state.preview.engine)}</dd></div>
              <div>
                <dt>Files</dt>
                <dd>
                  <ul>
                    {state.preview.files.map((file) => (
                      <li key={file.name}><span>{file.name}</span> · {formatBytes(file.sizeBytes)}</li>
                    ))}
                  </ul>
                </dd>
              </div>
            </dl>
          </ModelCard>
        </div>
      )}
    </>
  );
}

function ModelCard({ model, setup, download, refresh, ramAvailableBytes, children, defaultOpen = false }: Props & {
  model: ModelView; ramAvailableBytes: number | null; children?: ReactNode; defaultOpen?: boolean;
}) {
  const { name, exactName, description } = modelInfo(model);
  const need = memoryNeed(model, ramAvailableBytes);
  const action = useAction(refresh);
  const [confirming, setConfirming] = useState(false);
  const [expanded, setExpanded] = useState(model.state === "active" || defaultOpen);
  const heading = useRef<HTMLHeadingElement>(null);
  const running = download.running?.id === model.id ? download.running : null;
  const downloaded = model.state === "ready" || model.state === "active";
  const speed = model.kind === "tts" ? voiceSpeed(model.measuredMs, model.measuredAudioMs) : null;
  const titleId = `model-${model.id}`;

  // The tapped button is about to disappear; without this the focus would jump to the page's top.
  const fromButton = (next: () => void) => () => {
    heading.current?.focus({ preventScroll: true });
    next();
  };

  function remove() {
    setConfirming(false);
    void action.run(() => deleteModel(model.id));
  }

  useEffect(() => {
    if (model.state === "active") setExpanded(true);
  }, [model.state]);

  const forcedOpen = running !== null || confirming;
  const rowLine = running ? `${Math.floor((running.doneBytes / Math.max(running.totalBytes, 1)) * 100)}% downloaded`
    : `${formatBytes(model.sizeBytes)} · about ${memoryText(need)}`;

  return (
    <article className="card" aria-labelledby={titleId} data-active={model.state === "active"}>
      <details className="model-row" open={expanded || forcedOpen} onToggle={(event) => {
        setExpanded(event.currentTarget.open);
      }}>
        {/* A row can't be closed while its download or delete confirmation shows. */}
        <summary onClick={(event) => { if (forcedOpen) event.preventDefault(); }}>
          <span className="row-head"><h2 id={titleId} ref={heading} tabIndex={-1}>{name}</h2>
            {model.state === "active" && <span className="badge on">In use</span>}
            {model.state === "ready" && <span className="badge">On your phone</span>}</span>
          <span className="row-line">{rowLine}</span>
        </summary>
        <p className="badges">
          {model.recommended && <span className="badge best">Best for your phone</span>}
          {model.status === "testing" && <span className="badge testing">Testing</span>}
          {isUserModel(model) && <span className="badge">Added by you</span>}
          {speed && <span className="badge">{speed.text}</span>}
        </p>
        <p className="exact">{exactName}</p>
      <p>{description}</p>
      <dl className="facts">
        <div><dt>Download</dt><dd>{formatBytes(model.sizeBytes)}</dd></div>
        <div><dt>Disk</dt><dd>{formatBytes(spaceNeeded(model))}</dd></div>
        <div><dt>Memory</dt><dd>{memoryText(need)}</dd></div>
        <div><dt>Language</dt><dd>{languageNames(model)}</dd></div>
        <div><dt>License</dt><dd>{model.license}</dd></div>
      </dl>
      {children}
      {!need.measured && downloaded && <p className="fine">{MEASURE_HINT[model.kind]}</p>}
      {need.warn && ramAvailableBytes !== null && <p className="fine">{memoryWarning(ramAvailableBytes, need)}</p>}
      {model.kind === "stt" && model.measuredMs !== undefined && <p className="fine">{seconds(model.measuredMs)} on your phone</p>}
      {model.measuredTtfaMs !== undefined && <p className="fine">Starts speaking after {seconds(model.measuredTtfaMs)} on your phone</p>}

      {running && <DownloadProgress running={running} name={name} onCancel={() => void download.cancel()} />}
      <DownloadResult download={download} setup={setup} model={model} />
      <Notice>{action.problem}</Notice>

      {model.state === "notDownloaded" && !running && (
        <button type="button" className="btn go" aria-label={`Download ${name}`} disabled={download.running !== null}
          onClick={fromButton(() => void download.start(model, setup.status.freeBytes))}>Download</button>
      )}
      {model.state === "ready" && !confirming && (
        <div className="pair">
          <button type="button" className="btn go" aria-describedby={titleId} disabled={action.busy}
            onClick={fromButton(() => void action.run(() => activateModel(model.id)))}>Use this one</button>
          <button type="button" className="btn" aria-describedby={titleId} disabled={action.busy}
            onClick={fromButton(() => setConfirming(true))}>Delete</button>
        </div>
      )}
      {model.state === "active" && !confirming && (
        <button type="button" className="btn" aria-describedby={titleId} disabled={action.busy}
          onClick={fromButton(() => setConfirming(true))}>Delete</button>
      )}
      {downloaded && confirming && (
        <div className="confirm-box" role="group" aria-label={`Delete ${name}?`}>
          <p role="alert">
            {deleteText(model)}
          </p>
          <div className="pair">
            <button type="button" className="btn danger" onClick={fromButton(remove)}>Delete model</button>
            <button type="button" className="btn" onClick={fromButton(() => setConfirming(false))}>Keep it</button>
          </div>
        </div>
      )}
      </details>
    </article>
  );
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`;

/**
 * One comparison at a time owns the screen lock and may show its results. Leaving the screen gives
 * the lock back at once: by the time the run answers, a comparison on another screen may hold it.
 */
function useRunOwner(onLeave: () => void = () => undefined) {
  const owner = useRef<symbol | null>(null);
  useEffect(() => () => {
    if (owner.current === null) return;
    owner.current = null;
    onLeave();
    void keepScreenOn(false).catch(console.error);
  }, []);

  return {
    /** The answer says whether this run is still the one to show. */
    async start(): Promise<() => boolean> {
      const mine = Symbol("run");
      owner.current = mine;
      // Models take a while each; Android may freeze the app once the screen goes off.
      await keepScreenOn(true).catch(console.error);
      return () => owner.current === mine;
    },
    async finish(): Promise<void> {
      owner.current = null;
      await keepScreenOn(false).catch(console.error);
    },
  };
}

type Phase = "idle" | "recording" | "running";

/** The phone has one recording. The latest to claim it, on whichever Compare screen. */
let latestRecording: symbol | null = null;

/** Records one sentence and runs it through every downloaded model, one helper process each. */
function Compare({ setup, models, refresh }: { setup: Setup; models: ModelView[]; refresh: () => Promise<void> }) {
  const [phase, setPhase] = useState<Phase>("idle");
  const [result, setResult] = useState<CompareRun | null>(null);
  const [problem, setProblem] = useState(false);
  const action = useAction(refresh);
  const timer = useRef<number | undefined>(undefined);
  /** Claimed before the microphone opens, and held until the comparison takes the recording. */
  const recording = useRef<symbol | null>(null);
  const owner = useRunOwner();
  const microphone = setup.status.microphone === "granted";

  // Leaving the tab drops a recording, also one that is about to start.
  useEffect(() => () => {
    window.clearTimeout(timer.current);
    if (recording.current === null) return;
    recording.current = null;
    void compareCancel().catch(console.error);
  }, []);

  async function record() {
    if (recording.current !== null) return;
    const mine = Symbol("recording");
    recording.current = mine;
    latestRecording = mine;
    setProblem(false);
    setResult(null);
    try {
      await compareRecord();
    } catch (reason: unknown) {
      console.error(reason);
      if (recording.current !== mine) return;
      recording.current = null;
      setProblem(true);
      return;
    }
    if (recording.current !== mine) {
      // Left meanwhile. The cancel sent then may have reached the phone before the recording did,
      // so send another, unless a newer recording replaced this one.
      if (latestRecording === mine) await compareCancel().catch(console.error);
      return;
    }
    setPhase("recording");
    timer.current = window.setTimeout(() => void run(), COMPARE_MAX_MS);
  }

  async function run() {
    window.clearTimeout(timer.current);
    const mine = recording.current;
    setPhase("running");
    const current = await owner.start();
    if (!current()) return;
    if (recording.current !== mine) {
      // Cancelled before the comparison took the recording.
      await owner.finish();
      return;
    }
    recording.current = null;
    try {
      const answer = await compareRun(models.map((model) => model.id));
      if (!current()) return;
      setResult(answer);
      await refresh();
    } catch (reason: unknown) {
      console.error(reason);
      if (current()) setProblem(true);
    }
    if (!current()) return;
    await owner.finish();
    setPhase("idle");
  }

  async function cancel() {
    window.clearTimeout(timer.current);
    const wasRecording = recording.current !== null;
    recording.current = null;
    try {
      await compareCancel();
    } catch (reason: unknown) {
      console.error(reason);
    }
    // A running comparison answers with the models it skipped.
    if (wasRecording) setPhase("idle");
  }

  return (
    <section aria-label="Compare on your phone">
      <p>Say one sentence. Every model on your phone transcribes the same recording, one after another. The recording is deleted afterwards.</p>
      {!microphone && <p className="fine">Allow the microphone first, in the app’s setup.</p>}
      {problem && <p role="status" className="fine">The comparison didn’t finish. Try again.</p>}
      {phase === "idle" && (
        <button type="button" className="btn go" disabled={models.length === 0 || !microphone}
          onClick={() => void record()}>{result === null ? "Record a sentence" : "Record again"}</button>
      )}
      {phase === "recording" && (
        <div className="pair">
          <button type="button" className="btn go" onClick={() => void run()}>Stop and compare</button>
          <button type="button" className="btn" onClick={() => void cancel()}>Cancel</button>
        </div>
      )}
      {phase === "running" && (
        <>
          <p role="status">Comparing {models.length} model{models.length === 1 ? "" : "s"}, one at a time…</p>
          <button type="button" className="btn" onClick={() => void cancel()}>Cancel</button>
        </>
      )}
      <Notice>{action.problem}</Notice>
      {result !== null && (
        <div className="cards">
          {result.rows.map((row) => (
            <CompareResult key={row.id} row={row} model={setup.models.find((model) => model.id === row.id)}
              busy={action.busy} onUse={() => void action.run(() => activateModel(row.id))} />
          ))}
        </div>
      )}
    </section>
  );
}

function CompareResult({ row, model, busy, onUse }: {
  row: CompareRow; model: ModelView | undefined; busy: boolean; onUse: () => void;
}) {
  const name = model ? modelInfo(model).name : row.id;
  const titleId = `compare-${row.id}`;
  return (
    <article className="card" aria-labelledby={titleId}>
      <h2 id={titleId}>{name}</h2>
      {row.outcome === "failed" && <p>This model failed.</p>}
      {row.outcome === "skipped" && <p>Cancelled.</p>}
      {row.outcome === "measured" && (
        <>
          <p>{row.text === "" ? "Heard nothing." : row.text}</p>
          <dl className="facts">
            <div><dt>Time</dt><dd>{seconds(row.transcribeMs)}</dd></div>
            {row.peakBytes !== null && <div><dt>Memory</dt><dd>{formatBytes(row.peakBytes)}</dd></div>}
          </dl>
          {model?.state === "active"
            ? <p className="badges"><span className="badge on">In use</span></p>
            : <button type="button" className="btn go" aria-describedby={titleId} disabled={busy} onClick={onUse}>Use this one</button>}
        </>
      )}
    </article>
  );
}

const withoutSamples = (run: TtsCompareRun, gone: (id: string) => boolean = () => true): TtsCompareRun => ({
  rows: run.rows.map((row) => (row.outcome === "measured" && gone(row.id) ? { ...row, hasSample: false } : row)),
});

/** Every downloaded voice speaks a fixed text, one helper process each; then the user listens. */
function CompareVoices({ setup, voices, refresh }: { setup: Setup; voices: ModelView[]; refresh: () => Promise<void> }) {
  const [running, setRunning] = useState(false);
  const [result, setResult] = useState<TtsCompareRun | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [playing, setPlaying] = useState<string | null>(null);
  const action = useAction(refresh);
  const owner = useRunOwner(() => void ttsCompareCancel().catch(console.error));
  /** Cancelled, or the app was left, since the run began: the phone keeps no samples of it. */
  const wiped = useRef(false);
  const playback = useRef(0);

  function forgetSamples(gone: (id: string) => boolean = () => true) {
    playback.current++;
    setPlaying(null);
    setResult((now) => now && withoutSamples(now, gone));
  }

  // Leaving the screen wipes the samples; so does Android when the app is left.
  useEffect(() => {
    const onHide = () => {
      if (!document.hidden) return;
      wiped.current = true;
      forgetSamples();
      // Android wipes them by itself, but a run still on its way there must not start.
      void ttsCompareStop().catch(console.error);
    };
    document.addEventListener("visibilitychange", onHide);
    return () => {
      document.removeEventListener("visibilitychange", onHide);
      void ttsCompareStop().catch(console.error);
    };
  }, []);

  async function run() {
    wiped.current = false;
    playback.current++; // the run silences a sample that plays; its answer no longer counts
    setPlaying(null);
    setProblem(null);
    setResult(null);
    setRunning(true);
    const current = await owner.start();
    if (!current()) return;
    try {
      // Nothing to start for once it was cancelled or the app was left.
      if (!wiped.current && !document.hidden) {
        const answer = await ttsCompareRun(voices.map((voice) => voice.id));
        if (!current()) return;
        setResult(wiped.current ? withoutSamples(answer) : answer);
        await refresh();
      }
    } catch (reason: unknown) {
      console.error(reason);
      if (current()) setProblem("The comparison didn’t finish. Try again.");
    }
    if (!current()) return;
    await owner.finish();
    setRunning(false);
  }

  function cancel() {
    wiped.current = true;
    forgetSamples();
    // The run then answers with the voices it skipped.
    void ttsCompareCancel().catch(console.error);
  }

  async function play(id: string) {
    const mine = ++playback.current;
    setProblem(null);
    setPlaying(id);
    try {
      const played = await ttsComparePlay(id);
      if (!played && mine === playback.current) {
        forgetSamples((gone) => gone === id);
        setProblem(SAMPLE_GONE);
        return;
      }
    } catch (reason: unknown) {
      console.error(reason);
      if (mine === playback.current) setProblem(SAMPLE_PROBLEM);
    }
    // Another sample may have taken over meanwhile.
    if (mine === playback.current) setPlaying(null);
  }

  function stop() {
    playback.current++;
    setPlaying(null);
    void ttsCompareStop({ keep: true }).catch(console.error);
  }

  return (
    <section aria-label="Compare voices">
      <p>{COMPARE_VOICES}</p>
      {!running && (
        <button type="button" className="btn go" disabled={voices.length === 0}
          onClick={() => void run()}>{result === null ? "Run benchmark" : "Run again"}</button>
      )}
      {running && (
        <>
          <p role="status">Testing {voices.length} voice{voices.length === 1 ? "" : "s"}, one at a time…</p>
          <button type="button" className="btn" onClick={cancel}>Cancel</button>
        </>
      )}
      {problem && <p role="status" className="fine">{problem}</p>}
      <Notice>{action.problem}</Notice>
      {result !== null && (
        <div className="cards">
          {result.rows.map((row) => (
            <VoiceResult key={row.id} row={row} model={setup.models.find((model) => model.id === row.id)}
              playing={playing === row.id} onPlay={() => void play(row.id)} onStop={stop}
              busy={action.busy} onUse={() => void action.run(() => activateModel(row.id))} />
          ))}
        </div>
      )}
    </section>
  );
}

function VoiceResult({ row, model, playing, onPlay, onStop, busy, onUse }: {
  row: TtsCompareRow; model: ModelView | undefined; playing: boolean; onPlay: () => void; onStop: () => void;
  busy: boolean; onUse: () => void;
}) {
  const name = model ? modelInfo(model).name : row.id;
  const titleId = `voice-${row.id}`;
  const speed = row.outcome === "measured" ? voiceSpeed(row.synthMs, row.audioMs) : null;
  return (
    <article className="card" aria-labelledby={titleId}>
      <h2 id={titleId}>{name}</h2>
      {row.outcome === "failed" && <p>This voice failed.</p>}
      {row.outcome === "skipped" && <p>Cancelled.</p>}
      {row.outcome === "measured" && (
        <>
          <dl className="facts">
            <div><dt>Speed</dt><dd>{speed ? `${speed.rtf} — ${speed.text}` : UNKNOWN}</dd></div>
            <div><dt>First audio</dt><dd>{seconds(row.ttfaMs)}</dd></div>
            <div><dt>Load time</dt><dd>{seconds(row.loadMs)}</dd></div>
            {row.peakBytes !== null && <div><dt>Peak memory</dt><dd>{formatBytes(row.peakBytes)}</dd></div>}
          </dl>
          {speed?.slow && <p className="fine">{VOICE_SLOW}</p>}
          {row.hasSample
            ? <button type="button" className="btn" aria-describedby={titleId}
                onClick={playing ? onStop : onPlay}>{playing ? "Stop sample" : "Play sample"}</button>
            : <p className="fine">{NO_SAMPLE}</p>}
          {model?.state === "active"
            ? <p className="badges"><span className="badge on">In use</span></p>
            : <button type="button" className="btn go" aria-describedby={titleId} disabled={busy} onClick={onUse}>Use this one</button>}
        </>
      )}
    </article>
  );
}
