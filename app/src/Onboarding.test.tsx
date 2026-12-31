import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import * as api from "./api";
import App from "./App";
import { CONSENT_KEY } from "./setup";
import { fakePhone, LITE, STANDARD, VOICE } from "./testing";

vi.mock("./api", { spy: true });

const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 1, name });
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));

describe("onboarding", () => {
  it("asks for the consent before anything else and remembers it", async () => {
    fakePhone({ accessibilityEnabled: false, microphone: "notAsked" }, {});
    localStorage.removeItem(CONSENT_KEY);
    render(<App />);
    await heading(/your voice/i);
    expect(screen.getByText("Step 1 of 6")).toBeTruthy();
    click("Get started");
    await heading("What it reads, and why");
    expect(localStorage.getItem(CONSENT_KEY)).toBeNull();
    click("I agree");
    await heading("Turn on the service");
    expect(localStorage.getItem(CONSENT_KEY)).not.toBeNull();
    click("Back");
    await heading("What it reads, and why");
  });

  it("can't pass the service step until the service is on", async () => {
    const phone = fakePhone({ accessibilityEnabled: false, microphone: "notAsked" }, {});
    render(<App />);
    await heading("Turn on the service");
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    click("Open Accessibility settings");
    await waitFor(() => expect(api.openSettings).toHaveBeenCalledWith("accessibility"));
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    phone.status.accessibilityEnabled = true;
    await phone.comeBack();
    click("Continue");
    await heading("Let it hear you");
  });

  it("also notices the change when only the window focus returns", async () => {
    const phone = fakePhone({ accessibilityEnabled: false }, {});
    render(<App />);
    await heading("Turn on the service");
    phone.status.accessibilityEnabled = true;
    fireEvent.focus(window);
    expect(await screen.findByRole("button", { name: "Continue" })).toBeTruthy();
  });

  it("helps when the switch is greyed out", async () => {
    fakePhone({ accessibilityEnabled: false }, {});
    render(<App />);
    await heading("Turn on the service");
    expect(screen.getByText("The switch is greyed out?").closest("details")).toBeTruthy();
    fireEvent.click(screen.getByText("Open app info"));
    await waitFor(() => expect(api.openSettings).toHaveBeenCalledWith("appInfo"));
  });

  it("goes straight back to Home after a fix when the app was set up before", async () => {
    const phone = fakePhone({ accessibilityEnabled: false, vendor: "vivo" });
    render(<App />);
    await heading("Turn on the service");
    expect(screen.getByText(/phone may have switched it off/i)).toBeTruthy();
    phone.status.accessibilityEnabled = true;
    await phone.comeBack();
    click("Continue");
    await heading("Ready to talk");
  });

  it("asks for the microphone, then offers both ways when it was denied", async () => {
    const phone = fakePhone({ microphone: "notAsked" }, {});
    render(<App />);
    await heading("Let it hear you");
    expect(screen.queryByRole("button", { name: "Open app settings" })).toBeNull();
    vi.mocked(api.requestMicrophone).mockImplementation(async () => (phone.status.microphone = "denied"));
    click("Allow microphone");
    expect(await screen.findByRole("button", { name: "Open app settings" })).toBeTruthy();
    vi.mocked(api.requestMicrophone).mockImplementation(async () => (phone.status.microphone = "granted"));
    click("Allow microphone");
    fireEvent.click(await screen.findByRole("button", { name: "Continue" }));
    await heading("Pick a speech model");
  });

  it("downloads the recommended model and shows progress", async () => {
    const phone = fakePhone({}, {});
    render(<App />);
    await heading("Pick a speech model");
    expect((screen.getByRole("radio", { name: /Light/ }) as HTMLInputElement).checked).toBe(true);
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
    click("Download Light (44 MB)");
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(LITE, true));
    await phone.progress({ id: LITE, doneBytes: 25, totalBytes: 100 });
    expect((screen.getByRole("progressbar", { name: "Downloading Light" }) as HTMLProgressElement).value).toBe(25);
    phone.setState(LITE, "active");
    await phone.finishDownload();
    click("Continue");
    await heading("Try it");
  });

  it("offers speech-to-text models only, even with a voice in use", async () => {
    const phone = fakePhone({}, { [VOICE]: "active" });
    // The voices come first here, so nothing depends on the list's order.
    phone.models = [...phone.models].reverse();
    render(<App />);
    await heading("Pick a speech model");
    expect(screen.getAllByRole("radio")).toHaveLength(10);
    expect(screen.queryByText(/Supertonic|Kokoro/)).toBeNull();
    expect((screen.getByRole("radio", { name: /Light/ }) as HTMLInputElement).checked).toBe(true);
    expect(screen.queryByRole("button", { name: "Continue" })).toBeNull();
  });

  it("can pick another model, cancel it and try again", async () => {
    const phone = fakePhone({}, {});
    render(<App />);
    await heading("Pick a speech model");
    fireEvent.click(screen.getByRole("radio", { name: /Balanced/ }));
    click("Download Balanced (136 MB)");
    await waitFor(() => expect(api.downloadModel).toHaveBeenCalledWith(STANDARD, true));
    click("Cancel download");
    expect(api.cancelDownload).toHaveBeenCalled();
    await phone.failDownload("cancelled");
    expect(screen.getByText("Download stopped.")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Download Balanced (136 MB)" })).toBeTruthy();
  });

  it("uses a model that is already on the phone", async () => {
    const phone = fakePhone({}, { [LITE]: "ready" });
    vi.mocked(api.activateModel).mockImplementation(async (id) => phone.setState(id, "active"));
    render(<App />);
    await heading("Pick a speech model");
    click("Use Light");
    expect(await screen.findByRole("button", { name: "Continue" })).toBeTruthy();
    expect(api.downloadModel).not.toHaveBeenCalled();
  });

  it.each([["vivo", true], ["iqoo", true], ["google", false]])("shows the battery step on %s: %s", async (vendor, shown) => {
    const phone = fakePhone({ vendor, batteryUnrestricted: false }, { [LITE]: "ready" });
    vi.mocked(api.activateModel).mockImplementation(async (id) => phone.setState(id, "active"));
    render(<App />);
    await heading("Pick a speech model");
    expect(screen.getByText(shown ? "Step 5 of 7" : "Step 5 of 6")).toBeTruthy();
    click("Use Light");
    fireEvent.click(await screen.findByRole("button", { name: "Continue" }));
    if (shown) {
      await heading("Keep it running");
      click("Open battery settings");
      await waitFor(() => expect(api.openSettings).toHaveBeenCalledWith("battery"));
      click("Skip for now");
    }
    await heading("Try it");
    expect(screen.getByText(/another app/i)).toBeTruthy();
    expect(screen.queryByRole("textbox")).toBeNull();
    click("Done");
    await heading("Ready to talk");
  });
});
