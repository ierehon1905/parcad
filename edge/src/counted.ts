/**
 * Everything parcad.dev's pages count: the landing page's steps and ParCAD
 * web's, each under a name from here and nothing else. The pages that send
 * them (`client/counter.ts`) and the edge that keeps them (`page-counts.ts`)
 * both read this list, so a name on one side only does not compile.
 *
 * A name is counted at most once per page load, so every number reads against
 * `opened`: of a hundred loads, twelve exported.
 */

/** Where a page load that came from outside parcad.dev came from. */
const FROM = [
  "from_nowhere",
  "from_search",
  "from_ai_chat",
  "from_social",
  "from_video",
  "from_github",
  "from_elsewhere",
] as const;

/** The landing page: what was read, and which way in was taken. */
const SITE = [
  "opened",
  "opened_on_phone",
  ...FROM,
  "page_home",
  "page_chatgpt",
  "page_claude",
  "page_cursor",
  "page_perplexity",
  "page_3d-printing",
  "page_ai-cad-tools",
  "page_ai-cad-benchmark",
  "page_other",
  "to_chatgpt",
  "to_claude",
  "to_web",
  "to_download",
  "to_github",
  "copied_address",
  "copied_brew",
  "copied_other",
] as const;

/** ParCAD web: whether somebody who opened it got a part, and with what. */
const APP = [
  "opened",
  "opened_on_phone",
  "kernel_failed",
  "built",
  "build_failed",
  "edited",
  "part_opened",
  "part_made",
  "print_view",
  "photo_view",
  "section",
  "exported_3mf",
  "exported_stl",
  "exported_step",
  "export_failed",
  "sign_in",
  "assistant_asked",
  "agent_link_opened",
  "to_download",
] as const;

/**
 * By where the page was: ParCAD web signed out is `web`, signed in is
 * `account`. Where a signed-in page came from is mostly the sign-in, so only
 * the other two count it.
 */
export const COUNTED = { site: SITE, web: [...APP, ...FROM, "from_landing"], account: APP } as const;

export type Surface = keyof typeof COUNTED;
export type Step<S extends Surface> = (typeof COUNTED)[S][number];
export type From = (typeof FROM)[number];

/** Where the pages send their counts, on their own origin. */
export const COUNT_PATH = "/counted";
