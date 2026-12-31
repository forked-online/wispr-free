import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import {
  activateModel, aiSettings, ApiError, cancelDownload, checkHfModel, clearAiKey, deleteModel, deleteProfile, downloadModel,
  hasAiKey, isApiError, keepScreenOn, listModels, onDownloadProgress, openSettings, requestMicrophone, saveAiKey,
  saveProfile, setActiveProfile, setAiEnabled, setAiProvider, storageUsed, systemStatus, testAiKey, ttsCompareCancel,
  ttsComparePlay, ttsCompareRun, ttsCompareStop, ttsModelSpeakers, ttsPreviewPlay, ttsPreviewStop, ttsSettings, updateTtsSettings,
  type AiKeyTestResult, type AiSettings, type DownloadProgress, type ModelView, type SpeakerInfo, type SystemStatus, type TtsCompareRun, type TtsSettings, type TtsSettingsPatch,
} from "./api";
import aiKeyTestFixture from "../fixtures/ai-key-test.json";
import aiProfilesFixture from "../fixtures/ai-profiles.json";
import modelFixture from "../fixtures/model-view.json";
import errorFixture from "../fixtures/api-error.json";
import progressFixture from "../fixtures/download-progress.json";
import systemFixture from "../fixtures/system-status.json";
import ttsFixture from "../fixtures/tts-settings.json";
import ttsPatchesFixture from "../fixtures/tts-settings-patches.json";
import speakersFixture from "../fixtures/tts-speakers.json";

const models = [
  {
    id: "parakeet-tdt-0-6b-v2-int8", kind: "stt", engine: "nemo-transducer", tier: "high", status: "stable", languages: ["en"], license: "CC-BY-4.0",
    attribution: "NVIDIA Parakeet TDT 0.6B v2, CC-BY-4.0 (https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2), converted to ONNX and int8-quantized by k2-fsa/sherpa-onnx.",
    sizeBytes: 661288526, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "parakeet-tdt-110m-int8", kind: "stt", engine: "nemo-transducer", tier: "standard", status: "stable", languages: ["en"], license: "CC-BY-4.0",
    attribution: "NVIDIA Parakeet TDT 110M, CC-BY-4.0 (https://huggingface.co/nvidia/parakeet-tdt_ctc-110m), converted to ONNX and int8-quantized by k2-fsa/sherpa-onnx.",
    sizeBytes: 136490421, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "moonshine-tiny-en-v2", kind: "stt", engine: "moonshine-v2", tier: "lite", status: "stable", languages: ["en"], license: "MIT",
    attribution: "Moonshine tiny-en by Useful Sensors, Inc. (dba Moonshine AI), MIT.",
    sizeBytes: 44243206, state: "notDownloaded", recommended: true, inCatalog: true,
  },
  {
    id: "indicconformer-hi-ctc-int8", kind: "stt", engine: "nemo-ctc", tier: "standard", status: "testing", languages: ["hi"], license: "MIT",
    attribution: "IndicConformer Hindi by AI4Bharat, MIT, Copyright (c) AI4Bharat. NeMo CTC converted to sherpa-onnx int8 by daxpatel235 (https://huggingface.co/daxpatel235/sherpa-onnx-indicconformer-hi-ctc-int8).",
    sizeBytes: 137509939, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "indicconformer-ta-ctc-int8", kind: "stt", engine: "nemo-ctc", tier: "standard", status: "testing", languages: ["ta"], license: "MIT",
    attribution: "IndicConformer Tamil by AI4Bharat, MIT (https://huggingface.co/ai4bharat/indicconformer_stt_ta_hybrid_ctc_rnnt_large). NeMo CTC converted to sherpa-onnx int8 by csndhanasekar (https://huggingface.co/csndhanasekar/sherpa-onnx-indicconformer-ta-int8).",
    sizeBytes: 137567017, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "omnilingual-asr-300m-ctc-int8", kind: "stt", engine: "omnilingual-ctc", tier: "high", status: "testing", languages: ["en", "hi", "ta", "te", "kn", "ml", "bn", "mr", "gu", "pa", "or", "as", "ur"], license: "Apache-2.0",
    attribution: "Omnilingual ASR CTC 300M by Meta, Apache-2.0 (https://github.com/facebookresearch/omnilingual-asr), converted to ONNX and int8-quantized by k2-fsa/sherpa-onnx.",
    sizeBytes: 365438543, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "supertonic-tts-int8", kind: "tts", engine: "supertonic", tier: "standard", status: "stable", languages: ["en"], license: "OpenRAIL-M",
    attribution: "Supertonic TTS by Supertone Inc. (https://huggingface.co/Supertone/supertonic), model weights under OpenRAIL-M, sample code under MIT, int8 ONNX packaged by k2-fsa/sherpa-onnx.",
    sizeBytes: 96404644, state: "notDownloaded", recommended: true, inCatalog: true,
  },
  {
    id: "supertonic-3-tts-int8", kind: "tts", engine: "supertonic", tier: "high", status: "testing", languages: ["en"], license: "OpenRAIL-M",
    attribution: "Supertonic 3 TTS by Supertone Inc. (https://huggingface.co/Supertone/supertonic-3), model weights under OpenRAIL-M, sample code under MIT, int8 ONNX packaged by k2-fsa/sherpa-onnx.",
    sizeBytes: 145295768, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "kokoro-int8-en-v1-0", kind: "tts", engine: "kokoro", tier: "high", status: "testing", languages: ["en"], license: "Apache-2.0",
    attribution: "Kokoro-82M by hexgrad, Apache-2.0 (https://huggingface.co/hexgrad/Kokoro-82M), converted to int8 ONNX with US English lexicon by k2-fsa/sherpa-onnx.",
    sizeBytes: 148419067, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "tinyasr-en-es-it-pt", kind: "stt", engine: "tiny-asr", tier: "lite", status: "testing", languages: ["en", "es", "it", "pt"], license: "Apache-2.0",
    attribution: "TinyASR and tinylid by Telegram, Apache-2.0 (https://huggingface.co/TelegramMessenger/TinyASR). Speech detection: Silero VAD by the Silero Team, MIT (https://github.com/snakers4/silero-vad).",
    sizeBytes: 38016698, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "tinyasr-hi-mr-ur", kind: "stt", engine: "tiny-asr", tier: "lite", status: "testing", languages: ["hi", "mr", "ur"], license: "Apache-2.0",
    attribution: "TinyASR and tinylid by Telegram, Apache-2.0 (https://huggingface.co/TelegramMessenger/TinyASR). Speech detection: Silero VAD by the Silero Team, MIT (https://github.com/snakers4/silero-vad).",
    sizeBytes: 37660439, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "tinyasr-ta-te-kn-ml", kind: "stt", engine: "tiny-asr", tier: "lite", status: "testing", languages: ["ta", "te", "kn", "ml"], license: "Apache-2.0",
    attribution: "TinyASR and tinylid by Telegram, Apache-2.0 (https://huggingface.co/TelegramMessenger/TinyASR). Speech detection: Silero VAD by the Silero Team, MIT (https://github.com/snakers4/silero-vad).",
    sizeBytes: 44564251, state: "notDownloaded", recommended: false, inCatalog: true,
  },
  {
    id: "tinyasr-gu-bn-pa-si-or-as", kind: "stt", engine: "tiny-asr", tier: "lite", status: "testing", languages: ["gu", "bn", "pa", "si", "or", "as"], license: "Apache-2.0",
    attribution: "TinyASR and tinylid by Telegram, Apache-2.0 (https://huggingface.co/TelegramMessenger/TinyASR). Speech detection: Silero VAD by the Silero Team, MIT (https://github.com/snakers4/silero-vad).",
    sizeBytes: 44105650, state: "notDownloaded", recommended: false, inCatalog: true,
  },
] satisfies ModelView[];
const voiceSettings = {
  speed: 1.25, cleanMarkdown: true, speakers: { "supertonic-tts-int8": 3 },
} satisfies TtsSettings;
const voicePatches = [
  { speed: 1.25 }, { cleanMarkdown: false }, { speaker: ["supertonic-tts-int8", 3] },
] satisfies TtsSettingsPatch[];
const speakers = [
  { id: 0, name: "Heart", detail: "US F", language: "en" },
  { id: 1, name: "Voice 2", detail: null, language: null },
] satisfies SpeakerInfo[];
const apiError = { kind: "checksum", message: "checksum mismatch" } satisfies ApiError;
const progress = { id: "moonshine-tiny-en-v2", doneBytes: 30, totalBytes: 100 } satisfies DownloadProgress;
const status = {
  platform: "android", accessibilityEnabled: true, microphone: "notAsked", batteryUnrestricted: false,
  vendor: "vivo", androidVersion: 36, freeBytes: 52613349376, appRamBytes: 312475648,
  // Kotlin leaves the phone's RAM to Rust, which reads /proc/meminfo.
} satisfies Omit<SystemStatus, "ramTotalBytes" | "ramAvailableBytes">;
const defaultAi = {
  enabled: false,
  provider: "openrouter",
  active: "office",
  profiles: [
    {
      id: "office",
      name: "Office",
      guardrails: "Professional but human. Short sentences. No emojis. Never invent facts, dates or numbers I didn't say. Keep my meaning; fix grammar and word choice. Indian English is fine.",
      model: null,
      color: "#6a48ff",
    },
    {
      id: "friendly",
      name: "Friendly",
      guardrails: "Casual, warm, short",
      model: null,
      color: "#53e0a4",
    },
    {
      id: "vibe-coding",
      name: "Vibe coding",
      guardrails: "I'm describing a software problem or task out loud for an AI coding agent. Rewrite it as a clear prompt for that agent. Use the correct technical terms for what I describe, but never add facts I didn't say: no invented file names, error messages, versions, numbers or causes. Keep every detail I gave, and keep code names, commands and paths exactly as I said them. Structure: Goal (one line), What happens now, What should happen, Context and constraints, then Open questions for anything I left vague. Plain sentences, no greeting, no filler.",
      model: null,
      color: "#ffd23f",
    },
  ],
} satisfies AiSettings;
const keyTests = [
  { ok: true, models: ["openai/gpt-4o-mini", "anthropic/claude-3.5-haiku"] },
  { ok: false, error: "provider", status: 429 },
] satisfies AiKeyTestResult[];

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

describe("typed model API", () => {
  beforeEach(() => vi.clearAllMocks());

  it("uses the Tauri command names and arguments", async () => {
    vi.mocked(invoke).mockResolvedValue([]);
    await listModels();
    await downloadModel("moonshine-tiny-en-v2", true);
    await cancelDownload();
    await activateModel("moonshine-tiny-en-v2");
    await deleteModel("moonshine-tiny-en-v2");
    await storageUsed();
    expect(vi.mocked(invoke).mock.calls.map(([command]) => command)).toEqual([
      "list_models", "download_model", "cancel_download", "activate_model", "delete_model", "storage_used",
    ]);
  });

  it.each([true, false])("says whether the model to download is the listed one (%s)", async (inCatalog) => {
    vi.mocked(invoke).mockResolvedValue(null);
    await downloadModel("hf-voice", inCatalog);
    expect(invoke).toHaveBeenCalledExactlyOnceWith("download_model", { id: "hf-voice", inCatalog });
  });

  it("checks a Hugging Face link with the link as its argument", async () => {
    vi.mocked(invoke).mockResolvedValue({ problem: "notFound" });
    await expect(checkHfModel("o/r")).resolves.toEqual({ problem: "notFound" });
    expect(invoke).toHaveBeenCalledWith("check_hf_model", { link: "o/r" });
  });

  it("reads the voice settings and changes one at a time", async () => {
    expect(ttsFixture).toEqual(voiceSettings);
    expect(ttsPatchesFixture).toEqual(voicePatches);
    vi.mocked(invoke).mockResolvedValue(voiceSettings);
    await expect(ttsSettings()).resolves.toEqual(voiceSettings);
    for (const patch of voicePatches) await expect(updateTtsSettings(patch)).resolves.toEqual(voiceSettings);
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["tts_settings", undefined], ...voicePatches.map((patch) => ["update_tts_settings", { patch }]),
    ]);
  });

  it("lists the speakers of a voice", async () => {
    vi.mocked(invoke).mockResolvedValue(speakers);
    await expect(ttsModelSpeakers("a")).resolves.toEqual(speakers);
    expect(invoke).toHaveBeenCalledWith("tts_model_speakers", { id: "a" });
  });

  it("previews a speaker: tells when the sound begins, answers when it ends", async () => {
    let end = (): void => undefined;
    vi.mocked(invoke).mockResolvedValueOnce(true).mockReturnValueOnce(new Promise((resolve) => { end = () => resolve(undefined); }));
    const onStart = vi.fn();
    const preview = ttsPreviewPlay("a", 3, 1.25, onStart);
    expect(onStart).not.toHaveBeenCalled();
    await vi.waitFor(() => expect(onStart).toHaveBeenCalledOnce());
    end();
    await expect(preview).resolves.toBe(true);
    const seq = (vi.mocked(invoke).mock.calls[0]?.[1] as { seq: number }).seq;
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["tts_preview_play", { seq, modelId: "a", speakerId: 3, speed: 1.25 }],
      ["tts_preview_wait", { seq }],
    ]);
  });

  it("waits for nothing when a preview was overtaken, and passes on a failure", async () => {
    const onStart = vi.fn();
    vi.mocked(invoke).mockResolvedValueOnce(false);
    await expect(ttsPreviewPlay("a", 0, 1, onStart)).resolves.toBe(false);
    expect(invoke).toHaveBeenCalledOnce();
    vi.mocked(invoke).mockRejectedValueOnce({ kind: "internal", message: "x" });
    await expect(ttsPreviewPlay("a", 0, 1, onStart)).rejects.toMatchObject({ kind: "internal" });
    expect(onStart).not.toHaveBeenCalled();
  });

  it("numbers previews and stops in the order they are called", () => {
    vi.mocked(invoke).mockReturnValue(new Promise(() => undefined));
    void ttsPreviewPlay("a", 0, 1, () => undefined);
    void ttsPreviewStop();
    void ttsPreviewPlay("a", 1, 1, () => undefined);
    void ttsPreviewStop();
    const calls = vi.mocked(invoke).mock.calls;
    expect(calls.map(([command]) => command)).toEqual(["tts_preview_play", "tts_preview_stop", "tts_preview_play", "tts_preview_stop"]);
    const seqs = calls.map(([, args]) => (args as { seq: number }).seq);
    expect(seqs.every((seq, i) => seq > (seqs[i - 1] ?? 0))).toBe(true);
  });

  it("compares voices with the Tauri command names and arguments", async () => {
    const run = {
      rows: [
        { outcome: "measured", id: "a", loadMs: 384, ttfaMs: 233, synthMs: 977, audioMs: 16715, peakBytes: null, hasSample: true },
        { outcome: "failed", id: "b" },
        { outcome: "skipped", id: "c" },
      ],
    } satisfies TtsCompareRun;
    vi.mocked(invoke).mockResolvedValueOnce(run).mockResolvedValueOnce(false).mockResolvedValue(undefined);
    await expect(ttsCompareRun(["a", "b", "c"])).resolves.toEqual(run);
    await expect(ttsComparePlay("a")).resolves.toBe(false);
    await ttsCompareStop({ keep: true });
    await ttsCompareStop();
    await ttsCompareCancel();
    const seq = expect.any(Number) as number;
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["tts_compare_run", { seq, ids: ["a", "b", "c"] }],
      ["tts_compare_play", { seq, id: "a" }],
      ["tts_compare_stop", { seq, keep: true }],
      ["tts_compare_stop", { seq, keep: false }],
      ["tts_compare_cancel", { seq }],
    ]);
  });

  it("numbers the voice commands in the order they are called, also after a reload", async () => {
    vi.useFakeTimers({ now: 1_800_000_000_000 });
    try {
      vi.mocked(invoke).mockReturnValue(new Promise(() => undefined));
      const sent = () => vi.mocked(invoke).mock.calls.map(([, args]) => (args as { seq: number }).seq);
      // Nothing is awaited: the numbers are there as soon as the calls return.
      void ttsCompareRun(["a"]);
      void ttsComparePlay("a");
      void ttsCompareStop({ keep: true });
      void ttsCompareStop();
      void ttsCompareCancel();
      void ttsCompareRun(["a"]);
      vi.setSystemTime(1_700_000_000_000); // the clock was set back
      void ttsCompareCancel();
      const before = sent();
      expect(before).toHaveLength(7);
      expect(before.every((seq, i) => Number.isSafeInteger(seq) && seq > (before[i - 1] ?? 0))).toBe(true);

      // Rust and Kotlin remember the last number when Android reloads the page.
      // The clock is still behind.
      vi.resetModules();
      const reloaded = await import("./api");
      void reloaded.ttsCompareRun(["a"]);
      expect(sent()[7]).toBeGreaterThan(before[6] ?? Infinity);
    } finally {
      vi.useRealTimers();
      sessionStorage.clear();
    }
  });

  it.each([
    ["is blocked", (): string => { throw new Error("denied"); }],
    ["holds nonsense", (): string => "NaN"],
  ] as const)("numbers the voice commands by the clock when storage %s", async (_, getItem) => {
    const warn = vi.spyOn(console, "warn").mockImplementation(() => undefined);
    const storage = { getItem, setItem: () => { throw new Error("denied"); } };
    vi.stubGlobal("sessionStorage", storage);
    try {
      vi.resetModules();
      const fresh = await import("./api");
      vi.mocked(invoke).mockReturnValue(new Promise(() => undefined));
      const start = Date.now();
      void fresh.ttsCompareRun(["a"]);
      void fresh.ttsCompareCancel();
      const [run = 0, cancel = 0] = vi.mocked(invoke).mock.calls.map(([, args]) => (args as { seq: number }).seq);
      expect(run).toBeGreaterThanOrEqual(start);
      expect(cancel).toBeGreaterThan(run);
    } finally {
      vi.unstubAllGlobals();
      warn.mockRestore();
    }
  });

  it("keeps the shared contract fixtures type checked", () => {
    expect(modelFixture).toEqual(models);
    expect(errorFixture).toEqual(apiError);
    expect(speakersFixture).toEqual(speakers);
    expect(progressFixture).toEqual(progress);
    expect(models[2]?.recommended).toBe(true);
    expect(apiError.kind).toBe("checksum");
    expect(progress.totalBytes).toBe(100);
  });

  it("normalizes unknown invoke rejections", async () => {
    vi.mocked(invoke).mockRejectedValue("offline");
    await expect(listModels()).rejects.toMatchObject<ApiError>({ kind: "internal", message: "offline" });
  });

  it("exposes a typed progress listener", async () => {
    const { listen } = await import("@tauri-apps/api/event");
    vi.mocked(listen).mockResolvedValue(vi.fn());
    await onDownloadProgress(() => undefined);
    expect(vi.mocked(listen)).toHaveBeenCalledWith("download-progress", expect.any(Function));
  });

  it("normalizes progress listener failures too", async () => {
    const { listen } = await import("@tauri-apps/api/event");
    vi.mocked(listen).mockRejectedValue("permission denied");
    await expect(onDownloadProgress(() => undefined)).rejects.toMatchObject<ApiError>({
      kind: "internal", message: "permission denied",
    });
  });
});

describe("typed system API", () => {
  beforeEach(() => vi.clearAllMocks());

  it("uses the Tauri command names and arguments", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    await systemStatus();
    await requestMicrophone();
    await openSettings("appInfo");
    await keepScreenOn(true);
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["system_status", undefined],
      ["request_microphone", undefined],
      ["open_settings", { target: "appInfo" }],
      ["keep_screen_on", { on: true }],
    ]);
  });

  it("sends one screen lock change at a time, in order, also after one that failed", async () => {
    const settle: { ok: () => void; fail: (reason: unknown) => void }[] = [];
    vi.mocked(invoke).mockImplementation(() => new Promise((resolve, reject) => {
      settle.push({ ok: () => resolve(undefined), fail: reject });
    }));
    const sent = () => vi.mocked(invoke).mock.calls.map(([, args]) => (args as { on: boolean }).on);
    const flush = () => new Promise((resolve) => setTimeout(resolve));
    const first = keepScreenOn(true);
    const second = keepScreenOn(false);
    const third = keepScreenOn(true);
    await flush();
    expect(sent()).toEqual([true]);
    settle[0]?.fail({ kind: "internal", message: "no window" });
    await expect(first).rejects.toMatchObject({ message: "no window" });
    await flush();
    expect(sent()).toEqual([true, false]);
    settle[1]?.ok();
    await second;
    await flush();
    expect(sent()).toEqual([true, false, true]);
    settle[2]?.ok();
    await third;
  });

  it("keeps the shared status fixture type checked", () => {
    expect(systemFixture).toEqual(status);
  });

  it("keeps the unsupported error kind", async () => {
    const error = { kind: "unsupported", message: "only on Android" };
    expect(isApiError(error)).toBe(true);
    vi.mocked(invoke).mockRejectedValue(error);
    await expect(openSettings("battery")).rejects.toEqual(error);
  });
});

describe("typed AI writing API", () => {
  beforeEach(() => vi.clearAllMocks());

  it("sends a picked profile colour and leaves it out otherwise", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    await saveProfile({ id: "office", name: "Office", guardrails: "", color: "#4cc3ff" });
    await saveProfile({ id: "office", name: "Office", guardrails: "" });
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["save_profile", { id: "office", name: "Office", guardrails: "", model: null, color: "#4cc3ff" }],
      ["save_profile", { id: "office", name: "Office", guardrails: "", model: null }],
    ]);
  });

  it("uses the Tauri command names and arguments for profiles and keys", async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    await aiSettings();
    await saveProfile({ name: "Short", guardrails: "Keep it brief" });
    await saveProfile({ id: "office", name: "Office", guardrails: "Polite", model: "openai/gpt-4o-mini" });
    await deleteProfile("friendly");
    await setActiveProfile("office");
    await setAiEnabled(true);
    await setAiProvider("opencode-go");
    await saveAiKey("sk-test");
    await hasAiKey();
    await clearAiKey();
    await testAiKey("openrouter");
    expect(vi.mocked(invoke).mock.calls).toEqual([
      ["ai_settings", undefined],
      ["save_profile", { id: null, name: "Short", guardrails: "Keep it brief", model: null }],
      ["save_profile", { id: "office", name: "Office", guardrails: "Polite", model: "openai/gpt-4o-mini" }],
      ["delete_profile", { id: "friendly" }],
      ["set_active_profile", { id: "office" }],
      ["set_ai_enabled", { enabled: true }],
      ["set_ai_provider", { provider: "opencode-go" }],
      ["save_ai_key", { key: "sk-test" }],
      ["has_ai_key", undefined],
      ["clear_ai_key", undefined],
      ["test_ai_key", { provider: "openrouter" }],
    ]);
  });

  it("keeps the shared AI contract fixtures type checked", () => {
    expect(aiProfilesFixture).toEqual(defaultAi);
    expect(aiKeyTestFixture).toEqual(keyTests);
  });
});
