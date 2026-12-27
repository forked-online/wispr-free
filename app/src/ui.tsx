import { useEffect, useRef, type ReactNode } from "react";
import type { Download, RunningDownload } from "./actions";
import type { ModelView } from "./api";
import { downloadText, formatBytes } from "./copy";
import { activeModel, type Setup } from "./setup";

const PATHS = {
  mic: "M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zm-4 6a7 7 0 0 0 14 0m-7 7v4",
  check: "m5 12 4 4L19 6",
  cross: "m6 6 12 12M18 6 6 18",
  back: "M20 12H5m6-7-7 7 7 7",
  alert: "M12 5v9m0 4.5v.1",
  cursor: "M9 4c2 0 3 1 3 3 0-2 1-3 3-3M9 20c2 0 3-1 3-3 0 2 1 3 3 3M12 7v10",
};

export function Icon({ name }: { name: keyof typeof PATHS }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
      <path d={PATHS[name]} />
    </svg>
  );
}

/** The screen's heading. It takes the focus, so a screen reader says where the user is now. */
export function Title({ children }: { children: ReactNode }) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
    document.documentElement.scrollTop = 0;
  }, []);
  return <h1 ref={heading} tabIndex={-1}>{children}</h1>;
}

export function BackButton({ onClick }: { onClick: () => void }) {
  return <button type="button" className="back" aria-label="Back" onClick={onClick}><Icon name="back" /></button>;
}

/** The box always exists and only its text changes; screen readers miss boxes that appear with their text. */
export function Notice({ children }: { children: ReactNode }) {
  return <div role="status" className="notice">{children}</div>;
}

export function HowTo() {
  return (
    <ol className="howto">
      <li><span className="glyph field"><Icon name="cursor" /></span><p>Tap the text box you want to write in.</p></li>
      <li><span className="glyph bubble"><Icon name="mic" /></span><p>Tap the round button and speak.</p></li>
      <li><span className="glyph confirm"><Icon name="check" /></span><p>Tap the check mark. Your words appear in the box.</p></li>
    </ol>
  );
}

export function DownloadProgress({ running, name, onCancel }: { running: RunningDownload; name: string; onCancel: () => void }) {
  const finishing = running.doneBytes >= running.totalBytes;
  return (
    <div className="downloading">
      <progress aria-label={`Downloading ${name}`} value={running.doneBytes} max={running.totalBytes} />
      <p className="fine">
        {finishing ? "Almost done…" : `${formatBytes(running.doneBytes)} of ${formatBytes(running.totalBytes)}`}
      </p>
      <button type="button" className="btn" onClick={onCancel}>{running.cancelling ? "Stopping…" : "Cancel download"}</button>
    </div>
  );
}

export function DownloadResult({ download, setup, model }: { download: Download; setup: Setup; model: ModelView }) {
  const outcome = download.result?.id === model.id ? download.result.outcome : null;
  return (
    <>
      <Notice>{outcome && downloadText(outcome, model, activeModel(setup.models, model.kind), setup.status.freeBytes)}</Notice>
      {outcome === "busy" && (
        <button type="button" className="btn" onClick={() => void download.stopLeftover(model.id)}>Stop that download</button>
      )}
    </>
  );
}
