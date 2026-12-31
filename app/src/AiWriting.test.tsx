import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import * as api from "./api";
import type { AiKeyErrorKind } from "./api";
import App from "./App";
import { fakePhone, STANDARD } from "./testing";

vi.mock("./api", { spy: true });

const heading = (name: string | RegExp) => screen.findByRole("heading", { level: 1, name });
const click = (name: string | RegExp) => fireEvent.click(screen.getByRole("button", { name }));
const profileCard = (name: string) => within(screen.getByRole("article", { name }));

async function openAiWriting(setup?: (phone: ReturnType<typeof fakePhone>) => void) {
  const phone = fakePhone();
  setup?.(phone);
  render(<App />);
  await heading("Ready to talk");
  click("AI writing");
  await heading("AI writing");
  await screen.findByRole("switch", { name: "Enable AI writing" });
  return phone;
}

describe("getting to AI writing and back", () => {
  it("opens from Home, moves focus to the heading, and returns on Back or history.back", async () => {
    fakePhone();
    render(<App />);
    await heading("Ready to talk");
    expect(api.aiSettings).not.toHaveBeenCalled();

    click("AI writing");
    expect(document.activeElement).toBe(await heading("AI writing"));
    await screen.findByRole("switch", { name: "Enable AI writing" });

    click("Back");
    expect(await heading("Ready to talk")).toBeTruthy();

    click("AI writing");
    await heading("AI writing");
    await screen.findByRole("switch", { name: "Enable AI writing" });
    act(() => history.back());
    expect(await heading("Ready to talk")).toBeTruthy();
  });

  it("keeps the news about a finished download for Home", async () => {
    const phone = fakePhone();
    render(<App />);
    await heading("Ready to talk");
    click("See all models");
    await heading("Speech models");
    fireEvent.click(screen.getByRole("tab", { name: "Add a model" }));
    click("Download Balanced");
    click("Back");
    await heading("Ready to talk");
    click("AI writing");
    await heading("AI writing");
    await screen.findByRole("switch", { name: "Enable AI writing" });
    phone.setState(STANDARD, "ready");
    await phone.finishDownload();
    click("Back");
    await heading("Ready to talk");
    expect(screen.getByText(/Balanced is on your phone/)).toBeTruthy();
  });

  it("offers a retry when loading AI settings fails", async () => {
    fakePhone();
    vi.mocked(api.aiSettings).mockRejectedValueOnce({ kind: "internal", message: "disk error" });
    render(<App />);
    await heading("Ready to talk");
    click("AI writing");
    await heading("AI writing");
    expect((await screen.findByRole("alert")).textContent).toMatch(/couldn’t load your AI writing settings/);

    click("Try again");
    expect(await screen.findByRole("switch", { name: "Enable AI writing" })).toBeTruthy();
  });
});

describe("AI writing settings", () => {
  it("starts off with the privacy warning and toggles enabled state", async () => {
    await openAiWriting();
    expect(screen.getByText(/Off by default\. Generate and Polish send your words to the provider you choose\./)).toBeTruthy();
    expect(screen.getByText(/Speech to text always stays on your phone\./)).toBeTruthy();

    const toggle = screen.getByRole("switch", { name: "Enable AI writing" }) as HTMLInputElement;
    expect(toggle.checked).toBe(false);

    fireEvent.click(toggle);
    await waitFor(() =>
      expect((screen.getByRole("switch", { name: "Enable AI writing" }) as HTMLInputElement).checked).toBe(true),
    );
    expect(api.setAiEnabled).toHaveBeenCalledWith(true);

    fireEvent.click(screen.getByRole("switch", { name: "Enable AI writing" }));
    await waitFor(() =>
      expect((screen.getByRole("switch", { name: "Enable AI writing" }) as HTMLInputElement).checked).toBe(false),
    );
    expect(api.setAiEnabled).toHaveBeenCalledWith(false);
  });

  it("switches providers and clears stale key test output", async () => {
    await openAiWriting((phone) => {
      phone.hasKey = true;
    });
    const providerSelect = screen.getByLabelText("Provider") as HTMLSelectElement;
    expect(providerSelect.value).toBe("openrouter");

    click("Test key");
    expect(await screen.findByText(/Key works\. 2 models available\./)).toBeTruthy();

    fireEvent.change(providerSelect, { target: { value: "opencode-go" } });
    await waitFor(() => expect((screen.getByLabelText("Provider") as HTMLSelectElement).value).toBe("opencode-go"));
    expect(api.setAiProvider).toHaveBeenCalledWith("opencode-go");
    expect(screen.queryByText(/Key works\./)).toBeNull();
  });

  it("masks the API key, clears the field after save, tests it, and removes it", async () => {
    await openAiWriting();
    const keyInput = screen.getByLabelText("API key") as HTMLInputElement;
    expect(keyInput.type).toBe("password");
    expect(keyInput.value).toBe("");
    expect(screen.getByTestId("key-status").textContent).toMatch(/No key saved/);
    expect((screen.getByRole("button", { name: "Save key" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Test key" }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole("button", { name: "Remove key" }) as HTMLButtonElement).disabled).toBe(true);

    fireEvent.change(keyInput, { target: { value: "  sk-or-secret-123  " } });
    expect((screen.getByRole("button", { name: "Save key" }) as HTMLButtonElement).disabled).toBe(false);
    click("Save key");

    expect(await screen.findByText("API key saved.")).toBeTruthy();
    expect(api.saveAiKey).toHaveBeenCalledWith("sk-or-secret-123");
    expect((screen.getByLabelText("API key") as HTMLInputElement).value).toBe("");
    expect(screen.getByTestId("key-status").textContent).toMatch(/Key saved on this phone/);
    expect(document.body.textContent).not.toContain("sk-or-secret-123");

    click("Test key");
    expect(await screen.findByText("Key works. 2 models available.")).toBeTruthy();
    expect(api.testAiKey).toHaveBeenCalledWith("openrouter");

    click("Remove key");
    expect(await screen.findByText("API key removed.")).toBeTruthy();
    expect(api.clearAiKey).toHaveBeenCalledOnce();
    expect(screen.getByTestId("key-status").textContent).toMatch(/No key saved/);
    expect((screen.getByRole("button", { name: "Test key" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it.each<[AiKeyErrorKind, number | undefined, RegExp]>([
    ["noKey", undefined, /Save an API key first/],
    ["badKey", undefined, /OpenRouter rejected this key/],
    ["offline", undefined, /Couldn’t reach OpenRouter/],
    ["timeout", undefined, /OpenRouter took too long/],
    ["provider", 429, /OpenRouter returned an error \(429\)/],
    ["empty", undefined, /didn’t return any models/],
    ["tooLarge", undefined, /too large to read/],
    ["failed", undefined, /Couldn’t check the key/],
  ])("explains a %s key test failure in plain words", async (error, status, words) => {
    await openAiWriting((phone) => {
      phone.hasKey = true;
    });
    vi.mocked(api.testAiKey).mockResolvedValueOnce(
      status === undefined ? { ok: false, error } : { ok: false, error, status },
    );
    click("Test key");
    expect(await screen.findByText(words)).toBeTruthy();
  });

  it("explains when key storage is unsupported on desktop", async () => {
    await openAiWriting();
    vi.mocked(api.saveAiKey).mockRejectedValueOnce({ kind: "unsupported", message: "only on Android" });
    fireEvent.change(screen.getByLabelText("API key"), { target: { value: "sk-desktop" } });
    click("Save key");
    expect(await screen.findByText("This only works in the Android app.")).toBeTruthy();
  });
});

describe("AI writing profiles", () => {
  it("lists default profiles and switches the active profile", async () => {
    await openAiWriting();
    expect(screen.getByRole("article", { name: "Office" }).dataset.active).toBe("true");
    expect(profileCard("Office").getByText("Active")).toBeTruthy();
    expect(profileCard("Office").queryByRole("button", { name: "Use this profile" })).toBeNull();

    expect(screen.getByRole("article", { name: "Friendly" }).dataset.active).toBe("false");
    fireEvent.click(profileCard("Friendly").getByRole("button", { name: "Use this profile" }));
    expect(await profileCard("Friendly").findByText("Active")).toBeTruthy();
    expect(api.setActiveProfile).toHaveBeenCalledWith("friendly");
    expect(screen.getByRole("article", { name: "Friendly" }).dataset.active).toBe("true");
  });

  it("edits a profile and picks a model loaded from list_models", async () => {
    await openAiWriting((phone) => {
      phone.hasKey = true;
      phone.aiModels = ["openai/gpt-4o-mini", "anthropic/claude-3.5-haiku"];
    });
    fireEvent.click(profileCard("Office").getByRole("button", { name: "Edit" }));
    await heading("Profile: Office");

    await waitFor(() => expect(api.testAiKey).toHaveBeenCalledWith("openrouter"));
    const modelSelect = screen.getByLabelText("Model") as HTMLSelectElement;
    expect(within(modelSelect).getByRole("option", { name: "Provider default" })).toBeTruthy();
    expect(await within(modelSelect).findByRole("option", { name: "anthropic/claude-3.5-haiku" })).toBeTruthy();

    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Work" } });
    fireEvent.change(screen.getByLabelText(/How should it write/), { target: { value: "Clear and polite." } });
    fireEvent.change(modelSelect, { target: { value: "anthropic/claude-3.5-haiku" } });
    click("Save");

    await waitFor(() =>
      expect(api.saveProfile).toHaveBeenCalledWith({
        id: "office",
        name: "Work",
        guardrails: "Clear and polite.",
        model: "anthropic/claude-3.5-haiku",
      }),
    );
    await heading("AI writing");
    expect(profileCard("Work").getByText("Model: anthropic/claude-3.5-haiku")).toBeTruthy();
  });

  it("keeps a profile's saved model selected when the model list hasn't loaded", async () => {
    await openAiWriting((phone) => {
      phone.hasKey = false;
      phone.ai.profiles[0]!.model = "saved/model-id";
    });
    fireEvent.click(profileCard("Office").getByRole("button", { name: "Edit" }));
    await heading("Profile: Office");
    expect(api.testAiKey).not.toHaveBeenCalled();

    const modelSelect = screen.getByLabelText("Model") as HTMLSelectElement;
    expect(modelSelect.value).toBe("saved/model-id");
    expect(screen.getByText(/Model list comes from the provider once the key works/)).toBeTruthy();
  });

  it("creates a new profile and requires a non-empty name", async () => {
    await openAiWriting();
    click("+ New profile");
    await heading("New profile");
    expect(screen.queryByRole("button", { name: "Delete" })).toBeNull();

    click("Save");
    expect(screen.getByText("Give this profile a name.")).toBeTruthy();
    expect(api.saveProfile).not.toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("Name"), { target: { value: "Family" } });
    fireEvent.change(screen.getByLabelText(/How should it write/), { target: { value: "Warm and simple." } });
    click("Save");

    await waitFor(() =>
      expect(api.saveProfile).toHaveBeenCalledWith({
        id: null,
        name: "Family",
        guardrails: "Warm and simple.",
        model: null,
      }),
    );
    await heading("AI writing");
    expect(screen.getByRole("article", { name: "Family" })).toBeTruthy();
  });

  it("deletes a profile only after confirmation and prevents deleting the last one", async () => {
    await openAiWriting((phone) => {
      phone.ai.profiles = phone.ai.profiles.filter((profile) => profile.id !== "vibe-coding");
    });
    fireEvent.click(profileCard("Friendly").getByRole("button", { name: "Edit" }));
    await heading("Profile: Friendly");

    click("Delete");
    expect(screen.getByRole("alert").textContent).toMatch(/Delete Friendly\?/);
    expect(api.deleteProfile).not.toHaveBeenCalled();

    click("Keep it");
    expect(screen.queryByRole("alert")).toBeNull();

    click("Delete");
    click("Delete profile");
    await waitFor(() => expect(api.deleteProfile).toHaveBeenCalledWith("friendly"));
    await heading("AI writing");
    expect(screen.queryByRole("article", { name: "Friendly" })).toBeNull();

    fireEvent.click(profileCard("Office").getByRole("button", { name: "Edit" }));
    await heading("Profile: Office");
    expect((screen.getByRole("button", { name: "Delete" }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText("Keep at least one profile.")).toBeTruthy();
  });

  it("disables creating new profiles at the 20-profile limit", async () => {
    await openAiWriting((phone) => {
      phone.ai.profiles = Array.from({ length: 20 }, (_, index) => ({
        id: `profile-${index + 1}`,
        name: `Profile ${index + 1}`,
        guardrails: "Short",
        model: null,
      }));
      phone.ai.active = "profile-1";
    });
    expect((screen.getByRole("button", { name: "+ New profile" }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText(/up to 20 profiles/)).toBeTruthy();
  });

  it("saves the colour swatch picked in the editor", async () => {
    await openAiWriting();
    fireEvent.click(profileCard("Office").getByRole("button", { name: "Edit" }));
    await heading("Profile: Office");
    const colours = within(screen.getByRole("radiogroup", { name: "Colour" }));
    expect(colours.getAllByRole("radio")).toHaveLength(8);
    expect(colours.getByRole("radio", { name: "Violet" }).getAttribute("aria-checked")).toBe("true");

    fireEvent.click(colours.getByRole("radio", { name: "Sky" }));
    expect(colours.getByRole("radio", { name: "Sky" }).getAttribute("aria-checked")).toBe("true");
    expect(colours.getByRole("radio", { name: "Violet" }).getAttribute("aria-checked")).toBe("false");
    click("Save");

    await waitFor(() =>
      expect(api.saveProfile).toHaveBeenCalledWith(expect.objectContaining({ id: "office", color: "#4cc3ff" })),
    );
    await heading("AI writing");
    fireEvent.click(profileCard("Office").getByRole("button", { name: "Edit" }));
    await heading("Profile: Office");
    expect(screen.getByRole("radio", { name: "Sky" }).getAttribute("aria-checked")).toBe("true");
  });

  it("dims colours another profile uses but still allows them", async () => {
    await openAiWriting();
    fireEvent.click(profileCard("Office").getByRole("button", { name: "Edit" }));
    await heading("Profile: Office");
    const mint = screen.getByRole("radio", { name: "Mint (used by Friendly)" });
    expect(mint.getAttribute("data-used")).toBe("true");
    expect(screen.getByRole("radio", { name: "Violet" }).getAttribute("data-used")).toBe("false");
    expect(screen.getByRole("radio", { name: "Coral" }).getAttribute("data-used")).toBe("false");

    fireEvent.click(mint);
    click("Save");
    await waitFor(() =>
      expect(api.saveProfile).toHaveBeenCalledWith(expect.objectContaining({ id: "office", color: "#53e0a4" })),
    );
  });

  it("offers the first unused colour for a new profile", async () => {
    await openAiWriting();
    click("+ New profile");
    await heading("New profile");
    expect(screen.getByRole("radio", { name: "Coral" }).getAttribute("aria-checked")).toBe("true");
  });
});
