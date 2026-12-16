import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Tier = "high" | "standard" | "lite";
export type ModelState = "notDownloaded" | "ready" | "active";

export interface ModelView {
  id: string;
  tier: Tier;
  languages: string[];
  license: string;
  attribution: string;
  sizeBytes: number;
  state: ModelState;
  recommended: boolean;
}

export interface ApiError {
  kind: "network" | "checksum" | "storage" | "cancelled" | "busy" | "modelInUse" | "notInstalled" | "unknownModel" | "unsupported" | "internal";
  message: string;
}

export interface DownloadProgress {
  id: string;
  doneBytes: number;
  totalBytes: number;
}

export type Microphone = "granted" | "notAsked" | "denied";
export type SettingsTarget = "accessibility" | "appInfo" | "battery";

export interface SystemStatus {
  platform: "android" | "desktop";
  accessibilityEnabled: boolean;
  /** "denied" means Android won't ask again: send the user to the app's settings. */
  microphone: Microphone;
  batteryUnrestricted: boolean;
  /** Lowercase manufacturer; iQOO phones report "vivo". Empty on desktop. */
  vendor: string;
  /** The SDK number (36 is Android 16). 0 on desktop. */
  androidVersion: number;
  /** null on desktop: unknown. */
  freeBytes: number | null;
}

export function isApiError(value: unknown): value is ApiError {
  if (typeof value !== "object" || value === null || !("kind" in value) || !("message" in value)) return false;
  const { kind, message } = value;
  return typeof kind === "string" && typeof message === "string" && [
    "network", "checksum", "storage", "cancelled", "busy", "modelInUse", "notInstalled", "unknownModel", "unsupported", "internal",
  ].includes(kind);
}

function normalizeError(error: unknown): ApiError {
  if (isApiError(error)) return error;
  const message = typeof error === "string" ? error : error instanceof Error ? error.message : "Unexpected application error";
  return { kind: "internal", message };
}

async function call<T>(command: string, args?: Record<string, string | boolean>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error: unknown) {
    throw normalizeError(error);
  }
}

export const listModels = (): Promise<ModelView[]> => call("list_models");
export const downloadModel = (id: string): Promise<void> => call("download_model", { id });
export const cancelDownload = (): Promise<void> => call("cancel_download");
export const activateModel = (id: string): Promise<void> => call("activate_model", { id });
export const deleteModel = (id: string): Promise<void> => call("delete_model", { id });
export const storageUsed = (): Promise<number> => call("storage_used");

export const systemStatus = (): Promise<SystemStatus> => call("system_status");
export const requestMicrophone = (): Promise<Microphone> => call("request_microphone");
export const openSettings = (target: SettingsTarget): Promise<void> => call("open_settings", { target });
export const keepScreenOn = (on: boolean): Promise<void> => call("keep_screen_on", { on });

export async function onDownloadProgress(handler: (progress: DownloadProgress) => void): Promise<UnlistenFn> {
  try {
    return await listen<DownloadProgress>("download-progress", (event) => handler(event.payload));
  } catch (error: unknown) {
    throw normalizeError(error);
  }
}

// JSON fixtures are the shared Rust/TypeScript contract; each side checks its shape against them.
