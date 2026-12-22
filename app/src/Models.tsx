import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";
import { useAction, type Download } from "./actions";
import {
  activateModel, checkHfModel, compareCancel, compareRecord, compareRun, deleteModel, keepScreenOn, refreshCatalog,
  systemStatus, toApiError, type CompareRow, type CompareRun, type HfPreview, type ModelView, type SystemStatus,
} from "./api";
import {
  engineName, errorText, formatBytes, HF_PRIVACY, hfProblemText, isUserModel, languageName, languageNames,
  MEASURE_HINT, memoryText, memoryWarning, modelInfo, ramText, UNKNOWN,
} from "./copy";
import { memoryNeed, spaceNeeded, type Setup } from "./setup";
import { BackButton, DownloadProgress, DownloadResult, Notice, Title } from "./ui";

interface Props {
  setup: Setup;
  download: Download;
  refresh: () => Promise<void>;
}

const TABS = [["mine", "My models"], ["catalog", "Catalog"], ["compare", "Compare"]] as const;
/** The same limit as COMPARE_MAX_SECONDS in SystemPlugin.kt. */
const COMPARE_MAX_MS = 15_000;
const RESOURCES_POLL_MS = 3_000;
type Tab = (typeof TABS)[number][0];

export function Models({ setup, download, refresh, onBack }: Props & { onBack: () => void }) {
  const status = useLiveStatus(setup.status);
  const [tab, setTab] = useState<Tab>("catalog");
  const [language, setLanguage] = useState<string | null>(null);
  const [refreshFailed, setRefreshFailed] = useState(false);
  const [checking, setChecking] = useState(false);
  const catalog = setup.models.filter((model) => model.inCatalog);
  const mine = setup.models.filter((model) => model.state !== "notDownloaded");
  const codes = [...new Set(catalog.flatMap((model) => model.languages))];
  const shown = tab === "mine" ? mine
    : language === null ? catalog : catalog.filter((model) => model.languages.includes(language));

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

  // Only opening the Catalog contacts GitHub; nothing is fetched in the background.
  useEffect(() => {
    if (tab === "catalog") void check();
  }, [tab]);

  return (
    <main className="page">
      <header className="top"><BackButton onClick={onBack} /></header>
      <Title>Speech models</Title>
      <p className="lead">A speech model turns your voice into text, right on your phone. Keep one or several.</p>
      <ResourcePanel status={status} storageBytes={setup.storageBytes} />
      <div className="chips" role="tablist" aria-label="Models">
        {TABS.map(([id, label]) => (
          <button key={id} type="button" role="tab" className="chip" aria-selected={tab === id}
            onClick={() => setTab(id)}>{label}</button>
        ))}
      </div>
      {tab === "catalog" && (
        <>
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
        </>
      )}
      {tab === "mine" && (
        <AddFromHuggingFace setup={setup} download={download} refresh={refresh}
          ramAvailableBytes={status.ramAvailableBytes} />
      )}
      {tab === "mine" && mine.length === 0 && <p>No models on your phone yet. Get one from the Catalog.</p>}
      {tab === "compare" ? <Compare setup={setup} models={mine} refresh={refresh} /> : (
        <div className="cards">
          {shown.map((model) => (
            <ModelCard key={model.id} model={model} setup={setup} download={download} refresh={refresh}
              ramAvailableBytes={status.ramAvailableBytes} />
          ))}
        </div>
      )}
    </main>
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
  return (
    <section className="storage" aria-label="Phone resources">
      <dl className="facts">
        <div><dt>Memory</dt><dd>{ramText(status.ramAvailableBytes, status.ramTotalBytes)}</dd></div>
        <div><dt>Wispr Free uses</dt><dd>{status.appRamBytes === null ? UNKNOWN : formatBytes(status.appRamBytes)}</dd></div>
        <div>
          <dt>Storage</dt>
          <dd>
            <b>{formatBytes(storageBytes)} used</b>
            {status.freeBytes !== null && <span> · {formatBytes(status.freeBytes)} free on your phone</span>}
          </dd>
        </div>
      </dl>
    </section>
  );
}

type HfState =
  | { phase: "idle" }
  | { phase: "checking" }
  | { phase: "preview"; preview: HfPreview }
  | { phase: "problem"; text: string };

/** Hugging Face is contacted only when the user taps Check. */
function AddFromHuggingFace({ setup, download, refresh, ramAvailableBytes }: Props & { ramAvailableBytes: number | null }) {
  const [open, setOpen] = useState(false);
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
        : { phase: "problem", text: hfProblemText(answer.problem) });
    } catch (reason: unknown) {
      console.error(reason);
      setState({ phase: "problem", text: errorText(toApiError(reason)) });
    }
  }

  if (!open) {
    return <button type="button" className="btn" onClick={() => setOpen(true)}>Add from Hugging Face</button>;
  }
  return (
    <>
      <form aria-label="Add from Hugging Face" onSubmit={(event) => void check(event)}>
        <div className="field-group">
          <label htmlFor="hf-link">Hugging Face link</label>
          <input id="hf-link" type="text" inputMode="url" autoCapitalize="none" spellCheck={false} value={link}
            placeholder="https://huggingface.co/owner/model" onChange={(event) => setLink(event.target.value)} />
          <p className="fine">{HF_PRIVACY}</p>
        </div>
        <button type="submit" className="btn go" disabled={state.phase === "checking" || link.trim() === ""}>Check</button>
        {state.phase === "checking" && <p role="status">Checking the link…</p>}
        {state.phase === "problem" && <p role="status" className="fine">{state.text}</p>}
      </form>
      {state.phase === "preview" && !installed && (
        <div className="cards">
          <ModelCard model={state.preview.model} setup={setup} download={download} refresh={refresh}
            ramAvailableBytes={ramAvailableBytes}>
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

function ModelCard({ model, setup, download, refresh, ramAvailableBytes, children }: Props & {
  model: ModelView; ramAvailableBytes: number | null; children?: ReactNode;
}) {
  const { name, exactName, description } = modelInfo(model);
  const need = memoryNeed(model, ramAvailableBytes);
  const action = useAction(refresh);
  const [confirming, setConfirming] = useState(false);
  const heading = useRef<HTMLHeadingElement>(null);
  const running = download.running?.id === model.id ? download.running : null;
  const downloaded = model.state === "ready" || model.state === "active";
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

  return (
    <article className="card" aria-labelledby={titleId} data-active={model.state === "active"}>
      <p className="badges">
        {model.state === "active" && <span className="badge on">In use</span>}
        {model.state === "ready" && <span className="badge">On your phone</span>}
        {model.recommended && <span className="badge best">Best for your phone</span>}
        {model.status === "testing" && <span className="badge testing">Testing</span>}
        {isUserModel(model) && <span className="badge">Added by you</span>}
      </p>
      <h2 id={titleId} ref={heading} tabIndex={-1}>{name}</h2>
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
      {!need.measured && downloaded && <p className="fine">{MEASURE_HINT}</p>}
      {need.warn && ramAvailableBytes !== null && <p className="fine">{memoryWarning(ramAvailableBytes, need)}</p>}
      {model.measuredMs !== undefined && <p className="fine">{seconds(model.measuredMs)} on your phone</p>}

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
            {model.state === "active"
              ? `Deleting ${name} stops dictation until you choose another model. It frees ${formatBytes(model.sizeBytes)}. You can download it again later.`
              : `Deleting ${name} frees ${formatBytes(model.sizeBytes)}. You can download it again later.`}
          </p>
          <div className="pair">
            <button type="button" className="btn danger" onClick={fromButton(remove)}>Delete model</button>
            <button type="button" className="btn" onClick={fromButton(() => setConfirming(false))}>Keep it</button>
          </div>
        </div>
      )}
    </article>
  );
}

const seconds = (ms: number) => `${(ms / 1000).toFixed(1)} s`;

type Phase = "idle" | "recording" | "running";

/** Records one sentence and runs it through every downloaded model, one helper process each. */
function Compare({ setup, models, refresh }: { setup: Setup; models: ModelView[]; refresh: () => Promise<void> }) {
  const [phase, setPhase] = useState<Phase>("idle");
  const [result, setResult] = useState<CompareRun | null>(null);
  const [problem, setProblem] = useState(false);
  const action = useAction(refresh);
  const timer = useRef<number | undefined>(undefined);
  const recording = useRef(false);
  const microphone = setup.status.microphone === "granted";

  // Leaving the tab mid-recording drops the recording.
  useEffect(() => () => {
    window.clearTimeout(timer.current);
    if (recording.current) void compareCancel().catch(console.error);
  }, []);

  async function record() {
    setProblem(false);
    setResult(null);
    try {
      await compareRecord();
    } catch (reason: unknown) {
      console.error(reason);
      setProblem(true);
      return;
    }
    recording.current = true;
    setPhase("recording");
    timer.current = window.setTimeout(() => void run(), COMPARE_MAX_MS);
  }

  async function run() {
    window.clearTimeout(timer.current);
    recording.current = false;
    setPhase("running");
    // Models take a while each; Android may freeze the app once the screen goes off.
    await keepScreenOn(true).catch(console.error);
    try {
      setResult(await compareRun(models.map((model) => model.id)));
      await refresh();
    } catch (reason: unknown) {
      console.error(reason);
      setProblem(true);
    }
    await keepScreenOn(false).catch(console.error);
    setPhase("idle");
  }

  async function cancel() {
    window.clearTimeout(timer.current);
    const wasRecording = recording.current;
    recording.current = false;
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
