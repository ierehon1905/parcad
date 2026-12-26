/// <reference types="vite/client" />

/** The app's version, defined by vite.viewer.config.ts for the in-chat viewer. */
declare const __PARCAD_VERSION__: string;

interface ImportMetaEnv {
  /** The relay ParCAD web opens itself to agents through, e.g. `https://relay.example`. */
  readonly VITE_PARCAD_RELAY?: string;
  readonly VITE_PARCAD_PAGE?: string;
  /** The hosted ParCAD that ParCAD web signs in to, e.g. `https://mcp.parcad.dev`; unset, the site offers no sign-in. */
  readonly VITE_PARCAD_ACCOUNT?: string;
  /** Where parcad.dev's pages post their anonymous daily totals, `/counted`; unset, nothing is counted. */
  readonly VITE_PARCAD_COUNTS?: string;
}
