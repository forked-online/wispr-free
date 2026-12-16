import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { activateModel, ApiError, cancelDownload, deleteModel, downloadModel, listModels, onDownloadProgress, storageUsed, type DownloadProgress, type ModelView } from "./api";
import modelFixture from "../fixtures/model-view.json";
import errorFixture from "../fixtures/api-error.json";
import progressFixture from "../fixtures/download-progress.json";

const models = [
  {
    id: "parakeet-tdt-0-6b-v2-int8", tier: "high", languages: ["en"], license: "CC-BY-4.0",
    attribution: "NVIDIA Parakeet TDT 0.6B v2, CC-BY-4.0 (https://huggingface.co/nvidia/parakeet-tdt-0.6b-v2), converted to ONNX and int8-quantized by k2-fsa/sherpa-onnx.",
    sizeBytes: 661288526, state: "notDownloaded", recommended: false,
  },
  {
    id: "parakeet-tdt-110m-int8", tier: "standard", languages: ["en"], license: "CC-BY-4.0",
    attribution: "NVIDIA Parakeet TDT 110M, CC-BY-4.0 (https://huggingface.co/nvidia/parakeet-tdt_ctc-110m), converted to ONNX and int8-quantized by k2-fsa/sherpa-onnx.",
    sizeBytes: 136490421, state: "notDownloaded", recommended: false,
  },
  {
    id: "moonshine-tiny-en-v2", tier: "lite", languages: ["en"], license: "MIT",
    attribution: "Moonshine tiny-en by Useful Sensors, Inc. (dba Moonshine AI), MIT.",
    sizeBytes: 44243206, state: "notDownloaded", recommended: true,
  },
] satisfies ModelView[];
const apiError = { kind: "checksum", message: "checksum mismatch" } satisfies ApiError;
const progress = { id: "moonshine-tiny-en-v2", doneBytes: 30, totalBytes: 100 } satisfies DownloadProgress;

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));

describe("typed model API", () => {
  beforeEach(() => vi.clearAllMocks());

  it("uses the Tauri command names and arguments", async () => {
    vi.mocked(invoke).mockResolvedValue([]);
    await listModels();
    await downloadModel("moonshine-tiny-en-v2");
    await cancelDownload();
    await activateModel("moonshine-tiny-en-v2");
    await deleteModel("moonshine-tiny-en-v2");
    await storageUsed();
    expect(vi.mocked(invoke).mock.calls.map(([command]) => command)).toEqual([
      "list_models", "download_model", "cancel_download", "activate_model", "delete_model", "storage_used",
    ]);
  });

  it("keeps the shared contract fixtures type checked", () => {
    expect(modelFixture).toEqual(models);
    expect(errorFixture).toEqual(apiError);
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
