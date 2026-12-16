import { render, screen } from "@testing-library/react";
import { invoke } from "@tauri-apps/api/core";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(),
}));

describe("App", () => {
  beforeEach(() => {
    vi.resetAllMocks();
  });

  it("renders the core version returned by Tauri", async () => {
    vi.mocked(invoke).mockResolvedValue("0.1.0");

    render(<App />);

    expect(await screen.findByText("Core version: 0.1.0")).toBeTruthy();
  });

  it("shows an error when the version command is rejected", async () => {
    vi.mocked(invoke).mockRejectedValue(new Error("version unavailable"));

    render(<App />);

    expect((await screen.findByRole("alert")).textContent).toContain("version unavailable");
  });
});
