import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { describe, expect, it, vi } from "vitest";
import * as api from "./api";
import type { ApiError, HfPreview, ModelState, ModelView, SystemStatus } from "./api";
import App from "./App";
import { Models } from "./Models";
import { engineName, languageName, modelInfo } from "./copy";
import { fakePhone, HIGH, KOKORO, LITE, STANDARD, VOICE } from "./testing";

vi.mock("./api", { spy: true });
vi.mock("@tauri-apps/api/core", { spy: true });

async function openModels(states?: Record<string, ModelState>, status?: Partial<SystemStatus>, beforeOpen?: (phone: ReturnType<typeof fakePhone>) => void, tab: string | null = "Add a model") {
  const phone = fakePhone(status, states);
  render(<App />);
  const enter = await screen.findByRole("button", { name: "See all models" });
  beforeOpen?.(phone);
  fireEvent.click(enter);
  await screen.findByRole("heading", { level: 1, name: "Speech models" });
  if (tab) fireEvent.click(screen.getByRole("tab", { name: tab }));
  return phone;
}
const card = (name: string) => {
  const article = screen.getByRole("article", { name });
  const details = article.querySelector("details");
  if (details && !details.open) fireEvent.click(details.querySelector("summary")!);
  return within(article);
};
const buttons = (name: string) => card(name).queryAllByRole("button").map((button) => button.textContent);
const press = (name: string, button: string | RegExp) => fireEvent.click(card(name).getByRole("button", { name: button }));

describe("compact Models screen", () => {
  it("defaults to Add a model without downloads and opens catalog there", async () => {
    const phone = fakePhone(undefined, {});
    const download = { running: null, result: null, start: vi.fn(), cancel: vi.fn(), stopLeftover: vi.fn(), dismiss: vi.fn() };
    render(<Models setup={{ status: phone.status, models: phone.models, storageBytes: 0 }} download={download}
      refresh={async () => undefined} onBack={() => undefined} />);
    expect(screen.getByRole("tab", { name: "Add a model" }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getByText("From our catalog")).toBeTruthy();
    await waitFor(() => expect(api.refreshCatalog).toHaveBeenCalledOnce());
  });

  it("defaults to My models with a downloaded model and opens only the active row", async () => {
    await openModels({ [LITE]: "active", [STANDARD]: "ready" }, undefined, undefined, null);
    expect(screen.getByRole("tab", { name: "My models" }).getAttribute("aria-selected")).toBe("true");
    const active = screen.getByRole("article", { name: /Light/ });
    expect(active.querySelector("details")?.open).toBe(true);
    const ready = screen.getByRole("article", { name: /Balanced/ });
    expect(ready.querySelector("details")?.open).toBe(false);
  });

  it("opens the fixed model search target from Add a model", async () => {
    await openModels();
    fireEvent.click(screen.getByRole("button", { name: "Find models that work" }));
    expect(api.openSettings).toHaveBeenCalledWith("modelSearch");
  });

  it("keeps a row open during a download and shows progress in its summary", async () => {
    const phone = await openModels();
    const row = screen.getByRole("article", { name: "Balanced" }).querySelector("details")!;
    expect(row.open).toBe(false);
    fireEvent.click(row.querySelector("summary")!);
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(STANDARD, true));
    await phone.progress({ id: STANDARD, doneBytes: 50, totalBytes: 100 });
    expect(row.open).toBe(true);
    expect(row.querySelector("summary")?.textContent).toContain("50% downloaded");
    fireEvent.click(row.querySelector("summary")!);
    expect(row.open).toBe(true);
  });

  it("says so when the browser doesn't open for the model search", async () => {
    await openModels();
    vi.mocked(api.openSettings).mockRejectedValueOnce({ kind: "platform", message: "no browser" });
    fireEvent.click(screen.getByRole("button", { name: "Find models that work" }));
    expect(await screen.findByText(/The browser didn’t open/)).toBeTruthy();
  });
});

describe("the model library", () => {
  it("shows what each model is and the actions its state allows", async () => {
    await openModels({ [LITE]: "active", [STANDARD]: "ready" });
    expect(buttons("Light")).toEqual(["Delete"]);
    expect(card("Light").getByText("In use")).toBeTruthy();
    expect(card("Light").getByText("Best for your phone")).toBeTruthy();
    expect(buttons("Balanced")).toEqual(["Use this one", "Delete"]);
    expect(buttons("Most accurate")).toEqual(["Download"]);
    for (const text of ["Parakeet TDT 0.6B v2", "661 MB", "English", "CC-BY-4.0"]) {
      expect(card("Most accurate").getByText(text)).toBeTruthy();
    }
    expect(screen.getAllByText(/44 MB/).length).toBeGreaterThan(0);
  });

  it("marks models still being tested", async () => {
    await openModels();
    for (const name of ["Hindi", "Tamil", "Many languages"]) {
      expect(card(name).getByText("Testing")).toBeTruthy();
    }
    for (const name of ["Light", "Balanced", "Most accurate"]) {
      expect(card(name).queryByText("Testing")).toBeNull();
    }
  });

  it("filters the list by language", async () => {
    await openModels();
    const shown = () => screen.getAllByRole("article").map((article) => within(article).getByRole("heading").textContent);
    const filter = within(screen.getByRole("group", { name: "Language" }));
    expect(filter.getByRole("button", { name: "All languages" }).getAttribute("aria-pressed")).toBe("true");
    expect(shown()).toHaveLength(10);
    fireEvent.click(filter.getByRole("button", { name: "Hindi" }));
    expect(filter.getByRole("button", { name: "Hindi" }).getAttribute("aria-pressed")).toBe("true");
    expect(shown()).toEqual(["Hindi", "Many languages", "TinyASR Hindi"]);
    fireEvent.click(filter.getByRole("button", { name: "Tamil" }));
    expect(shown()).toEqual(["Tamil", "Many languages", "TinyASR South Indian"]);
    fireEvent.click(filter.getByRole("button", { name: "English" }));
    expect(shown()).toEqual(["Most accurate", "Balanced", "Light", "Many languages", "TinyASR English"]);
    fireEvent.click(filter.getByRole("button", { name: "All languages" }));
    expect(shown()).toHaveLength(10);
  });

  it("asks before deleting the active model and does not switch to another", async () => {
    const phone = await openModels({ [LITE]: "active", [STANDARD]: "ready" });
    let used = 44243206;
    vi.mocked(api.storageUsed).mockImplementation(async () => used);
    vi.mocked(api.deleteModel).mockImplementation(async (id) => {
      phone.setState(id, "notDownloaded");
      used = 0;
    });
    press("Light", "Delete");
    expect(card("Light").getByText(/stops dictation until you choose another model/)).toBeTruthy();
    expect(card("Light").getByText(/frees 44 MB/)).toBeTruthy();
    expect(api.deleteModel).not.toHaveBeenCalled();
    press("Light", "Keep it");
    expect(buttons("Light")).toEqual(["Delete"]);
    press("Light", "Delete");
    press("Light", "Delete model");
    await waitFor(() => expect(buttons("Light")).toEqual(["Download"]));
    expect(api.deleteModel).toHaveBeenCalledWith(LITE);
    expect(card("Balanced").getByText("On your phone")).toBeTruthy();
    expect(card("Balanced").queryByText("In use")).toBeNull();
    await waitFor(() => expect(screen.getAllByText(/0 MB used/).length).toBeGreaterThan(0));
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(await screen.findByRole("heading", { level: 1, name: "No speech model yet" })).toBeTruthy();
  });

  it("deletes the only model on the phone", async () => {
    const phone = await openModels({ [LITE]: "active" });
    vi.mocked(api.deleteModel).mockImplementation(async (id) => phone.setState(id, "notDownloaded"));
    press("Light", "Delete");
    press("Light", "Delete model");
    await waitFor(() => expect(buttons("Light")).toEqual(["Download"]));
    fireEvent.click(screen.getByRole("button", { name: "Back" }));
    expect(await screen.findByRole("heading", { level: 1, name: "No speech model yet" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Choose a model" })).toBeTruthy();
  });

  it("uses the list's name for a model it has no words for, and its own words first", () => {
    const fetched = { ...fakePhone().models[0]!, id: "new-model", tier: "lite" as api.Tier, name: "Fetched name" };
    expect(modelInfo(fetched).name).toBe("Fetched name");
    const known = { ...fakePhone().models[0]!, id: "indicconformer-hi-ctc-int8", name: "Other" };
    expect(modelInfo(known).name).toBe("Hindi");
  });

  it("keeps its words for a model's own kind when a list reuses the id for the other", () => {
    const [speech, voice] = [LITE, VOICE].map((id) => fakePhone().models.find((model) => model.id === id)!);
    expect(modelInfo({ ...speech!, kind: "tts", name: "Reused voice" }))
      .toEqual({ name: "Reused voice", exactName: "Reused voice", description: "" });
    expect(modelInfo({ ...speech!, kind: "tts" }).name).toBe(LITE);
    expect(modelInfo({ ...voice!, kind: "stt", name: "Reused speech model" }).name).toBe("Reused speech model");
    expect(modelInfo(speech!).name).toBe("Light");
    expect(modelInfo(voice!).name).toBe("Supertonic");
  });

  it("falls back to the id for a model it has no words for", () => {
    const model = { ...fakePhone().models[0]!, id: "new-model", tier: "huge" as api.Tier };
    expect(modelInfo(model).name).toBe("new-model");
  });

  it("shows progress and allows only one download at a time", async () => {
    const phone = await openModels();
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(STANDARD, true));
    expect(api.keepScreenOn).toHaveBeenCalledWith(true);
    await phone.progress({ id: STANDARD, doneBytes: 34122605, totalBytes: 136490421 });
    expect((card("Balanced").getByRole("progressbar") as HTMLProgressElement).value).toBe(34122605);
    expect(card("Balanced").getByText("34 MB of 136 MB")).toBeTruthy();
    expect((card("Most accurate").getByRole("button") as HTMLButtonElement).disabled).toBe(true);
  });

  it("turns the screen lock back on after success", async () => {
    const phone = await openModels();
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalled());
    phone.setState(STANDARD, "ready");
    await phone.finishDownload();
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
    expect(buttons("Balanced")).toEqual(["Use this one", "Delete"]);
  });

  it("cancels without calling it an error", async () => {
    const phone = await openModels();
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalled());
    press("Balanced", "Cancel download");
    expect(api.cancelDownload).toHaveBeenCalledOnce();
    await phone.failDownload("cancelled");
    expect(card("Balanced").getByText("Download stopped.")).toBeTruthy();
    expect(buttons("Balanced")).toEqual(["Download"]);
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
  });

  it.each<[ApiError["kind"], RegExp]>([
    ["network", /internet/], ["checksum", /damaged/], ["storage", /space/], ["internal", /went wrong/],
  ])("explains a %s failure and keeps the model in use", async (kind, words) => {
    const phone = await openModels();
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalled());
    await phone.failDownload(kind);
    expect(card("Balanced").getByText(words).textContent).toContain("Light still works");
    expect(card("Light").getByText("In use")).toBeTruthy();
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
  });

  it("downloads even when the screen can't be kept on", async () => {
    await openModels();
    vi.mocked(api.keepScreenOn).mockRejectedValue({ kind: "internal", message: "no window" });
    const logged = vi.spyOn(console, "error").mockImplementation(() => undefined);
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalled());
    expect(logged).toHaveBeenCalled();
  });

  it("explains a download left over from before a reload and can stop it", async () => {
    const phone = await openModels();
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalled());
    await phone.failDownload("busy");
    expect(card("Balanced").getByText(/still running/)).toBeTruthy();
    press("Balanced", "Stop that download");
    await waitFor(() => expect(api.cancelDownload).toHaveBeenCalledOnce());
  });

  it("checks the free space first", async () => {
    await openModels({ [LITE]: "active" }, { freeBytes: 661288526 });
    press("Most accurate", /Download/);
    expect(await card("Most accurate").findByText(/needs about 727 MB free/)).toBeTruthy();
    expect(api.downloadModel).not.toHaveBeenCalled();
  });

  it("downloads when the free space is unknown", async () => {
    await openModels({ [LITE]: "active" }, { freeBytes: null });
    press("Most accurate", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(HIGH, true));
  });

  it("switches to another model", async () => {
    const phone = await openModels({ [LITE]: "active", [STANDARD]: "ready" });
    vi.mocked(api.activateModel).mockImplementation(async () => {
      phone.setState(LITE, "ready");
      phone.setState(STANDARD, "active");
    });
    press("Balanced", "Use this one");
    expect(await card("Balanced").findByText("In use")).toBeTruthy();
    expect(buttons("Light")).toEqual(["Use this one", "Delete"]);
  });

  it("deletes only after a confirmation that names the space", async () => {
    const phone = await openModels({ [LITE]: "active", [STANDARD]: "ready" });
    vi.mocked(api.deleteModel).mockImplementation(async (id) => phone.setState(id, "notDownloaded"));
    press("Balanced", "Delete");
    expect(card("Balanced").getByText(/frees 136 MB/)).toBeTruthy();
    expect(api.deleteModel).not.toHaveBeenCalled();
    press("Balanced", "Keep it");
    expect(buttons("Balanced")).toEqual(["Use this one", "Delete"]);
    press("Balanced", "Delete");
    press("Balanced", "Delete model");
    await waitFor(() => expect(buttons("Balanced")).toEqual(["Download"]));
    expect(api.deleteModel).toHaveBeenCalledWith(STANDARD);
  });

  it("explains a failed delete", async () => {
    await openModels({ [LITE]: "active", [STANDARD]: "ready" });
    vi.mocked(api.deleteModel).mockRejectedValue({ kind: "internal", message: "disk busy" });
    press("Balanced", "Delete");
    press("Balanced", "Delete model");
    expect(await card("Balanced").findByText(/went wrong/)).toBeTruthy();
  });
});

describe("the model tabs", () => {
  const tab = (name: string) => screen.getByRole("tab", { name });
  const headings = () => screen.queryAllByRole("article").map((article) => within(article).getByRole("heading").textContent);

  it("opens on Add a model, which asks GitHub for a newer list once, then lists again", async () => {
    await openModels();
    expect(tab("Add a model").getAttribute("aria-selected")).toBe("true");
    await waitFor(() => expect(api.refreshCatalog).toHaveBeenCalledOnce());
    await waitFor(() => expect(vi.mocked(api.listModels).mock.calls.length).toBeGreaterThan(1));
    expect(screen.getByText(/contacts GitHub/)).toBeTruthy();
    expect(screen.queryByText(/Couldn’t refresh/)).toBeNull();
  });

  it("does not contact GitHub on My models", async () => {
    await openModels({ [LITE]: "active", [STANDARD]: "ready" }, undefined, undefined, "My models");
    expect(api.refreshCatalog).not.toHaveBeenCalled();
    fireEvent.click(tab("Add a model"));
    await waitFor(() => expect(api.refreshCatalog).toHaveBeenCalledOnce());
    fireEvent.click(tab("My models"));
    expect(tab("My models").getAttribute("aria-selected")).toBe("true");
    expect(headings()).toEqual(["Balanced", "Light"]);
    fireEvent.click(tab("Add a model"));
    await waitFor(() => expect(api.refreshCatalog).toHaveBeenCalledTimes(2));
  });

  it("keeps a downloaded model the catalog dropped in My models only", async () => {
    const phone = fakePhone(undefined, { [LITE]: "active" });
    phone.models = phone.models.map((model) => (model.id === LITE ? { ...model, inCatalog: false } : model));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "See all models" }));
    await screen.findByRole("tab", { name: "My models" });
    fireEvent.click(tab("Add a model"));
    expect(headings()).not.toContain("Light");
    fireEvent.click(tab("My models"));
    expect(headings()).toEqual(["Light"]);
    expect(buttons("Light")).toEqual(["Delete"]);
  });

  it("says when nothing is downloaded yet", async () => {
    const phone = fakePhone(undefined, {});
    const download = { running: null, result: null, start: vi.fn(), cancel: vi.fn(), stopLeftover: vi.fn(), dismiss: vi.fn() };
    render(<Models setup={{ status: phone.status, models: phone.models, storageBytes: 0 }} download={download}
      refresh={async () => undefined} onBack={() => undefined} />);
    expect(screen.getByRole("tab", { name: "Add a model" }).getAttribute("aria-selected")).toBe("true");
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    expect(headings()).toEqual([]);
    expect(screen.getByText(/No models on your phone yet/)).toBeTruthy();
  });

  it("refreshes on request and quietly keeps the last list when that fails", async () => {
    await openModels();
    await waitFor(() => expect(api.refreshCatalog).toHaveBeenCalledOnce());
    vi.mocked(api.refreshCatalog).mockRejectedValue({ kind: "network", message: "offline" });
    vi.spyOn(console, "error").mockImplementation(() => undefined);
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    expect(await screen.findByText(/Couldn’t refresh/)).toBeTruthy();
    expect(api.refreshCatalog).toHaveBeenCalledTimes(2);
    expect(headings()).toHaveLength(10);
  });
});

describe("compare on your phone", () => {
  const run = {
    audioMs: 3200,
    rows: [
      { outcome: "measured", id: STANDARD, text: "hello there", loadMs: 900, transcribeMs: 1240, peakBytes: 312e6 },
      { outcome: "failed", id: LITE },
    ],
  } satisfies api.CompareRun;

  async function openCompare(states: Record<string, ModelState> = { [LITE]: "active", [STANDARD]: "ready" }) {
    const phone = await openModels(states);
    vi.mocked(api.compareRecord).mockResolvedValue();
    vi.mocked(api.compareCancel).mockResolvedValue();
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    return phone;
  }

  it("records one sentence, runs every downloaded model and shows the results", async () => {
    const phone = await openCompare();
    vi.mocked(api.compareRun).mockResolvedValue(run);
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    await waitFor(() => expect(api.compareRecord).toHaveBeenCalledOnce());
    fireEvent.click(await screen.findByRole("button", { name: "Stop and compare" }));
    await waitFor(() => expect(api.compareRun).toHaveBeenCalledWith([STANDARD, LITE]));
    const row = within(await screen.findByRole("article", { name: "Balanced" }));
    for (const text of ["hello there", "1.2 s", "312 MB"]) expect(row.getByText(text)).toBeTruthy();
    expect(within(screen.getByRole("article", { name: "Light" })).getByText("This model failed.")).toBeTruthy();
    vi.mocked(api.activateModel).mockImplementation(async (id) => phone.setState(id, "active"));
    fireEvent.click(row.getByRole("button", { name: "Use this one" }));
    await waitFor(() => expect(api.activateModel).toHaveBeenCalledWith(STANDARD));
    expect(screen.getByRole("button", { name: "Record again" })).toBeTruthy();
  });

  it("stops by itself after 15 seconds", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await openCompare();
      vi.mocked(api.compareRun).mockResolvedValue(run);
      fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
      await waitFor(() => expect(api.compareRecord).toHaveBeenCalledOnce());
      expect(api.compareRun).not.toHaveBeenCalled();
      await act(async () => { vi.advanceTimersByTime(15_000); });
      await waitFor(() => expect(api.compareRun).toHaveBeenCalledOnce());
    } finally {
      vi.useRealTimers();
    }
  });

  it("cancels a recording or a running comparison", async () => {
    await openCompare();
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(api.compareCancel).toHaveBeenCalledOnce());
    expect(api.compareRun).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Record a sentence" })).toBeTruthy();

    let finish: (value: api.CompareRun) => void = () => undefined;
    vi.mocked(api.compareRun).mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stop and compare" }));
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(api.compareCancel).toHaveBeenCalledTimes(2));
    await act(async () => finish({ audioMs: 3200, rows: [{ outcome: "skipped", id: STANDARD }, { outcome: "skipped", id: LITE }] }));
    expect(within(screen.getByRole("article", { name: "Balanced" })).getByText("Cancelled.")).toBeTruthy();
  });

  it.each([
    ["another tab", () => fireEvent.click(screen.getByRole("tab", { name: "My models" }))],
    ["the other kind", () => fireEvent.click(screen.getByRole("button", { name: "Text to speech" }))],
  ] as const)("drops a recording that starts only after leaving to %s", async (_, leave) => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await openCompare({ [LITE]: "active", [VOICE]: "active" });
      let started: () => void = () => undefined;
      vi.mocked(api.compareRecord).mockImplementation(() => new Promise((resolve) => { started = resolve; }));
      fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
      leave();
      expect(api.compareCancel).toHaveBeenCalledOnce();
      // That cancel may have reached the phone before the recording did.
      await act(async () => started());
      expect(api.compareCancel).toHaveBeenCalledTimes(2);
      await act(async () => { vi.advanceTimersByTime(15_000); });
      expect(api.compareRun).not.toHaveBeenCalled();
      expect(api.keepScreenOn).not.toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });

  it("a recording left behind does not cancel a newer one", async () => {
    await openCompare();
    const started: (() => void)[] = [];
    vi.mocked(api.compareRecord).mockImplementation(() => new Promise((resolve) => { started.push(resolve); }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    await act(async () => started[1]?.());
    await act(async () => started[0]?.());
    expect(api.compareCancel).toHaveBeenCalledOnce();
    expect(screen.getByRole("button", { name: "Stop and compare" })).toBeTruthy();
  });

  it("opens the microphone once however often Record is pressed", async () => {
    await openCompare();
    vi.mocked(api.compareRecord).mockReturnValue(new Promise(() => undefined));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    expect(api.compareRecord).toHaveBeenCalledOnce();
  });

  it("compares nothing when cancelled just before the comparison starts", async () => {
    await openCompare();
    let ready: () => void = () => undefined;
    vi.mocked(api.keepScreenOn).mockImplementationOnce(() => new Promise((resolve) => { ready = resolve; }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stop and compare" }));
    fireEvent.click(await screen.findByRole("button", { name: "Cancel" }));
    await act(async () => ready());
    expect(api.compareRun).not.toHaveBeenCalled();
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
    expect(screen.getByRole("button", { name: "Record a sentence" })).toBeTruthy();
  });

  it("needs a downloaded model and the microphone", async () => {
    const phone = await openCompare({ [LITE]: "active" });
    phone.setState(LITE, "notDownloaded");
    fireEvent.click(screen.getByRole("tab", { name: "Add a model" }));
    await waitFor(() => expect(card("Light").queryByText("In use")).toBeNull());
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    expect((screen.getByRole("button", { name: "Record a sentence" }) as HTMLButtonElement).disabled).toBe(true);

    const other = await openCompare({ [LITE]: "active" });
    expect((screen.getByRole("button", { name: "Record a sentence" }) as HTMLButtonElement).disabled).toBe(false);
    other.status.microphone = "denied";
    await other.comeBack();
    await waitFor(() => expect(screen.getByText(/Allow the microphone/)).toBeTruthy());
    expect((screen.getByRole("button", { name: "Record a sentence" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("shows a measured time on the model card", async () => {
    const phone = fakePhone(undefined, { [LITE]: "active" });
    phone.models = phone.models.map((model) => (model.id === LITE ? { ...model, measuredMs: 940 } : model));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "See all models" }));
    fireEvent.click(await screen.findByRole("tab", { name: "Add a model" }));
    expect(await card("Light").findByText("0.9 s on your phone")).toBeTruthy();
    expect(card("Balanced").queryByText(/on your phone$/)).toBeNull();
  });
});

describe("comparing voices on your phone", () => {
  const measured = (id: string, numbers: Partial<Extract<api.TtsCompareRow, { outcome: "measured" }>> = {}) =>
    ({ outcome: "measured", id, loadMs: 384, ttfaMs: 233, synthMs: 1200, audioMs: 15_000, peakBytes: 219e6, hasSample: true, ...numbers }) satisfies api.TtsCompareRow;
  const result = (name: string) => within(screen.getByRole("article", { name }));
  const runButton = () => screen.getByRole("button", { name: /^Run (benchmark|again)$/ }) as HTMLButtonElement;

  async function openVoices(states: Record<string, ModelState> = { [LITE]: "active", [VOICE]: "active", [KOKORO]: "ready" }) {
    const phone = await openModels(states, undefined, undefined, "Compare");
    fireEvent.click(screen.getByRole("button", { name: "Text to speech" }));
    return phone;
  }

  async function runWith(...rows: api.TtsCompareRow[]) {
    vi.mocked(api.ttsCompareRun).mockResolvedValue({ rows });
    fireEvent.click(runButton());
    await screen.findByRole("button", { name: "Run again" });
  }

  it("runs every downloaded voice and shows speed, first audio, load time and memory", async () => {
    const phone = await openVoices();
    expect(screen.getByText(/no microphone needed/i)).toBeTruthy();
    phone.models = phone.models.map((model) => (model.id === VOICE ? { ...model, peakBytes: 219e6 } : model));
    await runWith(measured(VOICE), measured(KOKORO, { synthMs: 16_350, ttfaMs: 2833, loadMs: 1097, peakBytes: null }));
    expect(api.ttsCompareRun).toHaveBeenCalledWith([VOICE, KOKORO]);
    expect(api.compareRecord).not.toHaveBeenCalled();
    for (const text of ["0.08× — 12× faster than speech", "0.2 s", "0.4 s", "219 MB"]) {
      expect(result("Supertonic").getByText(text)).toBeTruthy();
    }
    expect(result("Kokoro").getByText(/^1\.09× — slower than speech/)).toBeTruthy();
    expect(result("Kokoro").queryByText("Peak memory")).toBeNull();
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false]]);
    expect(api.listModels).toHaveBeenCalledTimes(2);
  });

  it("works with a single voice, but not with none", async () => {
    await openVoices({ [LITE]: "active", [VOICE]: "ready" });
    expect(runButton().disabled).toBe(false);
    await runWith(measured(VOICE));
    expect(api.ttsCompareRun).toHaveBeenCalledWith([VOICE]);
    vi.mocked(api.activateModel).mockResolvedValue();
    fireEvent.click(result("Supertonic").getByRole("button", { name: "Use this one" }));
    await waitFor(() => expect(api.activateModel).toHaveBeenCalledWith(VOICE));
    await openVoices({ [LITE]: "active" });
    expect(runButton().disabled).toBe(true);
  });

  it("says which voices failed or were cancelled, and only plays measured ones", async () => {
    await openVoices();
    await runWith({ outcome: "failed", id: VOICE }, { outcome: "skipped", id: KOKORO });
    expect(result("Supertonic").getByText("This voice failed.")).toBeTruthy();
    expect(result("Kokoro").getByText("Cancelled.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Play/ })).toBeNull();
  });

  it("does not invent a speed for a voice without any audio", async () => {
    await openVoices();
    await runWith(measured(VOICE, { audioMs: 0 }));
    expect(result("Supertonic").getByText("unknown")).toBeTruthy();
  });

  it("explains a run that didn't finish and can try again", async () => {
    await openVoices();
    vi.mocked(api.ttsCompareRun).mockRejectedValue({ kind: "internal", message: "x" });
    fireEvent.click(runButton());
    expect(await screen.findByText("The comparison didn’t finish. Try again.")).toBeTruthy();
    expect(runButton().disabled).toBe(false);
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
  });

  it("cancels while running", async () => {
    await openVoices();
    let finish: (run: api.TtsCompareRun) => void = () => undefined;
    vi.mocked(api.ttsCompareRun).mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
    expect(screen.queryByRole("button", { name: "Cancel" })).toBeNull();
    fireEvent.click(runButton());
    await waitFor(() => expect(api.ttsCompareRun).toHaveBeenCalledOnce());
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(api.ttsCompareCancel).toHaveBeenCalledOnce());
    await act(async () => finish({ rows: [measured(VOICE, { hasSample: false }), { outcome: "skipped", id: KOKORO }] }));
    // Cancelling wipes the samples, but the numbers count.
    expect(result("Supertonic").getByText("0.08× — 12× faster than speech")).toBeTruthy();
    expect(result("Supertonic").getByText("Its sample wasn’t kept.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Play sample" })).toBeNull();
    expect(result("Kokoro").getByText("Cancelled.")).toBeTruthy();
  });

  it("plays a sample, stops it, and goes back to Play when it was heard", async () => {
    await openVoices();
    await runWith(measured(VOICE), measured(KOKORO));
    const heard: Record<string, (played: boolean) => void> = {};
    vi.mocked(api.ttsComparePlay).mockImplementation((id) => new Promise((resolve) => { heard[id] = resolve; }));
    const button = (name: string) => result(name).getByRole("button", { name: /sample$/ });

    fireEvent.click(button("Supertonic"));
    expect(api.ttsComparePlay).toHaveBeenLastCalledWith(VOICE);
    expect(button("Supertonic").textContent).toBe("Stop sample");
    // Another one takes over; the end of the first must not reset it.
    fireEvent.click(button("Kokoro"));
    await act(async () => heard[VOICE]?.(true));
    expect(button("Supertonic").textContent).toBe("Play sample");
    expect(button("Kokoro").textContent).toBe("Stop sample");

    fireEvent.click(button("Kokoro"));
    expect(api.ttsCompareStop).toHaveBeenLastCalledWith({ keep: true });
    await act(async () => heard[KOKORO]?.(true));
    expect(button("Kokoro").textContent).toBe("Play sample");

    fireEvent.click(button("Kokoro"));
    await act(async () => heard[KOKORO]?.(true));
    expect(button("Kokoro").textContent).toBe("Play sample");
  });

  it("keeps Play when the sound failed, and drops it when the sample is gone", async () => {
    await openVoices();
    await runWith(measured(VOICE), measured(KOKORO));
    const play = () => fireEvent.click(result("Supertonic").getByRole("button", { name: "Play sample" }));
    vi.mocked(api.ttsComparePlay).mockRejectedValueOnce({ kind: "internal", message: "no output" });
    play();
    expect(await screen.findByText("The sample didn’t play. Try again.")).toBeTruthy();
    vi.mocked(api.ttsComparePlay).mockResolvedValueOnce(false);
    play();
    expect(await screen.findByText("That sample is gone. Run the benchmark again to hear it.")).toBeTruthy();
    expect(result("Supertonic").queryByRole("button", { name: /sample$/ })).toBeNull();
    expect(result("Kokoro").getByRole("button", { name: "Play sample" })).toBeTruthy();
  });

  it("a sample cut off by a new run is no problem to report", async () => {
    await openVoices();
    await runWith(measured(VOICE));
    let answer: (played: boolean) => void = () => undefined;
    vi.mocked(api.ttsComparePlay).mockImplementation(() => new Promise((resolve) => { answer = resolve; }));
    fireEvent.click(result("Supertonic").getByRole("button", { name: "Play sample" }));
    await runWith(measured(VOICE));
    expect(result("Supertonic").getByRole("button", { name: /sample$/ }).textContent).toBe("Play sample");
    await act(async () => answer(false)); // the run overtook it
    expect(screen.queryByText(/That sample is gone/)).toBeNull();
    expect(result("Supertonic").getByRole("button", { name: "Play sample" })).toBeTruthy();
  });

  async function hidePage() {
    const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
    const state = vi.spyOn(document, "visibilityState", "get").mockReturnValue("hidden");
    await act(async () => { document.dispatchEvent(new Event("visibilitychange")); });
    hidden.mockRestore();
    state.mockRestore();
  }

  it("drops the samples when the app is left, and keeps the numbers", async () => {
    const phone = await openVoices();
    await runWith(measured(VOICE), measured(KOKORO));
    vi.mocked(api.ttsComparePlay).mockReturnValue(new Promise(() => undefined));
    fireEvent.click(result("Supertonic").getByRole("button", { name: "Play sample" }));
    await phone.comeBack();
    expect(screen.getByRole("button", { name: "Stop sample" })).toBeTruthy(); // still visible: nothing changes
    await hidePage();
    expect(screen.queryByRole("button", { name: /sample$/ })).toBeNull();
    expect(screen.getAllByText("Its sample wasn’t kept.")).toHaveLength(2);
    expect(result("Supertonic").getByText("0.08× — 12× faster than speech")).toBeTruthy();
    // The next run has samples again.
    await runWith(measured(VOICE));
    expect(screen.getByRole("button", { name: "Play sample" })).toBeTruthy();
  });

  it.each([
    ["leaving the app", hidePage],
    ["a cancel", async () => fireEvent.click(screen.getByRole("button", { name: "Cancel" }))],
  ] as const)("offers no sample when an answer crosses with %s", async (_, interrupt) => {
    await openVoices();
    let finish: (run: api.TtsCompareRun) => void = () => undefined;
    vi.mocked(api.ttsCompareRun).mockImplementation(() => new Promise((resolve) => { finish = resolve; }));
    fireEvent.click(runButton());
    await waitFor(() => expect(api.ttsCompareRun).toHaveBeenCalledOnce());
    await interrupt();
    await act(async () => finish({ rows: [measured(VOICE)] }));
    expect(result("Supertonic").getByText("Its sample wasn’t kept.")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Play sample" })).toBeNull();
  });

  it("tells the phone when the app is left, for a run that may not have reached it", async () => {
    await openVoices();
    vi.mocked(api.ttsCompareRun).mockReturnValue(new Promise(() => undefined));
    fireEvent.click(runButton());
    await waitFor(() => expect(api.ttsCompareRun).toHaveBeenCalledOnce());
    await hidePage();
    expect(vi.mocked(api.ttsCompareStop).mock.calls).toEqual([[]]);
    expect(api.ttsCompareCancel).not.toHaveBeenCalled();
  });

  it("an old speech-to-text comparison leaves the screen lock and the list to the voices", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active" }, undefined, undefined, "Compare");
    vi.mocked(api.compareRecord).mockResolvedValue();
    let finishSpeech: (run: api.CompareRun) => void = () => undefined;
    vi.mocked(api.compareRun).mockImplementation(() => new Promise((resolve) => { finishSpeech = resolve; }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stop and compare" }));
    await waitFor(() => expect(api.compareRun).toHaveBeenCalledOnce());
    fireEvent.click(screen.getByRole("button", { name: "Text to speech" }));
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false]]);
    vi.mocked(api.ttsCompareRun).mockReturnValue(new Promise(() => undefined));
    fireEvent.click(runButton());
    await waitFor(() => expect(api.ttsCompareRun).toHaveBeenCalledOnce());
    const lists = vi.mocked(api.listModels).mock.calls.length;
    await act(async () => finishSpeech({ audioMs: 1, rows: [] }));
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false], [true]]);
    expect(api.listModels).toHaveBeenCalledTimes(lists);
  });

  it("a recording dropped just before its comparison starts is not compared", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active" }, undefined, undefined, "Compare");
    vi.mocked(api.compareRecord).mockResolvedValue();
    vi.mocked(api.compareCancel).mockResolvedValue();
    let ready: () => void = () => undefined;
    vi.mocked(api.keepScreenOn).mockImplementationOnce(() => new Promise((resolve) => { ready = resolve; }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stop and compare" }));
    fireEvent.click(screen.getByRole("button", { name: "Text to speech" }));
    await act(async () => ready());
    expect(api.compareRun).not.toHaveBeenCalled();
    expect(api.compareCancel).toHaveBeenCalledOnce();
  });

  it.each([
    ["another tab", () => fireEvent.click(screen.getByRole("tab", { name: "My models" }))],
    ["the other kind", () => fireEvent.click(screen.getByRole("button", { name: "Speech to text" }))],
    ["another screen", () => fireEvent.click(screen.getByRole("button", { name: /Back/ }))],
  ] as const)("wipes the samples and ends a run on the way to %s", async (_, leave) => {
    await openVoices();
    await runWith(measured(VOICE));
    expect(api.ttsCompareStop).not.toHaveBeenCalled();
    vi.mocked(api.ttsCompareRun).mockReturnValue(new Promise(() => undefined));
    fireEvent.click(runButton());
    await waitFor(() => expect(api.ttsCompareRun).toHaveBeenCalledTimes(2));
    leave();
    await waitFor(() => expect(api.ttsCompareStop).toHaveBeenCalledOnce());
    expect(vi.mocked(api.ttsCompareStop).mock.calls).toEqual([[]]);
    expect(api.ttsCompareCancel).toHaveBeenCalledOnce();
  });

  it("a run left behind neither turns the screen lock on under a newer one nor refreshes", async () => {
    await openVoices();
    const finish: ((run: api.TtsCompareRun) => void)[] = [];
    vi.mocked(api.ttsCompareRun).mockImplementation(() => new Promise((resolve) => { finish.push(resolve); }));
    fireEvent.click(runButton());
    await waitFor(() => expect(finish).toHaveLength(1));
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    // Leaving gives the screen lock back at once, for nobody else will.
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false]]);
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    fireEvent.click(runButton());
    await waitFor(() => expect(finish).toHaveLength(2));
    const lists = vi.mocked(api.listModels).mock.calls.length;

    await act(async () => finish[0]?.({ rows: [measured(VOICE)] }));
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false], [true]]);
    expect(api.listModels).toHaveBeenCalledTimes(lists);
    expect(screen.queryByRole("article")).toBeNull();

    await act(async () => finish[1]?.({ rows: [measured(VOICE)] }));
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false], [true], [false]]);
    expect(api.listModels).toHaveBeenCalledTimes(lists + 1);
  });

  it.each([
    ["left and opened again", hidePage],
    ["still hidden", async () => { vi.spyOn(document, "hidden", "get").mockReturnValue(true); }],
  ] as const)("starts nothing when the app was hidden before the run begins: %s", async (_, hide) => {
    await openVoices();
    let ready: () => void = () => undefined;
    vi.mocked(api.keepScreenOn).mockImplementationOnce(() => new Promise((resolve) => { ready = resolve; }));
    fireEvent.click(runButton());
    try {
      await hide();
      await act(async () => ready());
    } finally {
      vi.spyOn(document, "hidden", "get").mockRestore();
    }
    expect(api.ttsCompareRun).not.toHaveBeenCalled();
    expect(vi.mocked(api.keepScreenOn).mock.calls).toEqual([[true], [false]]);
    // Ready for another try.
    await runWith(measured(VOICE));
    expect(screen.getByRole("button", { name: "Play sample" })).toBeTruthy();
  });

  /** The real keepScreenOn, up to a phone that answers when told to. `sent` is what reached it. */
  function slowScreenLock() {
    vi.mocked(api.keepScreenOn).mockReset(); // back to the real one
    const sent: boolean[] = [];
    const answers: (() => void)[] = [];
    vi.mocked(invoke).mockImplementation((command, args) => {
      if (command !== "keep_screen_on") return Promise.reject(new Error(`unexpected ${command}`));
      sent.push((args as { on: boolean }).on);
      return new Promise((resolve) => { answers.push(() => resolve(undefined)); });
    });
    const answer = () => act(async () => { answers.shift()?.(); await new Promise((resolve) => setTimeout(resolve)); });
    return { sent, answer };
  }

  it("leaving while the screen lock is still turning on turns it off afterwards", async () => {
    await openVoices();
    const { sent, answer } = slowScreenLock();
    fireEvent.click(runButton());
    await waitFor(() => expect(sent).toEqual([true]));
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    await act(async () => { await new Promise((resolve) => setTimeout(resolve)); });
    expect(sent).toEqual([true]);
    await answer();
    expect(sent).toEqual([true, false]);
    await answer();
    expect(sent).toEqual([true, false]);
    expect(api.ttsCompareRun).not.toHaveBeenCalled();
  });

  it("a comparison started right after leaving another keeps the screen on", async () => {
    await openVoices();
    const { sent, answer } = slowScreenLock();
    vi.mocked(api.ttsCompareRun).mockResolvedValue({ rows: [measured(VOICE)] });
    fireEvent.click(runButton());
    await waitFor(() => expect(sent).toEqual([true]));
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    fireEvent.click(runButton());
    await answer();
    expect(sent).toEqual([true, false]);
    await answer();
    expect(sent).toEqual([true, false, true]);
    expect(api.ttsCompareRun).not.toHaveBeenCalled();
    await answer();
    expect(api.ttsCompareRun).toHaveBeenCalledOnce();
    expect(sent).toEqual([true, false, true, false]); // done
    await answer();
    expect(await screen.findByRole("button", { name: "Run again" })).toBeTruthy();
  });

  it("starts nothing when the screen closes before the run begins", async () => {
    await openVoices();
    let ready: () => void = () => undefined;
    vi.mocked(api.keepScreenOn).mockImplementationOnce(() => new Promise((resolve) => { ready = resolve; }));
    fireEvent.click(runButton());
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    await act(async () => ready());
    expect(api.ttsCompareRun).not.toHaveBeenCalled();
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
  });

  it("shows a benchmarked voice's speed, first audio and memory on its card", async () => {
    const phone = fakePhone(undefined, { [LITE]: "active", [VOICE]: "active" });
    phone.models = phone.models.map((model) => (model.id === VOICE
      ? { ...model, measuredMs: 1200, measuredAudioMs: 15_000, measuredTtfaMs: 233, peakBytes: 219e6 } : model));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "See all models" }));
    fireEvent.click(await screen.findByRole("button", { name: "Text to speech" }));
    const voice = card("Supertonic");
    expect(voice.getByText("12× faster than speech")).toBeTruthy();
    expect(voice.getByText("Starts speaking after 0.2 s on your phone")).toBeTruthy();
    expect(voice.getByText("about 219 MB, measured on your phone")).toBeTruthy();
    expect(voice.queryByText("Compare voices to measure it")).toBeNull();
    fireEvent.click(screen.getByRole("tab", { name: "Add a model" }));
    expect(card("Kokoro").queryByText(/than speech/)).toBeNull();
  });
});

describe("the resource panel", () => {
  const panel = () => within(screen.getByRole("group", { name: "Phone resources" }));

  it("starts as a one-line summary and opens the three meters", async () => {
    await openModels({ [LITE]: "active" });
    const strip = screen.getByRole("group", { name: "Phone resources" }) as HTMLDetailsElement;
    expect(strip.open).toBe(false);
    expect(strip.querySelectorAll("meter")).toHaveLength(3);
    fireEvent.click(strip.querySelector("summary")!);
    expect(strip.open).toBe(true);
    expect(strip.querySelectorAll("meter")).toHaveLength(3);
  });

  it("shows phone RAM, the app's RAM and storage", async () => {
    await openModels({ [LITE]: "active" }, { ramTotalBytes: 8e9, ramAvailableBytes: 3.2e9, appRamBytes: 310e6 });
    const strip = document.querySelector(".resource-strip summary")!;
    expect(strip.textContent).toContain("3.2 GB free");
    fireEvent.click(strip);
    expect(panel().getByText("3.2 GB free of 8.0 GB")).toBeTruthy();
    expect(panel().getByText("310 MB")).toBeTruthy();
    expect(panel().getAllByText(/44 MB used/).length).toBeGreaterThan(0);
  });

  it("says unknown instead of inventing numbers", async () => {
    await openModels({ [LITE]: "active" }, { ramTotalBytes: null, ramAvailableBytes: null, appRamBytes: null });
    fireEvent.click(document.querySelector(".resource-strip summary")!);
    expect(panel().getAllByText("unknown")).toHaveLength(2);
    expect(panel().queryAllByRole("meter")).toHaveLength(1);
  });

  it("refreshes every 3 s, never overlapping, and stops when the screen closes", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval"] });
    try {
      const phone = await openModels({ [LITE]: "active" }, { appRamBytes: 310e6 });
      fireEvent.click(document.querySelector(".resource-strip summary")!);
      const before = vi.mocked(api.systemStatus).mock.calls.length;
      phone.status.appRamBytes = 420e6;
      await act(async () => { vi.advanceTimersByTime(3000); });
      expect(await panel().findByText("420 MB")).toBeTruthy();
      expect(vi.mocked(api.systemStatus).mock.calls.length).toBe(before + 1);

      let answer: (status: SystemStatus) => void = () => {};
      vi.mocked(api.systemStatus).mockImplementation(() => new Promise((resolve) => { answer = resolve; }));
      await act(async () => { vi.advanceTimersByTime(9000); });
      expect(vi.mocked(api.systemStatus).mock.calls.length).toBe(before + 2);
      await act(async () => answer({ ...phone.status, appRamBytes: 500e6 }));

      fireEvent.click(screen.getByRole("button", { name: /back/i }));
      await screen.findByRole("button", { name: "See all models" });
      const closed = vi.mocked(api.systemStatus).mock.calls.length;
      await act(async () => { vi.advanceTimersByTime(30_000); });
      expect(vi.mocked(api.systemStatus).mock.calls.length).toBe(closed);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe("what each model needs", () => {
  it("shows download, disk and a memory floor until measured", async () => {
    await openModels({ [LITE]: "active" });
    expect(card("Most accurate").getByText("661 MB")).toBeTruthy();
    expect(card("Most accurate").getByText("727 MB")).toBeTruthy();
    expect(card("Most accurate").getByText("at least 661 MB")).toBeTruthy();
    // Compare runs only downloaded models, so only they get the hint.
    expect(card("Most accurate").queryByText("Compare models to measure it")).toBeNull();
    expect(card("Light").getByText("Compare models to measure it")).toBeTruthy();
  });

  it("shows the measured peak, and warns when free RAM is lower", async () => {
    const phone = fakePhone({ ramTotalBytes: 4e9, ramAvailableBytes: 300e6 }, { [LITE]: "active" });
    phone.models = phone.models.map((model) => (model.id === LITE ? { ...model, peakBytes: 120e6 } : model));
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "See all models" }));
    fireEvent.click(await screen.findByRole("tab", { name: "Add a model" }));
    expect(await card("Light").findByText("about 120 MB, measured on your phone")).toBeTruthy();
    expect(card("Light").queryByText(/may be slow/)).toBeNull();
    expect(card("Most accurate").getByText(
      "Your phone has 300 MB free; this model needs about 661 MB. It may be slow or close other apps.",
    )).toBeTruthy();
  });
});

describe("speech to text and text to speech", () => {
  const kind = (name: string) => screen.getByRole("button", { name });
  const showVoices = () => fireEvent.click(kind("Text to speech"));
  const headings = () => screen.queryAllByRole("article").map((article) => within(article).getByRole("heading").textContent);

  it("starts with speech to text and shows only the chosen kind", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active", [KOKORO]: "ready" });
    expect(kind("Speech to text").getAttribute("aria-pressed")).toBe("true");
    expect(headings()).toHaveLength(10);
    showVoices();
    expect(kind("Speech to text").getAttribute("aria-pressed")).toBe("false");
    expect(kind("Text to speech").getAttribute("aria-pressed")).toBe("true");
    expect(headings()).toEqual(["Supertonic", "Supertonic 3", "Kokoro"]);
    expect(screen.getByText(/^A voice reads text aloud/)).toBeTruthy();
    expect(screen.getByRole("group", { name: "Phone resources" })).toBeTruthy();
    fireEvent.click(screen.getByRole("tab", { name: "My models" }));
    expect(headings()).toEqual(["Supertonic", "Kokoro"]);
    fireEvent.click(kind("Speech to text"));
    expect(headings()).toEqual(["Light"]);
  });

  it("marks one model of each kind as in use", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active", [KOKORO]: "ready" });
    expect(card("Light").getByText("In use")).toBeTruthy();
    showVoices();
    expect(card("Supertonic").getByText("In use")).toBeTruthy();
    expect(card("Supertonic").getByText("Best for your phone")).toBeTruthy();
    expect(buttons("Kokoro")).toEqual(["Use this one", "Delete"]);
    expect(card("Kokoro").getByText("Testing")).toBeTruthy();
    expect(card("Supertonic").getByText("Compare voices to measure it")).toBeTruthy();
  });

  it("forgets the language filter with the kind", async () => {
    await openModels();
    fireEvent.click(within(screen.getByRole("group", { name: "Language" })).getByRole("button", { name: "Hindi" }));
    showVoices();
    expect(headings()).toHaveLength(3);
    expect(screen.queryByRole("group", { name: "Language" })).toBeNull();
    fireEvent.click(kind("Speech to text"));
    expect(headings()).toHaveLength(10);
  });

  it("says what deleting the voice in use stops", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active" });
    showVoices();
    press("Supertonic", "Delete");
    expect(card("Supertonic").getByText(/stops reading aloud until you choose another voice/)).toBeTruthy();
    expect(card("Supertonic").queryByText(/dictation/)).toBeNull();
  });

  it("names the voice that still works after a failed download, not the speech model", async () => {
    const phone = await openModels({ [LITE]: "active", [VOICE]: "active" });
    showVoices();
    press("Kokoro", /^Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(KOKORO, true));
    await phone.failDownload("network");
    expect(card("Kokoro").getByText(/internet/).textContent).toContain("Supertonic still works");
  });

  it("keeps the one download slot across both kinds", async () => {
    await openModels();
    press("Balanced", /Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(STANDARD, true));
    showVoices();
    expect((card("Kokoro").getByRole("button") as HTMLButtonElement).disabled).toBe(true);
  });

  it("offers no recording to compare voices", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active" });
    showVoices();
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    expect(screen.getByRole("button", { name: "Run benchmark" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /Record/ })).toBeNull();
    fireEvent.click(kind("Speech to text"));
    expect(screen.getByRole("button", { name: "Record a sentence" })).toBeTruthy();
  });

  it("compares only speech-to-text models", async () => {
    await openModels({ [LITE]: "active", [VOICE]: "active" });
    vi.mocked(api.compareRecord).mockResolvedValue();
    vi.mocked(api.compareRun).mockResolvedValue({ audioMs: 1, rows: [] });
    fireEvent.click(screen.getByRole("tab", { name: "Compare" }));
    fireEvent.click(screen.getByRole("button", { name: "Record a sentence" }));
    fireEvent.click(await screen.findByRole("button", { name: "Stop and compare" }));
    await waitFor(() => expect(api.compareRun).toHaveBeenCalledWith([LITE]));
  });

  it("searches for voices and says which ones work", async () => {
    await openModels();
    showVoices();
    expect(screen.getByText(/Only sherpa-onnx voices work here: Supertonic, and Kokoro with its English lexicon/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Find voices that work" }));
    expect(api.openSettings).toHaveBeenCalledWith("voiceSearch");
  });

  it.each([
    ["Speech to text", "Find models that work"],
    ["Text to speech", "Find voices that work"],
  ] as const)("under %s, a link to training weights is refused naming that search button", async (name, label) => {
    await openModels();
    fireEvent.click(kind(name));
    vi.mocked(api.checkHfModel).mockResolvedValue({ problem: "trainingWeights" });
    fireEvent.change(screen.getByLabelText("Hugging Face link"), { target: { value: "o/r" } });
    fireEvent.click(screen.getByRole("button", { name: "Check" }));
    expect(await screen.findByText(`These are training weights, not a ready-to-run model. Tap ${label} and look for a sherpa-onnx version.`)).toBeTruthy();
    expect(screen.getByRole("button", { name: label })).toBeTruthy();
  });

  it("renames the search button in that refusal when the other kind is chosen", async () => {
    await openModels();
    vi.mocked(api.checkHfModel).mockResolvedValue({ problem: "trainingWeights" });
    fireEvent.change(screen.getByLabelText("Hugging Face link"), { target: { value: "o/r" } });
    fireEvent.click(screen.getByRole("button", { name: "Check" }));
    expect(await screen.findByText(/^These are training weights.*Tap Find models that work/)).toBeTruthy();
    showVoices();
    expect(screen.getByText(/^These are training weights.*Tap Find voices that work/)).toBeTruthy();
  });

  it("says when no voice is downloaded yet", async () => {
    await openModels({ [LITE]: "active" }, undefined, undefined, "My models");
    showVoices();
    expect(screen.getByText("No voices on your phone yet. Open Add a model to get one.")).toBeTruthy();
    expect(api.refreshCatalog).not.toHaveBeenCalled();
  });
});

describe("adding a model from Hugging Face", () => {
  const user: ModelView = {
    id: "hf-sherpa-onnx-nemo-parakeet-tdt-0-6b-v3-int8", kind: "stt", engine: "nemo-transducer", tier: "standard", status: "testing",
    name: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8", languages: ["und"], license: "unknown",
    attribution: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8 on Hugging Face",
    sizeBytes: 671607391, state: "notDownloaded", recommended: false, inCatalog: false,
  };
  const preview: HfPreview = {
    kind: "stt", model: user, repo: "csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8", engine: "nemo-transducer",
    files: [
      { name: "decoder.int8.onnx", sizeBytes: 11845274 }, { name: "encoder.int8.onnx", sizeBytes: 653312901 },
      { name: "joiner.int8.onnx", sizeBytes: 6355277 }, { name: "tokens.txt", sizeBytes: 93939 },
    ],
  };
  const LINK = "https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";

  async function openForm() {
    return openModels();
  }
  const form = () => within(screen.getByRole("form", { name: "Add from Hugging Face" }));
  const checkLink = (link: string) => {
    fireEvent.change(form().getByLabelText("Hugging Face link"), { target: { value: link } });
    fireEvent.click(form().getByRole("button", { name: "Check" }));
  };

  it("contacts Hugging Face only on Check, then previews the model and downloads it by its id", async () => {
    let answer: (value: { preview: HfPreview }) => void = () => {};
    await openForm();
    vi.mocked(api.checkHfModel).mockImplementation(() => new Promise((resolve) => { answer = resolve; }));
    expect(form().getByText(/Checking contacts Hugging Face; it sees your IP address/)).toBeTruthy();
    expect(api.checkHfModel).not.toHaveBeenCalled();
    checkLink(LINK);
    expect(api.checkHfModel).toHaveBeenCalledWith(LINK);
    expect(form().getByRole("status").textContent).toMatch(/Checking/);
    expect((form().getByRole("button", { name: "Check" }) as HTMLButtonElement).disabled).toBe(true);
    await act(async () => answer({ preview }));
    const name = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";
    expect(screen.getByRole("article", { name }).querySelector("details")?.open).toBe(true);
    for (const text of ["Added by you", "Testing", "Unknown language", "unknown", "672 MB", "NeMo transducer",
      preview.repo, "encoder.int8.onnx", "tokens.txt"]) {
      expect(card(name).getAllByText(text).length).toBeGreaterThan(0);
    }
    expect(card(name).queryByText("Best for your phone")).toBeNull();
    press(name, /^Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(user.id, false));
  });

  it.each([
    ["the listed model", "From the list", true],
    ["the previewed model", "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8", false],
  ])("downloads %s when a refreshed list has the id of the preview", async (_, name, inCatalog) => {
    const phone = await openForm();
    vi.mocked(api.checkHfModel).mockResolvedValue({ preview });
    checkLink(LINK);
    await screen.findByRole("article", { name: preview.model.name });
    phone.models = [...phone.models, { ...user, name: "From the list", inCatalog: true }];
    vi.mocked(api.refreshCatalog).mockResolvedValue(undefined);
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await screen.findByRole("article", { name: "From the list" });
    press(name, /^Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledExactlyOnceWith(user.id, inCatalog));
  });

  it.each([
    ["notFound", /couldn’t find that model/i],
    ["private", /private/i],
    ["gated", /asks you to accept terms/i],
    ["moonshineV1", /Moonshine v1 is not supported/],
    ["noEngine", /no speech model we can run/i],
    ["missingLexicon", /needs an English lexicon file/i],
    ["trainingWeights", /These are training weights, not a ready-to-run model.*Find models that work.*sherpa-onnx version/i],
    ["severalModels", /several models; link to one folder, or to one \.tzf\.gz file/],
    ["tooLarge", /too large/i],
    ["offline", /couldn’t reach Hugging Face/i],
    ["alreadyAdded", /already added/i],
    ["badLink", /isn’t a Hugging Face model link/i],
  ] as const)("says why %s can't be added", async (problem, words) => {
    await openForm();
    vi.mocked(api.checkHfModel).mockResolvedValue({ problem });
    checkLink("o/r");
    expect(await form().findByText(words)).toBeTruthy();
    expect(screen.queryByText("Added by you")).toBeNull();
  });

  it("says which languages each bundled TinyASR pack knows", () => {
    for (const [id, languages] of [
      ["tinyasr-en-es-it-pt", ["English", "Spanish", "Italian", "Portuguese"]],
      ["tinyasr-hi-mr-ur", ["Hindi", "Marathi", "Urdu"]],
      ["tinyasr-ta-te-kn-ml", ["Tamil", "Telugu", "Kannada", "Malayalam"]],
      ["tinyasr-gu-bn-pa-si-or-as", ["Gujarati", "Bengali", "Punjabi", "Sinhala", "Odia", "Assamese"]],
    ] as const) {
      const { exactName, description } = modelInfo({ ...user, id, kind: "stt" });
      expect(exactName).toContain("TinyASR");
      for (const language of languages) expect(description).toContain(language);
      expect(description).toContain("Still being tested on phones.");
    }
  });

  it("names the Whisper, Supertonic, Kokoro and TinyASR engines", () => {
    expect(["whisper", "supertonic", "kokoro", "tiny-asr"].map(engineName)).toEqual(["Whisper", "Supertonic", "Kokoro", "TinyASR"]);
  });

  it("previews a voice, and says so when it is not the kind being looked at", async () => {
    const voice: ModelView = { ...user, id: "hf-kokoro", kind: "tts", engine: "kokoro", name: "kokoro-int8", sizeBytes: 148e6 };
    await openForm();
    vi.mocked(api.checkHfModel).mockResolvedValue({
      preview: { ...preview, kind: "tts", model: voice, engine: "kokoro" },
    });
    checkLink("o/kokoro-int8");
    await screen.findByRole("article", { name: "kokoro-int8" });
    expect(card("kokoro-int8").getByText("Kokoro")).toBeTruthy();
    expect(screen.getByText("This is a voice. Once downloaded, it’s under Text to speech.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Text to speech" }));
    expect(screen.getByRole("article", { name: "kokoro-int8" })).toBeTruthy();
    expect(screen.queryByText(/This is a voice/)).toBeNull();
    press("kokoro-int8", /^Download/);
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith("hf-kokoro", false));
  });

  it("explains an app failure during the check", async () => {
    await openForm();
    vi.mocked(api.checkHfModel).mockRejectedValue({ kind: "internal", message: "x" });
    checkLink("o/r");
    expect(await form().findByText(/Something went wrong in the app/)).toBeTruthy();
  });

  it("marks a downloaded user model as added by you, but not a model the list dropped", async () => {
    const phone = fakePhone(undefined, { [LITE]: "active" });
    phone.models = [
      ...phone.models.map((model) => (model.id === LITE ? { ...model, inCatalog: false } : model)),
      { ...user, state: "ready" },
    ];
    render(<App />);
    fireEvent.click(await screen.findByRole("button", { name: "See all models" }));
    fireEvent.click(await screen.findByRole("tab", { name: "My models" }));
    expect(card(user.name!).getByText("Added by you")).toBeTruthy();
    expect(card("Light").queryByText("Added by you")).toBeNull();
    expect(languageName("und")).toBe("Unknown language");
  });
});

describe("Voice studio", () => {
  const openVoices = async (states: Record<string, ModelState> = { [KOKORO]: "active", [VOICE]: "ready" }, tts?: Partial<api.TtsSettings>) => {
    const phone = await openModels({ [LITE]: "active", ...states }, undefined, (now) => { now.tts = { ...now.tts, ...tts }; }, "My models");
    fireEvent.click(screen.getByRole("button", { name: "Text to speech" }));
    return phone;
  };
  const settingsCard = () => within(screen.getByRole("region", { name: "Reading settings" }));
  const expand = async (name = "Kokoro") => {
    card(name);
    fireEvent.click(await within(screen.getByRole("article", { name })).findByRole("button", { name: /^Preview voices/ }));
    return within(screen.getByRole("list", { name: `Speakers of ${name}` }));
  };
  const names = () => screen.getAllByRole("button", { name: /^Play / }).length;

  it("shows the reading settings only with a voice on the phone", async () => {
    await openVoices({});
    expect(screen.queryByRole("region", { name: "Reading settings" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Speech to text" }));
    expect(screen.queryByRole("region", { name: "Reading settings" })).toBeNull();
  });

  it("saves the speed and the formatting at once and keeps what the hold menu saved meanwhile", async () => {
    const phone = await openVoices();
    await screen.findByRole("region", { name: "Reading settings" });
    expect(settingsCard().getAllByRole("button").map((button) => button.textContent))
      .toEqual(["1.0×", "1.25×", "1.5×", "1.75×", "2.0×", "Clean", "Raw"]);
    expect(settingsCard().getByRole("button", { name: "1.0×" }).getAttribute("aria-pressed")).toBe("true");
    phone.tts = { ...phone.tts, speakers: { [VOICE]: 1 } };
    fireEvent.click(settingsCard().getByRole("button", { name: "1.5×" }));
    fireEvent.click(settingsCard().getByRole("button", { name: "Raw" }));
    await waitFor(() => expect(phone.tts).toEqual({ speed: 1.5, cleanMarkdown: false, speakers: { [VOICE]: 1 } }));
    await waitFor(() => expect(settingsCard().getByRole("button", { name: "Raw" }).getAttribute("aria-pressed")).toBe("true"));
    expect(settingsCard().getByRole("button", { name: "1.5×" }).getAttribute("aria-pressed")).toBe("true");
    expect(settingsCard().getByRole("button", { name: "Clean" }).getAttribute("aria-pressed")).toBe("false");
  });

  it("says so when a setting can't be saved", async () => {
    await openVoices();
    await screen.findByRole("region", { name: "Reading settings" });
    vi.mocked(api.updateTtsSettings).mockRejectedValueOnce({ kind: "storage", message: "full" });
    fireEvent.click(settingsCard().getByRole("button", { name: "2.0×" }));
    expect(await settingsCard().findByText(/couldn’t save the change/)).toBeTruthy();
    expect(settingsCard().getByRole("button", { name: "1.0×" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("starts with Kokoro's English speakers and can show all 54", async () => {
    await openVoices(undefined, { speakers: { [KOKORO]: 3 } });
    expect(await screen.findByText("Default speaker: Heart · US F")).toBeTruthy();
    expect(screen.queryByRole("list", { name: "Speakers of Kokoro" })).toBeNull();
    await expand();
    expect(screen.getByRole("button", { name: "Preview voices (54)" }).getAttribute("aria-expanded")).toBe("true");
    expect(names()).toBe(28);
    fireEvent.click(screen.getByRole("button", { name: "All (54)" }));
    expect(names()).toBe(54);
    fireEvent.click(screen.getByRole("button", { name: "English (28)" }));
    expect(names()).toBe(28);
    fireEvent.click(screen.getByRole("button", { name: "Preview voices (54)" }));
    expect(screen.queryByRole("list", { name: "Speakers of Kokoro" })).toBeNull();
  });

  it("starts with all speakers when the default one isn't English", async () => {
    await openVoices(undefined, { speakers: { [KOKORO]: 28 } });
    expect(await screen.findByText("Default speaker: Dora · ES F")).toBeTruthy();
    await expand();
    expect(names()).toBe(54);
  });

  it("offers no language choice for a voice whose files name no languages", async () => {
    await openVoices();
    await expand("Supertonic");
    expect(names()).toBe(2);
    expect(screen.queryByRole("button", { name: /^English/ })).toBeNull();
  });

  it("plays one speaker at a time, with the saved speed, and stops it", async () => {
    const running: { start: () => void; end: (played: boolean) => void }[] = [];
    vi.mocked(api.ttsPreviewPlay).mockReset();
    await openVoices(undefined, { speed: 1.5 });
    vi.mocked(api.ttsPreviewPlay).mockImplementation((_model, _speaker, _speed, onStart) =>
      new Promise((resolve) => { running.push({ start: onStart, end: resolve }); }));
    const list = await expand();
    fireEvent.click(list.getByRole("button", { name: "Play Heart" }));
    expect(api.ttsPreviewPlay).toHaveBeenLastCalledWith(KOKORO, 3, 1.5, expect.any(Function));
    expect(list.getByText("Getting ready…")).toBeTruthy();
    act(() => running[0]?.start());
    expect(list.getByText("Playing")).toBeTruthy();

    fireEvent.click(list.getByRole("button", { name: "Play Alloy" }));
    expect(list.getByRole("button", { name: "Play Heart" })).toBeTruthy();
    expect(list.getByRole("button", { name: "Stop Alloy" })).toBeTruthy();
    // The first one's late answers change nothing.
    await act(async () => { running[0]?.start(); running[0]?.end(true); });
    expect(list.getByText("Getting ready…")).toBeTruthy();

    fireEvent.click(list.getByRole("button", { name: "Stop Alloy" }));
    expect(api.ttsPreviewStop).toHaveBeenCalledOnce();
    expect(list.queryByRole("button", { name: /^Stop/ })).toBeNull();

    fireEvent.click(list.getByRole("button", { name: "Play Alloy" }));
    await act(async () => { running[2]?.end(true); });
    expect(list.queryByRole("button", { name: /^Stop/ })).toBeNull();
    expect(api.ttsPreviewStop).toHaveBeenCalledOnce();
  });

  it("says so when a speaker can't be played", async () => {
    await openVoices();
    vi.mocked(api.ttsPreviewPlay).mockRejectedValueOnce({ kind: "internal", message: "crashed" });
    const list = await expand();
    fireEvent.click(list.getByRole("button", { name: "Play Heart" }));
    expect(await screen.findByText("That voice didn’t play. Try again.")).toBeTruthy();
    expect(list.queryByRole("button", { name: /^Stop/ })).toBeNull();
    fireEvent.click(list.getByRole("button", { name: "Play Heart" }));
    await waitFor(() => expect(screen.queryByText("That voice didn’t play. Try again.")).toBeNull());
  });

  it("shows a failed preview and a failed save next to each other", async () => {
    await openVoices();
    vi.mocked(api.ttsPreviewPlay).mockRejectedValueOnce({ kind: "internal", message: "crashed" });
    const list = await expand();
    fireEvent.click(list.getByRole("button", { name: "Play Heart" }));
    expect(await screen.findByText("That voice didn’t play. Try again.")).toBeTruthy();
    vi.mocked(api.updateTtsSettings).mockRejectedValueOnce({ kind: "storage", message: "full" });
    fireEvent.click(list.getByRole("button", { name: "Set default: Heart" }));
    expect(await screen.findByText(/couldn’t save the change/)).toBeTruthy();
    expect(screen.getByText("That voice didn’t play. Try again.")).toBeTruthy();
  });

  it("stops a speaker that the English filter hides, and only that", async () => {
    await openVoices();
    vi.mocked(api.ttsPreviewPlay).mockReturnValue(new Promise(() => undefined));
    const list = await expand();
    const filter = (name: string) => fireEvent.click(screen.getByRole("button", { name }));
    fireEvent.click(list.getByRole("button", { name: "Play Heart" }));
    filter("All (54)");
    filter("English (28)");
    expect(api.ttsPreviewStop).not.toHaveBeenCalled();
    expect(list.getByRole("button", { name: "Stop Heart" })).toBeTruthy();
    filter("All (54)");
    fireEvent.click(list.getByRole("button", { name: "Play Dora" }));
    filter("English (28)");
    expect(api.ttsPreviewStop).toHaveBeenCalledOnce();
    filter("All (54)");
    expect(list.getByRole("button", { name: "Play Dora" })).toBeTruthy();
  });

  it.each([
    ["another tab", () => fireEvent.click(screen.getByRole("tab", { name: "Compare" }))],
    ["the other kind", () => fireEvent.click(screen.getByRole("button", { name: "Speech to text" }))],
    ["leaving the screen", () => fireEvent.click(screen.getByRole("button", { name: "Back" }))],
    ["closing the list", () => fireEvent.click(screen.getByRole("button", { name: "Preview voices (54)" }))],
    ["hiding the app", () => {
      const hidden = vi.spyOn(document, "hidden", "get").mockReturnValue(true);
      act(() => { document.dispatchEvent(new Event("visibilitychange")); });
      hidden.mockRestore();
    }],
  ] as const)("stops the preview on %s", async (_, leave) => {
    await openVoices();
    vi.mocked(api.ttsPreviewPlay).mockReturnValue(new Promise(() => undefined));
    const list = await expand();
    fireEvent.click(list.getByRole("button", { name: "Play Heart" }));
    expect(api.ttsPreviewStop).not.toHaveBeenCalled();
    leave();
    await waitFor(() => expect(api.ttsPreviewStop).toHaveBeenCalledOnce());
  });

  it("sets the default speaker of the voice in use without activating it again", async () => {
    const phone = await openVoices(undefined, { speakers: { [KOKORO]: 3, [VOICE]: 1 } });
    const list = await expand();
    const row = (name: string) => within(list.getByText(name).closest("li")!);
    expect(row("Heart").getByText("Default")).toBeTruthy();
    expect(row("Heart").queryByRole("button", { name: /^Set default/ })).toBeNull();
    fireEvent.click(row("Alloy").getByRole("button", { name: "Set default: Alloy" }));
    expect(await screen.findByText("Default speaker: Alloy · US F")).toBeTruthy();
    expect(phone.tts.speakers).toEqual({ [KOKORO]: 0, [VOICE]: 1 });
    expect(row("Alloy").getByText("Default")).toBeTruthy();
    expect(row("Heart").queryByText("Default")).toBeNull();
    expect(api.activateModel).not.toHaveBeenCalled();
  });

  it("makes the voice of a chosen speaker the one in use", async () => {
    const phone = await openVoices();
    vi.mocked(api.activateModel).mockImplementation(async (id) => {
      phone.setState(KOKORO, "ready");
      phone.setState(id, "active");
    });
    const list = await expand("Supertonic");
    expect(list.queryByText("Default")).toBeNull();
    fireEvent.click(list.getByRole("button", { name: "Set default: Voice 2" }));
    await waitFor(() => expect(list.getByText("Default")).toBeTruthy());
    expect(api.activateModel).toHaveBeenCalledExactlyOnceWith(VOICE);
    expect(phone.tts.speakers).toEqual({ [VOICE]: 1 });
    expect(vi.mocked(api.updateTtsSettings).mock.invocationCallOrder[0])
      .toBeLessThan(vi.mocked(api.activateModel).mock.invocationCallOrder[0] ?? 0);
  });
});
