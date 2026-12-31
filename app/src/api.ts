import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type Tier = "high" | "standard" | "lite";
export type ModelState = "notDownloaded" | "ready" | "active";
/** "testing": offered, never recommended, still being judged on a phone. */
export type ModelStatus = "stable" | "testing";

/** "stt" turns speech into text for dictation; "tts" is a voice that reads text aloud. */
export type ModelKind = "stt" | "tts";

export interface ModelView {
  id: string;
  kind: ModelKind;
  /** The engine type, as in models.json. */
  engine: string;
  tier: Tier;
  status: ModelStatus;
  /** The list's display name; the app's own words in copy.ts win over it. */
  name?: string;
  languages: string[];
  license: string;
  attribution: string;
  sizeBytes: number;
  state: ModelState;
  recommended: boolean;
  /** False for a downloaded model that the current list no longer offers. */
  inCatalog: boolean;
  /** Time the last "Compare on your phone" took to transcribe or, for a voice, to speak; absent until measured. */
  measuredMs?: number;
  /** Voices only: length of the speech made in measuredMs. */
  measuredAudioMs?: number;
  /** Voices only: time to the first audio. */
  measuredTtfaMs?: number;
  /** Peak memory from the last "Compare on your phone"; absent until measured or when not reported. */
  peakBytes?: number;
}

/** One model's result in "Compare on your phone". The text is shown, never saved. */
export type CompareRow =
  | { outcome: "measured"; id: string; text: string; loadMs: number; transcribeMs: number; peakBytes: number | null }
  | { outcome: "failed"; id: string }
  | { outcome: "skipped"; id: string };

export interface CompareRun {
  audioMs: number;
  rows: CompareRow[];
}

/**
 * One voice's result. The sample itself stays on the Android side, in memory; `hasSample` is false
 * after a cancel or a pause, or when memory for samples ran out.
 */
export type TtsCompareRow =
  | { outcome: "measured"; id: string; loadMs: number; ttfaMs: number; synthMs: number; audioMs: number; peakBytes: number | null; hasSample: boolean }
  | { outcome: "failed"; id: string }
  | { outcome: "skipped"; id: string };

export interface TtsCompareRun {
  rows: TtsCompareRow[];
}

export interface ApiError {
  kind: "network" | "checksum" | "storage" | "cancelled" | "busy" | "notInstalled" | "unknownModel" | "unsupported" | "internal";
  message: string;
}

/** What Check found on Hugging Face; Download then takes `model.id`. */
export interface HfPreview {
  kind: ModelKind;
  model: ModelView;
  /** `<owner>/<repo>` */
  repo: string;
  /** The engine type, as in models.json. */
  engine: string;
  files: { name: string; sizeBytes: number }[];
}

export type HfProblem =
  | "badLink" | "notFound" | "private" | "gated" | "noCommit" | "moonshineV1" | "noEngine"
  | "missingLexicon" | "trainingWeights" | "severalModels" | "tooLarge" | "offline" | "alreadyAdded" | "badResponse";

export type HfCheck = { preview: HfPreview } | { problem: HfProblem };

export interface DownloadProgress {
  id: string;
  doneBytes: number;
  totalBytes: number;
}

export type Microphone = "granted" | "notAsked" | "denied";
export type SettingsTarget = "accessibility" | "appInfo" | "battery" | "modelSearch" | "voiceSearch";

/** How voices read aloud. The Rust side refuses a speed outside 0.5 to 2.5. */
export interface TtsSettings {
  speed: number;
  cleanMarkdown: boolean;
  /** The speaker number chosen for each voice, by model id; 0 for those not listed. */
  speakers: Record<string, number>;
}

/** What one tap changes; the rest stays as the hold menu or the player saved it. */
export interface TtsSettingsPatch {
  speed?: number;
  cleanMarkdown?: boolean;
  /** A voice's model id and the speaker it reads with. */
  speaker?: [modelId: string, speakerId: number];
}

/** One speaker of a voice. `detail` ("US F") and `language` are null when its files don't say. */
export interface SpeakerInfo {
  id: number;
  name: string;
  detail: string | null;
  language: string | null;
}

export type AiProvider = "openrouter" | "opencode-go";

export interface AiProfile {
  id: string;
  name: string;
  guardrails: string;
  model: string | null;
  /** One of PROFILE_COLORS; absent in files saved before profiles had colours. */
  color?: string | null;
}

export interface AiSettings {
  enabled: boolean;
  provider: AiProvider;
  active: string;
  profiles: AiProfile[];
}

export type AiKeyErrorKind =
  | "noKey"
  | "badKey"
  | "offline"
  | "timeout"
  | "provider"
  | "empty"
  | "tooLarge"
  | "disabled"
  | "failed";

export type AiKeyTestResult =
  | { ok: true; models: string[] }
  | { ok: false; error: AiKeyErrorKind; status?: number };

export interface SaveProfileInput {
  id?: string | null;
  name: string;
  guardrails: string;
  model?: string | null;
  /** Left out keeps the saved colour (a new profile gets the first unused one). */
  color?: string;
}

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
  /** From /proc/meminfo; null when it can't be read. */
  ramTotalBytes: number | null;
  /** null when unreadable, or on kernels without MemAvailable. */
  ramAvailableBytes: number | null;
  /** All of the app's processes together. null on desktop, or when none could be read. */
  appRamBytes: number | null;
}

export function isApiError(value: unknown): value is ApiError {
  if (typeof value !== "object" || value === null || !("kind" in value) || !("message" in value)) return false;
  const { kind, message } = value;
  return typeof kind === "string" && typeof message === "string" && [
    "network", "checksum", "storage", "cancelled", "busy", "notInstalled", "unknownModel", "unsupported", "internal",
  ].includes(kind);
}

export function toApiError(error: unknown): ApiError {
  if (isApiError(error)) return error;
  const message = typeof error === "string" ? error : error instanceof Error ? error.message : "Unexpected application error";
  return { kind: "internal", message };
}

async function call<T>(command: string, args?: Record<string, string | string[] | number | boolean | TtsSettingsPatch | null | undefined>): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error: unknown) {
    throw toApiError(error);
  }
}

export const listModels = (): Promise<ModelView[]> => call("list_models");
/** `inCatalog` is the model's own: a listed model and one checked from Hugging Face can share an id. */
export const downloadModel = (id: string, inCatalog: boolean): Promise<void> => call("download_model", { id, inCatalog });
export const cancelDownload = (): Promise<void> => call("cancel_download");
export const activateModel = (id: string): Promise<void> => call("activate_model", { id });
export const deleteModel = (id: string): Promise<void> => call("delete_model", { id });
/** Asks GitHub for a newer model list. Only when the user opens the catalog or taps Refresh. */
export const refreshCatalog = (): Promise<void> => call("refresh_catalog");
/** Asks Hugging Face about a link. Only when the user taps Check. */
export const checkHfModel = (link: string): Promise<HfCheck> => call("check_hf_model", { link });
export const storageUsed = (): Promise<number> => call("storage_used");
export const ttsSettings = (): Promise<TtsSettings> => call("tts_settings");
/** Answers with all settings, also those changed elsewhere meanwhile. */
export const updateTtsSettings = (patch: TtsSettingsPatch): Promise<TtsSettings> => call("update_tts_settings", { patch });
/** Starts recording one sentence, at most 15 s, kept in memory on the phone. */
export const compareRecord = (): Promise<void> => call("compare_record");
/** Stops the recording and runs it through each model, one at a time. */
export const compareRun = (ids: string[]): Promise<CompareRun> => call("compare_run", { ids });
/** Drops the recording, or stops the comparison before the next model. */
export const compareCancel = (): Promise<void> => call("compare_cancel");

const SEQ_KEY = "wispr.voiceSeq";

function storedSeq(): number {
  try {
    const seq = Number(sessionStorage.getItem(SEQ_KEY));
    return Number.isSafeInteger(seq) && seq > 0 ? seq : 0;
  } catch (error: unknown) {
    console.warn("No session storage; voice commands are numbered by the clock alone.", error);
    return 0;
  }
}

let lastSeq = storedSeq();

/**
 * Numbers the voice commands in the order they are called, for they can arrive in another: a run
 * doesn't start after a later cancel, nor a sample after its stop. Rust and Kotlin remember the last
 * number when this page is reloaded, so it goes on from there: from storage, or else from the clock.
 */
function nextSeq(): number {
  lastSeq = Math.max(lastSeq + 1, Date.now());
  try {
    sessionStorage.setItem(SEQ_KEY, String(lastSeq));
  } catch (error: unknown) {
    console.warn("The number of a voice command wasn't stored.", error);
  }
  return lastSeq;
}

/** Speaks a fixed sample with each voice, one at a time. */
export const ttsCompareRun = (ids: string[]): Promise<TtsCompareRun> => call("tts_compare_run", { seq: nextSeq(), ids });
/** Plays a voice's sample from the last run: true once it was heard or stopped, false when it is no longer there or a later command overtook it. */
export const ttsComparePlay = (id: string): Promise<boolean> => call("tts_compare_play", { seq: nextSeq(), id });
/** Goes silent and wipes the samples; with `keep` they can be played again. */
export const ttsCompareStop = ({ keep }: { keep: boolean } = { keep: false }): Promise<void> => call("tts_compare_stop", { seq: nextSeq(), keep });
/** Ends the voice in progress, skips the rest and wipes the samples. */
export const ttsCompareCancel = (): Promise<void> => call("tts_compare_cancel", { seq: nextSeq() });

/** The speakers of a downloaded voice, in the order of their numbers. */
export const ttsModelSpeakers = (id: string): Promise<SpeakerInfo[]> => call("tts_model_speakers", { id });

/**
 * Speaks a short text with one speaker of a downloaded voice, in use or not. Calls `onStart` when
 * the sound begins and answers when it ended; false when a later command came before the sound.
 */
export async function ttsPreviewPlay(modelId: string, speakerId: number, speed: number, onStart: () => void): Promise<boolean> {
  const seq = nextSeq();
  if (!await call<boolean>("tts_preview_play", { seq, modelId, speakerId, speed })) return false;
  onStart();
  await call<void>("tts_preview_wait", { seq });
  return true;
}
/** Ends every preview asked for before. */
export const ttsPreviewStop = (): Promise<void> => call("tts_preview_stop", { seq: nextSeq() });

export const systemStatus = (): Promise<SystemStatus> => call("system_status");
export const requestMicrophone = (): Promise<Microphone> => call("request_microphone");
export const openSettings = (target: SettingsTarget): Promise<void> => call("open_settings", { target });
/** The voices, when the read-aloud player opened the app for them. Answers once per launch. */
export const takeOpenTab = (): Promise<ModelKind | null> => call("take_open_tab");
let screenLock: Promise<unknown> = Promise.resolve();

/** One change at a time, in the order they are called: an "off" that overtook its "on" would leave the screen on for good. */
export function keepScreenOn(on: boolean): Promise<void> {
  const change = screenLock.then(() => call<void>("keep_screen_on", { on }));
  screenLock = change.catch(() => undefined); // the caller hears of it; the next change goes ahead
  return change;
}

export const aiSettings = (): Promise<AiSettings> => call("ai_settings");
export const saveProfile = ({ id = null, name, guardrails, model = null, color }: SaveProfileInput): Promise<AiSettings> =>
  call("save_profile", { id, name, guardrails, model, ...(color ? { color } : {}) });
export const deleteProfile = (id: string): Promise<AiSettings> => call("delete_profile", { id });
export const setActiveProfile = (id: string): Promise<AiSettings> => call("set_active_profile", { id });
export const setAiEnabled = (enabled: boolean): Promise<AiSettings> => call("set_ai_enabled", { enabled });
export const setAiProvider = (provider: AiProvider): Promise<AiSettings> => call("set_ai_provider", { provider });

export const saveAiKey = (key: string): Promise<void> => call("save_ai_key", { key });
export const hasAiKey = (): Promise<boolean> => call("has_ai_key");
export const clearAiKey = (): Promise<void> => call("clear_ai_key");
export const testAiKey = (provider: AiProvider): Promise<AiKeyTestResult> => call("test_ai_key", { provider });

export async function onDownloadProgress(handler: (progress: DownloadProgress) => void): Promise<UnlistenFn> {
  try {
    return await listen<DownloadProgress>("download-progress", (event) => handler(event.payload));
  } catch (error: unknown) {
    throw toApiError(error);
  }
}

// JSON fixtures are the shared Rust/TypeScript contract; each side checks its shape against them.
