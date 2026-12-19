import { useCallback, useLayoutEffect, useRef, useState, type RefObject } from "react";

export const SPLASH_SEEN_KEY = "splash-seen";

export type SplashMode = "full" | "short" | "none";

export interface SplashPiece {
  readonly en: string;
  readonly hi: string;
  readonly ta: string;
  /** Extra left margin (px) for [en, hi, ta] to open a word space in Hindi and Tamil. */
  readonly gap: readonly [number, number, number];
}

/**
 * Wordmark pieces for English, Hindi and Tamil.
 * Never split these further: joined Devanagari and Tamil shapes would break.
 * Hindi and Tamil spellings are provisional until confirmed by the user — update them here.
 */
export const SPLASH_WORDMARK: readonly SplashPiece[] = [
  { en: "wi", hi: "वि", ta: "வி", gap: [0, 0, 0] },
  { en: "sp", hi: "स्प", ta: "ஸ்ப", gap: [0, 0, 0] },
  { en: "r", hi: "र", ta: "ர்", gap: [0, 0, 0] },
  { en: "free", hi: "फ़्री", ta: "ஃப்ரீ", gap: [0, 8, 8] },
];

/** Five colour-wave bars in paint order: yellow center bar last so it zooms on top. */
export const LOGO_BARS = [
  { x: 276.5, y: 431, height: 162, fill: "#6a48ff", delay: 160 },
  { x: 377.5, y: 367, height: 290, fill: "#53e0a4", delay: 80 },
  { x: 579.5, y: 367, height: 290, fill: "#6a48ff", delay: 80 },
  { x: 680.5, y: 431, height: 162, fill: "#6a48ff", delay: 160 },
  { x: 478.5, y: 303, height: 418, fill: "#ffd23f", delay: 0 },
] as const;

const FULL_ZOOM_DELAY_MS = 2500;
const SHORT_ZOOM_DELAY_MS = 450;
const REVEAL_OFFSET_MS = 380;
const REVEAL_DURATION_MS = 260;
const MELT_DURATION_MS = 2700;
const MELT_FILTER = "url(#splash-melt)";

export const SPLASH_FULL_MS = FULL_ZOOM_DELAY_MS + REVEAL_OFFSET_MS + REVEAL_DURATION_MS;
export const SPLASH_SHORT_MS = SHORT_ZOOM_DELAY_MS + REVEAL_OFFSET_MS + REVEAL_DURATION_MS;

export function prefersReducedMotion(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

export function chooseSplashMode(storage: Storage = localStorage, reducedMotion = prefersReducedMotion()): SplashMode {
  if (reducedMotion) return "none";
  return storage.getItem(SPLASH_SEEN_KEY) === null ? "full" : "short";
}

export function markSplashSeen(storage: Storage = localStorage): void {
  storage.setItem(SPLASH_SEEN_KEY, "1");
}

function appBackgroundColor(): string {
  const dark =
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia("(prefers-color-scheme: dark)").matches;
  return dark ? "#0f0e13" : "#f4f0e8";
}

function logoZoomScale(): number {
  if (typeof window === "undefined") return 34;
  // Yellow bar is 67/628 of the 192px logo (~20.5px wide) with ~107px flat body height.
  const forWidth = Math.ceil((window.innerWidth / 19) * 1.2);
  const forHeight = Math.ceil((window.innerHeight / 100) * 1.2);
  return Math.max(34, forWidth, forHeight);
}

function clearLaunchingClass(): void {
  document.documentElement.classList.remove("launching");
}

interface Props {
  contentRef: RefObject<HTMLDivElement | null>;
}

export function Splash({ contentRef }: Props) {
  // Pure read so React StrictMode's double-initialization still picks "full" on first open.
  const [mode] = useState<SplashMode>(() => chooseSplashMode());
  const [done, setDone] = useState(mode === "none");
  const overlayRef = useRef<HTMLDivElement>(null);
  const logoRef = useRef<SVGSVGElement>(null);
  const wordmarkRef = useRef<HTMLDivElement>(null);
  const animationsRef = useRef<Animation[]>([]);
  const timersRef = useRef<number[]>([]);

  const stopAll = useCallback(() => {
    for (const timer of timersRef.current) window.clearTimeout(timer);
    timersRef.current = [];
    for (const animation of animationsRef.current) animation.cancel();
    animationsRef.current = [];
  }, []);

  const skip = useCallback(() => {
    stopAll();
    clearLaunchingClass();
    setDone(true);
  }, [stopAll]);

  useLayoutEffect(() => {
    if (mode === "none") {
      clearLaunchingClass();
      return;
    }
    if (done) return;

    if (mode === "full") markSplashSeen();

    const animations: Animation[] = [];
    const animate = (element: Element, keyframes: Keyframe[], options: KeyframeAnimationOptions) => {
      if (typeof element.animate !== "function") return;
      animations.push(element.animate(keyframes, { fill: "both", easing: "ease-out", ...options }));
    };

    const zoomDelay = mode === "full" ? FULL_ZOOM_DELAY_MS : SHORT_ZOOM_DELAY_MS;
    const totalMs = zoomDelay + REVEAL_OFFSET_MS + REVEAL_DURATION_MS;
    const logo = logoRef.current;

    if (logo) {
      const bars = Array.from(logo.querySelectorAll("rect"));
      bars.forEach((bar, index) => {
        const spec = LOGO_BARS[index];
        if (!spec) return;
        animate(
          bar,
          [
            { transform: "scaleY(0.1)", opacity: 0 },
            { transform: "scaleY(1)", opacity: 1 },
          ],
          { duration: 380, delay: spec.delay, easing: "cubic-bezier(0.2, 1.5, 0.4, 1)" },
        );
      });

      for (const bar of bars.slice(0, 4)) {
        animate(bar, [{ opacity: 1 }, { opacity: 0 }], {
          duration: 200,
          delay: zoomDelay + 80,
          fill: "forwards",
        });
      }

      animate(
        logo,
        [{ transform: "scale(1)" }, { transform: `scale(${logoZoomScale()})` }],
        { duration: 480, delay: zoomDelay, easing: "cubic-bezier(0.7, 0, 0.6, 1)", fill: "forwards" },
      );

      const yellowBar = bars[4];
      if (yellowBar) {
        animate(yellowBar, [{ fill: "#ffd23f" }, { fill: appBackgroundColor() }], {
          duration: 220,
          delay: zoomDelay + 230,
          fill: "forwards",
        });
      }
    }

    const wordmark = wordmarkRef.current;
    if (mode === "full" && wordmark) {
      const slots = Array.from(wordmark.children);
      const offsetAt = (ms: number) => Math.min(1, ms / MELT_DURATION_MS);
      const on: Keyframe = { opacity: 1, filter: "blur(0px)" };
      const off: Keyframe = { opacity: 0, filter: "blur(9px)" };
      const track = (points: Array<readonly [number, Keyframe]>): Keyframe[] =>
        points.map(([ms, frame]) => ({ ...frame, offset: offsetAt(ms) }));

      slots.forEach((slot, index) => {
        const piece = SPLASH_WORDMARK[index];
        if (!piece) return;
        const spans = Array.from(slot.children);
        const widths = spans.map((span) => span.getBoundingClientRect().width);
        const stagger = index * 80;
        const m1 = 760 + stagger;
        const m2 = 1560 + stagger;
        const meltSpan = 420;

        animate(
          slot,
          [
            { width: `${widths[0] ?? 0}px`, marginLeft: `${piece.gap[0]}px`, offset: 0 },
            { width: `${widths[0] ?? 0}px`, marginLeft: `${piece.gap[0]}px`, offset: offsetAt(m1) },
            { width: `${widths[1] ?? 0}px`, marginLeft: `${piece.gap[1]}px`, offset: offsetAt(m1 + meltSpan) },
            { width: `${widths[1] ?? 0}px`, marginLeft: `${piece.gap[1]}px`, offset: offsetAt(m2) },
            { width: `${widths[2] ?? 0}px`, marginLeft: `${piece.gap[2]}px`, offset: offsetAt(m2 + meltSpan) },
            { width: `${widths[2] ?? 0}px`, marginLeft: `${piece.gap[2]}px`, offset: 1 },
          ],
          { duration: MELT_DURATION_MS, easing: "linear" },
        );

        const [enSpan, hiSpan, taSpan] = spans;
        if (enSpan) {
          animate(
            enSpan,
            track([
              [0, off],
              [250 + stagger, off],
              [500 + stagger, on],
              [m1, on],
              [m1 + 360, off],
              [MELT_DURATION_MS, off],
            ]),
            { duration: MELT_DURATION_MS, easing: "linear" },
          );
        }
        if (hiSpan) {
          animate(
            hiSpan,
            track([
              [0, off],
              [m1, off],
              [m1 + 360, on],
              [m2, on],
              [m2 + meltSpan, off],
              [MELT_DURATION_MS, off],
            ]),
            { duration: MELT_DURATION_MS, easing: "linear" },
          );
        }
        if (taSpan) {
          animate(
            taSpan,
            track([
              [0, off],
              [m2, off],
              [m2 + meltSpan, on],
              [MELT_DURATION_MS, on],
            ]),
            { duration: MELT_DURATION_MS, easing: "linear" },
          );
        }
      });

      // Switch the SVG threshold filter off while letters stand still so edges stay crisp.
      const meltStep = (ms: number, filter: string): Keyframe => ({
        filter,
        offset: ms / MELT_DURATION_MS,
        easing: "steps(1, end)",
      });
      animate(
        wordmark,
        [
          meltStep(0, MELT_FILTER),
          meltStep(745, "none"),
          meltStep(760, MELT_FILTER),
          meltStep(1365, "none"),
          meltStep(1560, MELT_FILTER),
          meltStep(2225, "none"),
          { filter: "none", offset: 1 },
        ],
        { duration: MELT_DURATION_MS, easing: "linear" },
      );

      animate(
        wordmark,
        [
          { opacity: 1, transform: "scale(1)" },
          { opacity: 0, transform: "scale(2.2)" },
        ],
        { duration: 260, delay: zoomDelay, fill: "forwards" },
      );
    }

    if (overlayRef.current) {
      animate(overlayRef.current, [{ opacity: 1 }, { opacity: 0 }], {
        duration: REVEAL_DURATION_MS,
        delay: zoomDelay + REVEAL_OFFSET_MS,
        fill: "forwards",
      });
    }

    if (contentRef.current) {
      animate(contentRef.current, [{ transform: "scale(0.92)" }, { transform: "scale(1)" }], {
        duration: REVEAL_DURATION_MS,
        delay: zoomDelay + REVEAL_OFFSET_MS,
        fill: "none",
      });
    }

    animationsRef.current = animations;
    timersRef.current = [
      window.setTimeout(clearLaunchingClass, zoomDelay + REVEAL_OFFSET_MS),
      window.setTimeout(() => {
        clearLaunchingClass();
        setDone(true);
      }, totalMs),
    ];

    return stopAll;
  }, [contentRef, done, mode, stopAll]);

  if (done || mode === "none") return null;

  return (
    <div ref={overlayRef} className="splash" data-testid="splash" data-mode={mode} onClick={skip}>
      <svg ref={logoRef} className="splash-logo" viewBox="198 198 628 628" aria-label="Wispr Free logo">
        {LOGO_BARS.map((bar, index) => (
          <rect key={index} x={bar.x} y={bar.y} width={67} height={bar.height} rx={33.5} fill={bar.fill} />
        ))}
      </svg>

      {mode === "full" && (
        <>
          <svg className="splash-defs" width="0" height="0" aria-hidden="true">
            <defs>
              <filter id="splash-melt" x="-20%" y="-40%" width="140%" height="180%" colorInterpolationFilters="sRGB">
                <feColorMatrix values="1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 0 0 0 16 -5.5" />
              </filter>
            </defs>
          </svg>
          <div ref={wordmarkRef} className="splash-wordmark" role="img" aria-label="Wispr Free in English, Hindi and Tamil">
            {SPLASH_WORDMARK.map((piece) => (
              <div key={piece.en} className="splash-slot">
                <span lang="en">{piece.en}</span>
                <span lang="hi">{piece.hi}</span>
                <span lang="ta">{piece.ta}</span>
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}
