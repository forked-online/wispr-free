import { useCallback, useRef, useState } from "react";
import { cancelDownload, downloadModel, keepScreenOn, onDownloadProgress, openSettings, requestMicrophone, toApiError, type ApiError, type ModelView } from "./api";
import { errorText, settingsErrorText } from "./copy";
import { spaceNeeded } from "./setup";

/** Runs one thing the user asked for, then checks the phone again. Failures become plain words. */
export function useAction(refresh: () => Promise<void>) {
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  async function run(action: () => Promise<unknown>, explain: (error: ApiError) => string = errorText) {
    setBusy(true);
    setProblem(null);
    try {
      await action();
    } catch (reason: unknown) {
      console.error(reason);
      setProblem(explain(toApiError(reason)));
    }
    await refresh();
    setBusy(false);
  }

  return {
    busy,
    problem,
    run,
    askForMicrophone: () => run(requestMicrophone),
    openAccessibility: () => run(() => openSettings("accessibility"), settingsErrorText),
    openAppInfo: () => run(() => openSettings("appInfo"), settingsErrorText),
    openBattery: () => run(() => openSettings("battery"), settingsErrorText),
  };
}

export type DownloadOutcome = "done" | "lowSpace" | "stopRequested" | ApiError["kind"];

export interface RunningDownload {
  id: string;
  doneBytes: number;
  totalBytes: number;
  cancelling: boolean;
}

// Android may freeze the app once the screen goes off. Failing to prevent that is no reason to
// stop the download.
async function setScreenOn(on: boolean) {
  try {
    await keepScreenOn(on);
  } catch (reason: unknown) {
    console.error(reason);
  }
}

/** Lives above the screens, so leaving the model list doesn't lose a running download. */
export function useDownload(refresh: () => Promise<void>) {
  const [running, setRunning] = useState<RunningDownload | null>(null);
  const [result, setResult] = useState<{ id: string; outcome: DownloadOutcome } | null>(null);
  // State only changes with the next render; the ref stops a fast second tap.
  const started = useRef(false);

  async function start(model: ModelView, freeBytes: number | null) {
    if (started.current) return;
    if (freeBytes !== null && freeBytes < spaceNeeded(model)) {
      setResult({ id: model.id, outcome: "lowSpace" });
      return;
    }
    started.current = true;
    setResult(null);
    setRunning({ id: model.id, doneBytes: 0, totalBytes: model.sizeBytes, cancelling: false });
    let outcome: DownloadOutcome = "done";
    let stopListening: (() => void) | undefined;
    try {
      await setScreenOn(true);
      stopListening = await onDownloadProgress(({ id, doneBytes, totalBytes }) =>
        setRunning((now) => (now?.id === id ? { ...now, doneBytes, totalBytes } : now)),
      );
      await downloadModel(model.id, model.inCatalog);
    } catch (reason: unknown) {
      const error = toApiError(reason);
      if (error.kind !== "cancelled") console.error(error);
      outcome = error.kind;
    } finally {
      stopListening?.();
      await setScreenOn(false);
      started.current = false;
    }
    // The model list comes first, so the result never appears next to an outdated card.
    await refresh();
    setRunning(null);
    setResult({ id: model.id, outcome });
  }

  async function cancel() {
    setRunning((now) => now && { ...now, cancelling: true });
    try {
      await cancelDownload();
    } catch (reason: unknown) {
      console.error(reason);
      setRunning((now) => now && { ...now, cancelling: false });
    }
  }

  /** For a download that started before the app was reloaded: we only know that it exists. */
  async function stopLeftover(id: string) {
    try {
      await cancelDownload();
      setResult({ id, outcome: "stopRequested" });
    } catch (reason: unknown) {
      setResult({ id, outcome: toApiError(reason).kind });
    }
  }

  const dismiss = useCallback(() => setResult(null), []);
  return { running, result, start, cancel, stopLeftover, dismiss };
}

export type Download = ReturnType<typeof useDownload>;
