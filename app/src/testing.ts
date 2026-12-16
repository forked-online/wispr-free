import { act, cleanup } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "./api";
import type { ApiError, DownloadProgress, ModelState, ModelView, SystemStatus } from "./api";
import { CONSENT_KEY } from "./setup";
import modelFixture from "../fixtures/model-view.json";

export const LITE = "moonshine-tiny-en-v2";
export const STANDARD = "parakeet-tdt-110m-int8";
export const HIGH = "parakeet-tdt-0-6b-v2-int8";

/**
 * A pretend phone behind a mocked ./api. Tests change `phone` the way the user changes the real
 * one in Settings. Each test file still needs its own `vi.mock("./api", { spy: true })`.
 */
export function fakePhone(status: Partial<SystemStatus> = {}, states: Record<string, ModelState> = { [LITE]: "active" }) {
  cleanup();
  vi.resetAllMocks();
  localStorage.setItem(CONSENT_KEY, "yes");
  let report: ((progress: DownloadProgress) => void) | null = null;
  let settle: { resolve: () => void; reject: (error: ApiError) => void } | null = null;

  const phone = {
    status: {
      platform: "android", accessibilityEnabled: true, microphone: "granted", batteryUnrestricted: true,
      vendor: "google", androidVersion: 36, freeBytes: 50e9, ...status,
    } satisfies SystemStatus as SystemStatus,
    models: (modelFixture as ModelView[]).map((model) => ({ ...model, state: states[model.id] ?? "notDownloaded" })),
    setState(id: string, state: ModelState) {
      phone.models = phone.models.map((model) => (model.id === id ? { ...model, state } : model));
    },
    progress: (progress: DownloadProgress) => act(async () => report?.(progress)),
    finishDownload: () => act(async () => settle?.resolve()),
    failDownload: (kind: ApiError["kind"]) => act(async () => settle?.reject({ kind, message: kind })),
    /** The user comes back to the app from Settings. */
    comeBack: () => act(async () => { document.dispatchEvent(new Event("visibilitychange")); }),
  };

  vi.mocked(api.systemStatus).mockImplementation(async () => ({ ...phone.status }));
  vi.mocked(api.listModels).mockImplementation(async () => phone.models);
  vi.mocked(api.storageUsed).mockResolvedValue(44243206);
  vi.mocked(api.openSettings).mockResolvedValue();
  vi.mocked(api.keepScreenOn).mockResolvedValue();
  vi.mocked(api.cancelDownload).mockResolvedValue();
  vi.mocked(api.activateModel).mockResolvedValue();
  vi.mocked(api.deleteModel).mockResolvedValue();
  vi.mocked(api.onDownloadProgress).mockImplementation(async (handler) => {
    report = handler;
    return () => { report = null; };
  });
  vi.mocked(api.downloadModel).mockImplementation(() => new Promise((resolve, reject) => { settle = { resolve, reject }; }));
  return phone;
}
