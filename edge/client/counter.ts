/**
 * The page's half of parcad.dev's daily totals (`../src/page-counts.ts`).
 *
 * Bundled into the landing page and ParCAD web, and only where a build names
 * the address to send to. It keeps nothing in the browser and makes no id: a
 * page load counts each step once, and the next load knows nothing of it.
 */

import type { From, Step, Surface } from "../src/counted";

/** Long enough to gather a page's first steps into one request. */
const REPORT_AFTER_MS = 5_000;

const PHONE = "(max-width: 40rem) and (pointer: coarse)";

/** Counts steps on `surface`, sent to `to`. A browser a script drives is a test, and is nobody. */
export function counter<S extends Surface>(surface: S, to: string): (step: Step<S>) => void {
  if (navigator.webdriver) return () => {};
  const counted = new Set<Step<S>>();
  let waiting: Step<S>[] = [];
  let pending: ReturnType<typeof setTimeout> | undefined;
  const report = () => {
    clearTimeout(pending);
    pending = undefined;
    if (!waiting.length) return;
    const steps = waiting;
    waiting = [];
    // Outlives the page, which a click on a way out is about to leave.
    navigator.sendBeacon(to, JSON.stringify({ on: surface, steps }));
  };
  addEventListener("pagehide", report);
  document.addEventListener("visibilitychange", () => {
    if (document.hidden) report();
  });
  return (step) => {
    if (counted.has(step)) return;
    counted.add(step);
    waiting.push(step);
    pending ??= setTimeout(report, REPORT_AFTER_MS);
  };
}

export const onPhone = () => matchMedia(PHONE).matches;

const SOURCES: [From, RegExp][] = [
  ["from_ai_chat", /(^|\.)(chatgpt\.com|openai\.com|claude\.ai|perplexity\.ai|gemini\.google\.com|copilot\.microsoft\.com|grok\.com|mistral\.ai|deepseek\.com)$/],
  ["from_search", /^(www\.)?(google\.[a-z.]+|bing\.com|duckduckgo\.com|yandex\.[a-z.]+|ya\.ru|ecosia\.org|search\.brave\.com|kagi\.com|baidu\.com|([a-z]+\.)?search\.yahoo\.com|startpage\.com)$/],
  ["from_video", /(^|\.)(youtube\.com|youtu\.be|tiktok\.com|vimeo\.com)$/],
  ["from_social", /(^|\.)(t\.co|x\.com|twitter\.com|reddit\.com|ycombinator\.com|linkedin\.com|lnkd\.in|facebook\.com|instagram\.com|threads\.net|threads\.com|t\.me|telegram\.org|bsky\.app|mastodon\.social|discord\.com)$/],
  ["from_github", /(^|\.)(github\.com|github\.io)$/],
];

/** `URL.parse`, which Safari has only from 18. */
function parsed(address: string): URL | undefined {
  try {
    return new URL(address);
  } catch {
    return undefined;
  }
}

/** Which kind of place a referrer is; undefined for a page of ours. */
export function placeOf(referrer: string): From | undefined {
  // An app that opens links names itself instead: `android-app://com.google.android.gm`.
  const host = parsed(referrer)?.hostname;
  if (!host) return "from_nowhere";
  if (host === "parcad.dev" || host.endsWith(".parcad.dev")) return undefined;
  return SOURCES.find(([, hosts]) => hosts.test(host))?.[0] ?? "from_elsewhere";
}

/**
 * Where this page load came from; undefined for a reload or a step back, which
 * came from nowhere new. `app` is ParCAD web's path, which tells the landing
 * page's link to it from one within it.
 */
export function arrivedFrom(): From | undefined;
export function arrivedFrom(app: string): From | "from_landing" | undefined;
export function arrivedFrom(app?: string): From | "from_landing" | undefined {
  const [load] = performance.getEntriesByType("navigation") as PerformanceNavigationTiming[];
  if (load && load.type !== "navigate") return undefined;
  const before = parsed(document.referrer);
  if (before?.origin === location.origin) return app && !before.pathname.startsWith(app) ? "from_landing" : undefined;
  return placeOf(document.referrer);
}
