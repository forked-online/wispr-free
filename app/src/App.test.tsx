import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import * as api from "./api";
import App from "./App";
import { CONSENT_KEY, firstIncompleteStep } from "./setup";
import { fakePhone, KOKORO, LITE, STANDARD, VOICE } from "./testing";

vi.mock("./api", { spy: true });

const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 1, name });
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

describe("where the app opens", () => {
  it("picks the first incomplete step from the phone's real state", () => {
    const phone = fakePhone();
    const step = (consented = true) => firstIncompleteStep(phone.status, phone.models, consented);
    expect(step()).toBeNull();
    expect(step(false)).toBe("welcome");
    phone.setState(LITE, "ready");
    expect(step()).toBe("model");
    phone.status.microphone = "denied";
    expect(step()).toBe("microphone");
    phone.status.accessibilityEnabled = false;
    expect(step()).toBe("service");
  });

  it("opens Home when everything is set up", async () => {
    fakePhone();
    render(<App />);
    expect(await heading("Ready to talk")).toBeTruthy();
  });

  it("starts at the beginning without the consent, even if the rest is set up", async () => {
    fakePhone();
    localStorage.removeItem(CONSENT_KEY);
    render(<App />);
    expect(await heading(/your voice/i)).toBeTruthy();
  });

  it("opens the missing step, not the first one", async () => {
    fakePhone({ microphone: "notAsked" });
    render(<App />);
    expect(await heading("Let it hear you")).toBeTruthy();
  });

  it("shows a retry instead of a blank page when loading fails", async () => {
    fakePhone();
    vi.mocked(api.systemStatus).mockRejectedValueOnce({ kind: "internal", message: "no status" });
    render(<App />);
    expect(await heading("We couldn’t check your phone")).toBeTruthy();
    click("Try again");
    expect(await heading("Ready to talk")).toBeTruthy();

    fakePhone();
    vi.mocked(api.listModels).mockRejectedValueOnce({ kind: "storage", message: "no models" });
    render(<App />);
    expect(await heading("We couldn’t check your phone")).toBeTruthy();
  });

  it("keeps the page and offers a retry when a later check fails", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    vi.mocked(api.systemStatus).mockRejectedValueOnce({ kind: "internal", message: "no status" });
    await phone.comeBack();
    expect(screen.getByRole("heading", { level: 1, name: "Ready to talk" })).toBeTruthy();
    click("Check again");
    await waitFor(() => expect(screen.queryByRole("button", { name: "Check again" })).toBeNull());
  });

  it("ignores an old answer that arrives after a newer one", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    let answerLate: (status: api.SystemStatus) => void = () => undefined;
    vi.mocked(api.systemStatus).mockImplementationOnce(() => new Promise((resolve) => { answerLate = resolve; }));
    await phone.comeBack();
    await phone.comeBack();
    await act(async () => answerLate({ ...phone.status, accessibilityEnabled: false }));
    expect(screen.getByRole("heading", { level: 1, name: "Ready to talk" })).toBeTruthy();
  });
});

describe("opened from the read-aloud player", () => {
  const voicesShown = async () => {
    await heading("Speech models");
    expect(screen.getByRole("button", { name: "Text to speech" }).getAttribute("aria-pressed")).toBe("true");
  };

  it("starts on the voices, and Back leads Home", async () => {
    fakePhone();
    vi.mocked(api.takeOpenTab).mockResolvedValueOnce("tts");
    render(<App />);
    await voicesShown();
    click("Back");
    await heading("Ready to talk");
  });

  it("goes to the voices when the app was already open", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    vi.mocked(api.takeOpenTab).mockResolvedValueOnce("tts");
    await phone.comeBack();
    await voicesShown();
  });

  it("switches from the speech models to the voices, and one Back still leads Home", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    click("Choose a voice");
    await heading("Speech models");
    click("Speech to text");
    vi.mocked(api.takeOpenTab).mockResolvedValueOnce("tts");
    await phone.comeBack();
    await voicesShown();
    click("Back");
    await heading("Ready to talk");
  });

  it("shows the voices before the setup is done, and Back leads to the setup", async () => {
    fakePhone();
    localStorage.removeItem(CONSENT_KEY);
    vi.mocked(api.takeOpenTab).mockResolvedValueOnce("tts");
    render(<App />);
    await voicesShown();
    click("Back");
    expect(await heading(/your voice/i)).toBeTruthy();
  });
});

describe("Home", () => {
  it("shows every part as ready and how to use it", async () => {
    fakePhone({ vendor: "vivo" });
    render(<App />);
    await heading("Ready to talk");
    for (const name of ["Service", "Microphone", "Speech model", "Battery"]) {
      expect(screen.getByRole("heading", { name }).closest("li")?.dataset.ok).toBe("true");
    }
    expect(screen.getByRole("heading", { name: "How to use it" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: /^(Turn on|Allow|Open)/ })).toBeNull();
  });

  it("shows the battery row only on vivo and iQOO phones", async () => {
    fakePhone({ batteryUnrestricted: false });
    render(<App />);
    await heading("Ready to talk");
    expect(screen.queryByRole("heading", { name: "Battery" })).toBeNull();
  });

  it("offers to turn the service back on", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    phone.status.accessibilityEnabled = false;
    await phone.comeBack();
    expect(await heading("The service is off")).toBeTruthy();
    expect(screen.queryByText(/phone may have switched it off/i)).toBeNull();
    click("Turn on the service");
    await waitFor(() => expect(api.openSettings).toHaveBeenCalledWith("accessibility"));
  });

  it("says that a vivo phone may have switched the service off", async () => {
    const phone = fakePhone({ vendor: "vivo" });
    render(<App />);
    await heading("Ready to talk");
    phone.status.accessibilityEnabled = false;
    await phone.comeBack();
    expect(screen.getByText(/phone may have switched it off/i)).toBeTruthy();
  });

  it("asks for the microphone again and offers the settings when it was denied", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    phone.status.microphone = "denied";
    await phone.comeBack();
    expect(await heading("The microphone is off")).toBeTruthy();
    click("Open app settings");
    await waitFor(() => expect(api.openSettings).toHaveBeenCalledWith("appInfo"));
    vi.mocked(api.requestMicrophone).mockImplementation(async () => (phone.status.microphone = "granted"));
    click("Allow microphone");
    expect(await heading("Ready to talk")).toBeTruthy();
  });

  it("sends the user to the models when none is in use", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    phone.setState(LITE, "notDownloaded");
    await phone.comeBack();
    expect(await heading("No speech model yet")).toBeTruthy();
    click("Choose a model");
    expect(await heading("Speech models")).toBeTruthy();
  });

  it("shows that no voice is downloaded, without calling it a problem, and opens the voices", async () => {
    fakePhone();
    render(<App />);
    await heading("Ready to talk");
    const card = within(screen.getByRole("region", { name: "Read aloud" }));
    expect(card.getByText("No voice downloaded yet.")).toBeTruthy();
    expect(card.getByText(/^Select text in any app and tap Speak/).textContent)
      .toMatch(/share it to Speak with Wispr or Add to Wispr queue/);
    expect(screen.queryByText(/coming soon/i)).toBeNull();
    fireEvent.click(card.getByRole("button", { name: "Choose a voice" }));
    await heading("Speech models");
    expect(screen.getByRole("button", { name: "Text to speech" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("article", { name: "Supertonic" })).toBeTruthy();
    click("Back");
    await heading("Ready to talk");
    click("See all models");
    await heading("Speech models");
    expect(screen.getByRole("button", { name: "Speech to text" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("names the voice in use next to the speech model", async () => {
    const phone = fakePhone({}, { [LITE]: "active", [VOICE]: "active" });
    render(<App />);
    await heading("Ready to talk");
    const card = () => within(screen.getByRole("region", { name: "Read aloud" }));
    expect(card().getByText(/Supertonic/)).toBeTruthy();
    expect(screen.getByText("Light (Moonshine Tiny v2)")).toBeTruthy();
    phone.setState(VOICE, "notDownloaded");
    phone.setState(KOKORO, "ready");
    await phone.comeBack();
    expect(card().getByText("No voice in use. Choose one of those on your phone.")).toBeTruthy();
  });

  it("shows the speaker and the speed that read aloud, also after the hold menu changed them", async () => {
    const phone = fakePhone({}, { [LITE]: "active", [KOKORO]: "active" });
    phone.tts = { speed: 1.25, cleanMarkdown: true, speakers: { [KOKORO]: 3 } };
    render(<App />);
    await heading("Ready to talk");
    const card = within(screen.getByRole("region", { name: "Read aloud" }));
    expect(await card.findByText("Kokoro · Heart · 1.25×")).toBeTruthy();
    phone.tts = { speed: 2, cleanMarkdown: true, speakers: { [KOKORO]: 99 } };
    await phone.comeBack();
    expect(await card.findByText("Kokoro · Speaker53 · 2.0×")).toBeTruthy();
  });

  it("stays ready but offers the battery fix", async () => {
    fakePhone({ vendor: "vivo", batteryUnrestricted: false });
    render(<App />);
    await heading("Ready to talk");
    click("Open battery settings");
    await waitFor(() => expect(api.openSettings).toHaveBeenCalledWith("battery"));
  });

  it("counts several problems", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    phone.status.accessibilityEnabled = false;
    phone.status.microphone = "denied";
    await phone.comeBack();
    expect(await heading("2 things to fix")).toBeTruthy();
  });

  it("explains it when a settings screen can't be opened", async () => {
    fakePhone({ vendor: "vivo", batteryUnrestricted: false });
    vi.mocked(api.openSettings).mockRejectedValue({ kind: "internal", message: "no such screen" });
    render(<App />);
    await heading("Ready to talk");
    click("Open battery settings");
    expect(await screen.findByText(/That screen didn’t open/)).toBeTruthy();
  });
});

describe("moving between screens", () => {
  it("keeps a running download and its result", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    click("See all models");
    await heading("Speech models");
    fireEvent.click(screen.getByRole("tab", { name: "Add a model" }));
    click("Download Balanced");
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(STANDARD, true));
    click("Back");
    await heading("Ready to talk");
    await phone.progress({ id: STANDARD, doneBytes: 68245211, totalBytes: 136490421 });
    expect(screen.getByText(/Downloading Balanced: 50%/)).toBeTruthy();
    click("See all models");
    await heading("Speech models");
    fireEvent.click(screen.getByRole("tab", { name: "Add a model" }));
    expect(screen.getByRole("button", { name: "Cancel download" })).toBeTruthy();
    click("Back");
    await heading("Ready to talk");
    phone.setState(STANDARD, "ready");
    await phone.finishDownload();
    expect(screen.getByText(/Balanced is on your phone/)).toBeTruthy();
    expect(api.keepScreenOn).toHaveBeenLastCalledWith(false);
  });

  it("moves the focus to the new heading", async () => {
    fakePhone();
    render(<App />);
    await heading("Ready to talk");
    click("See all models");
    expect(document.activeElement).toBe(await heading("Speech models"));
  });
});
