import { describe, expect, it } from "vitest";
import type { ModelView, SystemStatus } from "./api";
import modelFixture from "../fixtures/model-view.json";
import { activeModel, firstIncompleteStep, memoryNeed } from "./setup";

const model = { ...(modelFixture as ModelView[])[0], sizeBytes: 400e6 };

describe("speech models and voices", () => {
  const status: SystemStatus = {
    platform: "android", accessibilityEnabled: true, microphone: "granted", batteryUnrestricted: true, vendor: "google",
    androidVersion: 36, freeBytes: null, ramTotalBytes: null, ramAvailableBytes: null, appRamBytes: null,
  };
  const speech: ModelView = { ...model, id: "speech", kind: "stt", state: "active" };
  const voice: ModelView = { ...model, id: "voice", kind: "tts", state: "active" };

  it("finds the active model of each kind, speech to text unless asked", () => {
    expect(activeModel([voice, speech])?.id).toBe("speech");
    expect(activeModel([speech, voice], "tts")?.id).toBe("voice");
    expect(activeModel([speech], "tts")).toBeUndefined();
  });

  it("doesn't take a voice for the model that dictation needs", () => {
    expect(firstIncompleteStep(status, [voice, { ...speech, state: "ready" }], true)).toBe("model");
    expect(firstIncompleteStep(status, [{ ...voice, state: "notDownloaded" }, speech], true)).toBeNull();
  });
});

describe("what a model needs in memory", () => {
  it("uses the measured peak when Compare reported one", () => {
    expect(memoryNeed({ ...model, peakBytes: 410e6 }, 2e9)).toEqual({ bytes: 410e6, measured: true, warn: false });
  });

  it("falls back to the file size as a floor when not measured", () => {
    expect(memoryNeed(model, 2e9)).toEqual({ bytes: 400e6, measured: false, warn: false });
  });

  it("counts a TinyASR model as more than its zipped files until it is measured", () => {
    const tiny: ModelView = (modelFixture as ModelView[]).find(({ id }) => id === "tinyasr-en-es-it-pt")!;
    expect(memoryNeed(tiny, 100e6)).toEqual({ bytes: 180e6, measured: false, warn: true });
    expect(memoryNeed({ ...tiny, sizeBytes: 200e6 }, 300e6)).toEqual({ bytes: 200e6, measured: false, warn: false });
    expect(memoryNeed({ ...tiny, peakBytes: 90e6 }, 100e6)).toEqual({ bytes: 90e6, measured: true, warn: false });
    // One added from Hugging Face has another id.
    expect(memoryNeed({ ...tiny, id: "hf-telegrammessenger-tinyasr-fr-de" }, 100e6).warn).toBe(true);
  });

  it("warns only when the need is above known free RAM", () => {
    expect(memoryNeed(model, 300e6).warn).toBe(true);
    expect(memoryNeed({ ...model, peakBytes: 500e6 }, 450e6).warn).toBe(true);
    expect(memoryNeed(model, 400e6).warn).toBe(false);
    expect(memoryNeed(model, null).warn).toBe(false);
  });
});
