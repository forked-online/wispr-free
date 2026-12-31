import { act, cleanup } from "@testing-library/react";
import { vi } from "vitest";
import * as api from "./api";
import type { AiSettings, ApiError, DownloadProgress, ModelState, ModelView, SpeakerInfo, SystemStatus, TtsSettings } from "./api";
import { firstUnusedColor } from "./copy";
import { CONSENT_KEY } from "./setup";
import aiProfilesFixture from "../fixtures/ai-profiles.json";
import modelFixture from "../fixtures/model-view.json";

export const LITE = "moonshine-tiny-en-v2";
export const STANDARD = "parakeet-tdt-110m-int8";
export const HIGH = "parakeet-tdt-0-6b-v2-int8";
export const VOICE = "supertonic-tts-int8";
export const KOKORO = "kokoro-int8-en-v1-0";

/** Like the real Kokoro: 54 speakers, 28 of them English, number 3 is Heart. */
export const KOKORO_SPEAKERS: SpeakerInfo[] = Array.from({ length: 54 }, (_, id) => ({
  id,
  name: id === 0 ? "Alloy" : id === 3 ? "Heart" : id === 28 ? "Dora" : `Speaker${id}`,
  detail: id < 28 ? "US F" : "ES F",
  language: id < 28 ? "en" : "es",
}));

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

  const cloneAi = (value: AiSettings): AiSettings => ({
    ...value,
    profiles: value.profiles.map((profile) => ({ ...profile })),
  });

  const phone = {
    status: {
      platform: "android", accessibilityEnabled: true, microphone: "granted", batteryUnrestricted: true,
      vendor: "google", androidVersion: 36, freeBytes: 50e9,
      ramTotalBytes: 8e9, ramAvailableBytes: 3e9, appRamBytes: 300e6, ...status,
    } satisfies SystemStatus as SystemStatus,
    models: (modelFixture as ModelView[]).map((model) => ({ ...model, state: states[model.id] ?? "notDownloaded" })),
    ai: cloneAi(aiProfilesFixture as AiSettings),
    hasKey: false,
    tts: { speed: 1, cleanMarkdown: true, speakers: {} } as TtsSettings,
    aiModels: ["openai/gpt-4o-mini", "anthropic/claude-3.5-haiku"],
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
  vi.mocked(api.takeOpenTab).mockResolvedValue(null);
  vi.mocked(api.storageUsed).mockResolvedValue(44243206);
  vi.mocked(api.refreshCatalog).mockResolvedValue();
  vi.mocked(api.openSettings).mockResolvedValue();
  vi.mocked(api.keepScreenOn).mockResolvedValue();
  vi.mocked(api.cancelDownload).mockResolvedValue();
  vi.mocked(api.activateModel).mockResolvedValue();
  vi.mocked(api.deleteModel).mockResolvedValue();
  vi.mocked(api.ttsSettings).mockImplementation(async () => ({ ...phone.tts, speakers: { ...phone.tts.speakers } }));
  vi.mocked(api.updateTtsSettings).mockImplementation(async ({ speaker, ...changed }) => {
    const speakers = { ...phone.tts.speakers, ...(speaker && { [speaker[0]]: speaker[1] }) };
    phone.tts = { ...phone.tts, ...changed, speakers };
    return phone.tts;
  });
  vi.mocked(api.ttsModelSpeakers).mockImplementation(async (id) => id === KOKORO ? KOKORO_SPEAKERS
    : [1, 2].map((number) => ({ id: number - 1, name: `Voice ${number}`, detail: null, language: null })));
  vi.mocked(api.ttsPreviewPlay).mockResolvedValue(true);
  vi.mocked(api.ttsPreviewStop).mockResolvedValue();
  vi.mocked(api.ttsCompareStop).mockResolvedValue();
  vi.mocked(api.ttsCompareCancel).mockResolvedValue();
  vi.mocked(api.aiSettings).mockImplementation(async () => cloneAi(phone.ai));
  vi.mocked(api.setAiEnabled).mockImplementation(async (enabled) => {
    phone.ai = { ...phone.ai, enabled };
    return cloneAi(phone.ai);
  });
  vi.mocked(api.setAiProvider).mockImplementation(async (provider) => {
    phone.ai = { ...phone.ai, provider };
    return cloneAi(phone.ai);
  });
  vi.mocked(api.setActiveProfile).mockImplementation(async (id) => {
    phone.ai = { ...phone.ai, active: id };
    return cloneAi(phone.ai);
  });
  vi.mocked(api.saveProfile).mockImplementation(async ({ id, name, guardrails, model, color }) => {
    const trimmed = name.trim();
    const normalizedModel = model?.trim() || null;
    if (id) {
      phone.ai = {
        ...phone.ai,
        profiles: phone.ai.profiles.map((profile) =>
          profile.id === id
            ? { ...profile, name: trimmed, guardrails, model: normalizedModel, ...(color ? { color } : {}) }
            : profile,
        ),
      };
    } else {
      let index = phone.ai.profiles.length + 1;
      while (phone.ai.profiles.some((profile) => profile.id === `profile-${index}`)) index += 1;
      phone.ai = {
        ...phone.ai,
        profiles: [
          ...phone.ai.profiles,
          { id: `profile-${index}`, name: trimmed, guardrails, model: normalizedModel, color: color ?? firstUnusedColor(phone.ai.profiles) },
        ],
      };
    }
    return cloneAi(phone.ai);
  });
  vi.mocked(api.deleteProfile).mockImplementation(async (id) => {
    const profiles = phone.ai.profiles.filter((profile) => profile.id !== id);
    const active = phone.ai.active === id ? (profiles[0]?.id ?? "") : phone.ai.active;
    phone.ai = { ...phone.ai, active, profiles };
    return cloneAi(phone.ai);
  });
  vi.mocked(api.hasAiKey).mockImplementation(async () => phone.hasKey);
  vi.mocked(api.saveAiKey).mockImplementation(async () => { phone.hasKey = true; });
  vi.mocked(api.clearAiKey).mockImplementation(async () => { phone.hasKey = false; });
  vi.mocked(api.testAiKey).mockImplementation(async () =>
    phone.hasKey ? { ok: true, models: [...phone.aiModels] } : { ok: false, error: "noKey" },
  );
  vi.mocked(api.onDownloadProgress).mockImplementation(async (handler) => {
    report = handler;
    return () => { report = null; };
  });
  vi.mocked(api.downloadModel).mockImplementation(() => new Promise((resolve, reject) => { settle = { resolve, reject }; }));
  return phone;
}
