import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import * as api from "./api";
import App from "./App";
import {
  chooseSplashMode,
  markSplashSeen,
  SPLASH_FULL_MS,
  SPLASH_SEEN_KEY,
  SPLASH_SHORT_MS,
  SPLASH_WORDMARK,
} from "./Splash";
import { fakePhone } from "./testing";

vi.mock("./api", { spy: true });

const originalMatchMedia = window.matchMedia;
const originalAnimate = Element.prototype.animate;

function mockMedia({ reducedMotion = false, dark = false }: { reducedMotion?: boolean; dark?: boolean } = {}) {
  const noop = () => undefined;
  window.matchMedia = (query: string): MediaQueryList => {
    const matches =
      (query === "(prefers-reduced-motion: reduce)" && reducedMotion) ||
      (query === "(prefers-color-scheme: dark)" && dark);
    return {
      matches,
      media: query,
      onchange: null,
      addListener: noop,
      removeListener: noop,
      addEventListener: noop,
      removeEventListener: noop,
      dispatchEvent: () => false,
    };
  };
}

interface RecordedAnimation {
  element: Element;
  keyframes: Keyframe[];
  cancelled: boolean;
}

function mockAnimate() {
  const calls: RecordedAnimation[] = [];
  Element.prototype.animate = function (
    this: Element,
    keyframes: Keyframe[] | PropertyIndexedKeyframes | null,
  ): Animation {
    const record: RecordedAnimation = {
      element: this,
      keyframes: Array.isArray(keyframes) ? keyframes : [],
      cancelled: false,
    };
    calls.push(record);
    return {
      cancel() {
        record.cancelled = true;
      },
    } as unknown as Animation;
  };
  return calls;
}

beforeEach(() => {
  localStorage.clear();
  document.documentElement.classList.add("launching");
  mockMedia();
});

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  window.matchMedia = originalMatchMedia;
  Element.prototype.animate = originalAnimate;
  document.documentElement.classList.remove("launching");
});

describe("splash first-open logic", () => {
  it("picks full on first open, short afterwards, and none when animations are off", () => {
    expect(chooseSplashMode(localStorage, false)).toBe("full");
    expect(chooseSplashMode(localStorage, true)).toBe("none");

    markSplashSeen(localStorage);
    expect(localStorage.getItem(SPLASH_SEEN_KEY)).not.toBeNull();
    expect(chooseSplashMode(localStorage, false)).toBe("short");
    expect(chooseSplashMode(localStorage, true)).toBe("none");
  });

  it("keeps the three-language wordmark spellings together in four intact pieces", () => {
    expect(SPLASH_WORDMARK).toHaveLength(4);
    const joinLang = (lang: "en" | "hi" | "ta", index: 0 | 1 | 2) =>
      SPLASH_WORDMARK.map((piece) => (piece.gap[index] > 0 ? ` ${piece[lang]}` : piece[lang])).join("");
    expect(joinLang("en", 0)).toBe("wisprfree");
    expect(joinLang("hi", 1)).toBe("विस्पर फ़्री");
    expect(joinLang("ta", 2)).toBe("விஸ்பர் ஃப்ரீ");
  });
});

describe("splash screen", () => {
  it("plays the full three-language splash once, then the short version on later opens", async () => {
    vi.useFakeTimers();
    const animations = mockAnimate();
    fakePhone();

    render(<App />);
    await act(async () => {});

    // Data loads behind the splash while the full splash is visible.
    expect(api.systemStatus).toHaveBeenCalledOnce();
    expect(api.listModels).toHaveBeenCalledOnce();
    const splash = screen.getByTestId("splash");
    expect(splash.dataset.mode).toBe("full");
    expect(splash.querySelectorAll(".splash-logo rect")).toHaveLength(5);
    expect(splash.querySelector("filter#splash-melt")).toBeTruthy();

    const wordmark = screen.getByRole("img", { name: /English, Hindi and Tamil/i });
    expect(wordmark.querySelectorAll('span[lang="en"]')).toHaveLength(4);
    expect(wordmark.querySelectorAll('span[lang="hi"]')).toHaveLength(4);
    expect(wordmark.querySelectorAll('span[lang="ta"]')).toHaveLength(4);

    // Melt filter switches off while letters stand still so edges stay crisp.
    const wordmarkFilterAnim = animations.find(
      (call) => call.element === wordmark && call.keyframes.some((frame) => frame.filter === "url(#splash-melt)"),
    );
    expect(wordmarkFilterAnim).toBeTruthy();
    expect(wordmarkFilterAnim!.keyframes.some((frame) => frame.filter === "none")).toBe(true);

    // Still showing before full duration elapses, then disappears after full duration.
    act(() => {
      vi.advanceTimersByTime(SPLASH_SHORT_MS);
    });
    expect(screen.queryByTestId("splash")).toBeTruthy();

    act(() => {
      vi.advanceTimersByTime(SPLASH_FULL_MS - SPLASH_SHORT_MS);
    });
    expect(screen.queryByTestId("splash")).toBeNull();
    expect(document.documentElement.classList.contains("launching")).toBe(false);
    expect(screen.getByRole("heading", { level: 1, name: "Ready to talk" })).toBeTruthy();

    // Second open plays the short splash without the three-language wordmark.
    cleanup();
    document.documentElement.classList.add("launching");
    fakePhone();
    render(<App />);
    await act(async () => {});

    const secondSplash = screen.getByTestId("splash");
    expect(secondSplash.dataset.mode).toBe("short");
    expect(screen.queryByRole("img", { name: /English, Hindi and Tamil/i })).toBeNull();

    act(() => {
      vi.advanceTimersByTime(SPLASH_SHORT_MS);
    });
    expect(screen.queryByTestId("splash")).toBeNull();
    expect(document.documentElement.classList.contains("launching")).toBe(false);
  });

  it("skips immediately on tap, cancels running animations, and still counts the first open", async () => {
    vi.useFakeTimers();
    const animations = mockAnimate();
    fakePhone();

    render(<App />);
    await act(async () => {});

    const splash = screen.getByTestId("splash");
    expect(splash.dataset.mode).toBe("full");
    expect(animations.length).toBeGreaterThan(0);

    fireEvent.click(splash);
    expect(screen.queryByTestId("splash")).toBeNull();
    expect(document.documentElement.classList.contains("launching")).toBe(false);
    expect(animations.every((call) => call.cancelled)).toBe(true);
    expect(screen.getByRole("heading", { level: 1, name: "Ready to talk" })).toBeTruthy();

    // Next fresh open gets the short version even though the first one was skipped.
    expect(chooseSplashMode(localStorage, false)).toBe("short");
  });

  it("opens directly without a splash when prefers-reduced-motion is enabled", async () => {
    mockMedia({ reducedMotion: true });
    fakePhone();

    render(<App />);
    await act(async () => {});

    expect(screen.queryByTestId("splash")).toBeNull();
    expect(document.documentElement.classList.contains("launching")).toBe(false);
    expect(screen.getByRole("heading", { level: 1, name: "Ready to talk" })).toBeTruthy();
  });

  it("zooms the yellow bar into the dark background in dark mode", async () => {
    vi.useFakeTimers();
    mockMedia({ dark: true });
    const animations = mockAnimate();
    fakePhone();

    render(<App />);
    await act(async () => {});

    const yellowBar = screen.getByTestId("splash").querySelectorAll(".splash-logo rect")[4];
    const fillAnim = animations.find(
      (call) => call.element === yellowBar && call.keyframes.some((frame) => frame.fill === "#ffd23f"),
    );
    expect(fillAnim?.keyframes).toEqual([{ fill: "#ffd23f" }, { fill: "#0f0e13" }]);
  });
});
