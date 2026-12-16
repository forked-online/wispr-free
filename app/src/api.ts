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
  kind: "network" | "checksum" | "storage" | "cancelled" | "busy" | "modelInUse" | "notInstalled" | "unknownModel" | "internal";
  message: string;
}

export interface DownloadProgress {
  id: string;
  doneBytes: number;
  totalBytes: number;
}

export function isApiError(value: unknown): value is ApiError {
  if (typeof value !== "object" || value === null || !("kind" in value) || !("message" in value)) return false;
  const { kind, message } = value;
  return typeof kind === "string" && typeof message === "string" && [
    "network", "checksum", "storage", "cancelled", "busy", "modelInUse", "notInstalled", "unknownModel", "internal",
  ].includes(kind);
}

function normalizeError(error: unknown): ApiError {
  if (isApiError(error)) return error;
  const message = typeof error === "string" ? error : error instanceof Error ? error.message : "Unexpected application error";
  return { kind: "internal", message };
}

async function call<T>(command: string, args?: Record<string, string>): Promise<T> {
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

export async function onDownloadProgress(handler: (progress: DownloadProgress) => void): Promise<UnlistenFn> {
  try {
    return await listen<DownloadProgress>("download-progress", (event) => handler(event.payload));
  } catch (error: unknown) {
    throw normalizeError(error);
  }
}

// JSON fixtures are the shared Rust/TypeScript contract; each side checks its shape against them.
