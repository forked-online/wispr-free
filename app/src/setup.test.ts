import { describe, expect, it } from "vitest";
import type { ModelView } from "./api";
import modelFixture from "../fixtures/model-view.json";
import { memoryNeed } from "./setup";

const model = { ...(modelFixture as ModelView[])[0], sizeBytes: 400e6 };

describe("what a model needs in memory", () => {
  it("uses the measured peak when Compare reported one", () => {
    expect(memoryNeed({ ...model, peakBytes: 410e6 }, 2e9)).toEqual({ bytes: 410e6, measured: true, warn: false });
  });

  it("falls back to the file size as a floor when not measured", () => {
    expect(memoryNeed(model, 2e9)).toEqual({ bytes: 400e6, measured: false, warn: false });
  });

  it("warns only when the need is above known free RAM", () => {
    expect(memoryNeed(model, 300e6).warn).toBe(true);
    expect(memoryNeed({ ...model, peakBytes: 500e6 }, 450e6).warn).toBe(true);
    expect(memoryNeed(model, 400e6).warn).toBe(false);
    expect(memoryNeed(model, null).warn).toBe(false);
  });
});
