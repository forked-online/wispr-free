import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { Licenses } from "./Licenses";
import * as source from "./licenseList";
import { fakePhone, STANDARD } from "./testing";

vi.mock("./api", { spy: true });
vi.mock("./licenseList", { spy: true });

const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 1, name });
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const entry = async (name: string) => (await screen.findByText(name)).closest("details")!;
const open = (details: HTMLDetailsElement) => fireEvent.click(details.querySelector("summary")!);

beforeEach(() => {
  cleanup();
  vi.mocked(source.loadLicenses).mockReset();
});

async function useRealLicenses() {
  const real = await vi.importActual<typeof source>("./licenseList");
  vi.mocked(source.loadLicenses).mockImplementation(real.loadLicenses);
}

describe("Licenses", () => {
  it("says what the app's own license means, without waiting for the list", async () => {
    vi.mocked(source.loadLicenses).mockReturnValue(new Promise(() => undefined));
    render(<Licenses onBack={() => undefined} />);
    expect(await heading("Licenses")).toBeTruthy();
    expect(document.body.textContent).toMatch(/Wispr Free is free software under GPL-3\.0/);
    expect(screen.getByText("https://github.com/forked-online/wispr-free")).toBeTruthy();
    expect(screen.getByText(/without any warranty/i)).toBeTruthy();
    expect(screen.getByRole("status").textContent).toMatch(/Loading/);
  });

  it("credits the speech models", async () => {
    await useRealLicenses();
    render(<Licenses onBack={() => undefined} />);
    expect(await screen.findByText(/NVIDIA Parakeet TDT 0\.6B v2, CC-BY-4\.0.*converted to ONNX and int8-quantized/)).toBeTruthy();
    expect(screen.getByText(/NVIDIA Parakeet TDT 110M/)).toBeTruthy();
    expect(screen.getAllByText("https://creativecommons.org/licenses/by/4.0/")).toHaveLength(2);
    expect(screen.getByText(/Moonshine tiny-en by Useful Sensors.*MIT/)).toBeTruthy();
  });

  it("lists packages of every kind and renders a text only while it is open", async () => {
    await useRealLicenses();
    render(<Licenses onBack={() => undefined} />);
    for (const name of ["onnxruntime", "net.java.dev.jna:jna", "tauri", "react"]) expect(await entry(name)).toBeTruthy();

    const react = await entry("react");
    expect(react.querySelector("pre")).toBeNull();
    open(react);
    await waitFor(() => expect(react.querySelector("pre")?.textContent).toMatch(/MIT License[\s\S]*Copyright \(c\) Meta/));
    open(react);
    await waitFor(() => expect(react.querySelector("pre")).toBeNull());
  });

  it("says so when a package ships no license text, and names its authors", async () => {
    await useRealLicenses();
    render(<Licenses onBack={() => undefined} />);
    const selectors = await entry("selectors");
    open(selectors);
    expect(await within(selectors).findByText(/doesn’t include the full license text.*standard text/i)).toBeTruthy();
    expect(within(selectors).getByText(/The Servo Project Developers/)).toBeTruthy();
  });

  it("offers a retry when the list doesn't load", async () => {
    await useRealLicenses();
    vi.mocked(source.loadLicenses).mockRejectedValueOnce(new Error("chunk missing"));
    render(<Licenses onBack={() => undefined} />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/couldn’t open the list/);
    expect(document.body.textContent).toMatch(/free software under GPL-3\.0/);
    click("Try again");
    expect(await entry("tauri")).toBeTruthy();
    expect(screen.queryByRole("alert")).toBeNull();
  });
});

describe("getting there and back", () => {
  it("opens from Home, and both the button and Android's back gesture return", async () => {
    fakePhone();
    await useRealLicenses();
    render(<App />);
    await heading("Ready to talk");
    expect(source.loadLicenses).not.toHaveBeenCalled();
    click("Licenses");
    expect(document.activeElement).toBe(await heading("Licenses"));
    click("Back");
    await heading("Ready to talk");
    click("Licenses");
    await heading("Licenses");
    act(() => history.back());
    expect(await heading("Ready to talk")).toBeTruthy();
  });

  it("keeps the news about a finished download for Home", async () => {
    const phone = fakePhone();
    await useRealLicenses();
    render(<App />);
    await heading("Ready to talk");
    click("See all models");
    await heading("Speech models");
    fireEvent.click(screen.getByRole("tab", { name: "Add a model" }));
    click("Download Balanced");
    click("Back");
    await heading("Ready to talk");
    click("Licenses");
    await heading("Licenses");
    phone.setState(STANDARD, "ready");
    await phone.finishDownload();
    click("Back");
    await heading("Ready to talk");
    expect(screen.getByText(/Balanced is on your phone/)).toBeTruthy();
  });
});
