/**
 * What visitors do on the landing page, for parcad.dev's anonymous daily
 * totals: the pages read, and the ways in taken. The names are
 * `edge/src/counted.ts`; a build that names no address counts nothing.
 */

import { useEffect } from "react";
import { useLocation } from "react-router";

import { arrivedFrom, counter, onPhone } from "../../edge/client/counter";
import { COUNTED, type Step } from "../../edge/src/counted";
import { ADD_TO_CLAUDE, CHATGPT, GH, HOSTED, RELEASES, WEB } from "./content";

type SiteStep = Step<"site">;

const to: string | undefined = import.meta.env.VITE_PARCAD_COUNTS;

let sending: ((step: SiteStep) => void) | undefined;

/** The page is also drawn once at build time, where there is no browser to count in. */
function count(step: SiteStep) {
  if (!to || typeof document === "undefined") return;
  sending ??= counter("site", to);
  sending(step);
}

/** Every way in the page offers, the most particular address first: Releases is under the repository. */
const WAYS_IN: [string, SiteStep][] = [
  [CHATGPT, "to_chatgpt"],
  [ADD_TO_CLAUDE, "to_claude"],
  [WEB, "to_web"],
  [RELEASES, "to_download"],
  [GH, "to_github"],
];

function pageOf(pathname: string): SiteStep {
  const name = `page_${pathname.split("/").filter(Boolean).pop() ?? "home"}`;
  return COUNTED.site.find((step) => step === name) ?? "page_other";
}

/** Something was copied to paste elsewhere: the server's address, the install line, or a command or request. */
export function countCopy(text: string) {
  count(text === HOSTED ? "copied_address" : text.startsWith("brew ") ? "copied_brew" : "copied_other");
}

/** Counts this page load, each page read in it, and each way in taken. */
export function useCounts() {
  const { pathname } = useLocation();
  useEffect(() => {
    count("opened");
    if (onPhone()) count("opened_on_phone");
    const from = arrivedFrom();
    if (from) count(from);
    const followed = (event: MouseEvent) => {
      if (event.button > 1) return;
      const link = event.target instanceof Element ? event.target.closest("a") : null;
      const way = link && WAYS_IN.find(([address]) => link.href.startsWith(address));
      if (way) count(way[1]);
    };
    // A middle click opens a link too, and is no `click`.
    document.addEventListener("click", followed);
    document.addEventListener("auxclick", followed);
    return () => {
      document.removeEventListener("click", followed);
      document.removeEventListener("auxclick", followed);
    };
  }, []);
  useEffect(() => count(pageOf(pathname)), [pathname]);
}
