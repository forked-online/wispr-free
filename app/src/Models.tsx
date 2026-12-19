import { useRef, useState } from "react";
import { useAction, type Download } from "./actions";
import { activateModel, deleteModel, type ModelView } from "./api";
import { formatBytes, languageName, languageNames, modelInfo } from "./copy";
import type { Setup } from "./setup";
import { BackButton, DownloadProgress, DownloadResult, Notice, Title } from "./ui";

interface Props {
  setup: Setup;
  download: Download;
  refresh: () => Promise<void>;
}

export function Models({ setup, download, refresh, onBack }: Props & { onBack: () => void }) {
  const { freeBytes } = setup.status;
  const [language, setLanguage] = useState<string | null>(null);
  const codes = [...new Set(setup.models.flatMap((model) => model.languages))];
  const shown = language === null ? setup.models : setup.models.filter((model) => model.languages.includes(language));
  return (
    <main className="page">
      <header className="top"><BackButton onClick={onBack} /></header>
      <Title>Speech models</Title>
      <p className="lead">A speech model turns your voice into text, right on your phone. Keep one or several.</p>
      <p className="storage">
        <b>{formatBytes(setup.storageBytes)} used</b>
        {freeBytes !== null && <span>{formatBytes(freeBytes)} free on your phone</span>}
      </p>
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
          <ModelCard key={model.id} model={model} setup={setup} download={download} refresh={refresh} />
        ))}
      </div>
    </main>
  );
}

function ModelCard({ model, setup, download, refresh }: Props & { model: ModelView }) {
  const { name, exactName, description } = modelInfo(model);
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
      </p>
      <h2 id={titleId} ref={heading} tabIndex={-1}>{name}</h2>
      <p className="exact">{exactName}</p>
      <p>{description}</p>
      <dl className="facts">
        <div><dt>Size</dt><dd>{formatBytes(model.sizeBytes)}</dd></div>
        <div><dt>Language</dt><dd>{languageNames(model)}</dd></div>
        <div><dt>License</dt><dd>{model.license}</dd></div>
      </dl>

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
