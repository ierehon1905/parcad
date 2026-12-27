/**
 * The stylesheet's colours, for the scene: what means something in the window
 * wears the same token in the viewport. Every other colour there is the scene's
 * own shading palette and is deliberately not a token: nothing in the DOM wears
 * them.
 */

const cache = new Map<string, number>();

/** Read when first asked for: a custom property does not resolve until the CSS is in. */
function tokenHex(token: string): number {
  let hex = cache.get(token);
  if (hex === undefined) {
    const read = getComputedStyle(document.documentElement).getPropertyValue(token).trim();
    if (!/^#[0-9a-f]{6}$/i.test(read)) {
      throw new Error(`${token} read as ${read || "nothing"}; the viewport takes it from @theme in app/src/tokens.css.`);
    }
    hex = Number.parseInt(read.slice(1), 16);
    cache.set(token, hex);
  }
  return hex;
}

/** A token's colour for a material: `#rrggbb`. */
export const tokenColor = (token: string) => `#${tokenHex(token).toString(16).padStart(6, "0")}`;

/** `--color-gold`, *the one you are pointing at*, as the editor's treatment mark is. */
export const goldHex = () => tokenHex("--color-gold");
export const gold = () => tokenColor("--color-gold");

/** `--color-accent`: what a line of the script made. Gold vanishes on a part's own warm colours, this does not. */
export const accentHex = () => tokenHex("--color-accent");

/** `--color-note`: what the print check flags, the colour its row wears in Problems. */
export const noteHex = () => tokenHex("--color-note");
