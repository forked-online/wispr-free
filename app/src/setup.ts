import { useCallback, useEffect, useRef, useState } from "react";
import { listModels, storageUsed, systemStatus, toApiError, type ApiError, type ModelKind, type ModelView, type SystemStatus } from "./api";

export const CONSENT_KEY = "accessibility-consent";

export type Step = "welcome" | "consent" | "service" | "microphone" | "model" | "battery" | "try";

export interface Setup {
  status: SystemStatus;
  models: ModelView[];
  storageBytes: number;
}

export const hasConsent = (): boolean => localStorage.getItem(CONSENT_KEY) !== null;
/** One speech-to-text model and one voice can be active at the same time. */
export const activeModel = (models: ModelView[], kind: ModelKind = "stt"): ModelView | undefined =>
  models.find((model) => model.kind === kind && model.state === "active");

/** These phones stop background apps on their own, so they get extra steps. */
export const needsBatteryHelp = (status: SystemStatus): boolean => ["vivo", "iqoo"].includes(status.vendor);

/** A little more than the model itself, so the phone isn't completely full afterwards. */
export const spaceNeeded = (model: ModelView): number => model.sizeBytes * 1.1;

/** TinyASR's files are zipped, so their size says too little: it took 177 MB on a laptop. */
const TINYASR_MIN_BYTES = 180e6;

export interface MemoryNeed {
  bytes: number;
  /** False: a floor, normally the file size, since the weights are loaded into memory. */
  measured: boolean;
  /** Above the phone's free RAM. Unknown free RAM never warns. */
  warn: boolean;
}

export function memoryNeed(model: ModelView, availableBytes: number | null): MemoryNeed {
  const floor = model.engine === "tiny-asr" ? Math.max(model.sizeBytes, TINYASR_MIN_BYTES) : model.sizeBytes;
  const bytes = model.peakBytes ?? floor;
  return { bytes, measured: model.peakBytes !== undefined, warn: availableBytes !== null && bytes > availableBytes };
}

/** null means the app is ready to use. */
export function firstIncompleteStep(status: SystemStatus, models: ModelView[], consented: boolean): Step | null {
  if (!consented) return "welcome";
  if (!status.accessibilityEnabled) return "service";
  if (status.microphone !== "granted") return "microphone";
  return activeModel(models) ? null : "model";
}

/** The phone's real state. Read again when the user comes back, because Settings can change all of it. */
export function useSetup() {
  const [setup, setSetup] = useState<Setup | null>(null);
  const [error, setError] = useState<ApiError | null>(null);
  const latest = useRef(0);

  const refresh = useCallback(async () => {
    // Two checks can overlap, and only the newest answer is true.
    const turn = ++latest.current;
    try {
      const [status, models, storageBytes] = await Promise.all([systemStatus(), listModels(), storageUsed()]);
      if (turn !== latest.current) return;
      setSetup({ status, models, storageBytes });
      setError(null);
    } catch (reason: unknown) {
      if (turn === latest.current) setError(toApiError(reason));
    }
  }, []);

  useEffect(() => {
    const onReturn = () => {
      if (document.visibilityState !== "hidden") void refresh();
    };
    void refresh();
    // A system dialog only takes the focus; a settings screen also hides the page.
    document.addEventListener("visibilitychange", onReturn);
    window.addEventListener("focus", onReturn);
    return () => {
      document.removeEventListener("visibilitychange", onReturn);
      window.removeEventListener("focus", onReturn);
    };
  }, [refresh]);

  return { setup, error, refresh };
}
