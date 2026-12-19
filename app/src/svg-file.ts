/**
 * A whole SVG file read into the filled shapes it draws, each with its path
 * data, the transform it is drawn through, its colour and its fill rule, in
 * the order a viewer paints them. Nothing here builds geometry: `svg()` in
 * `dsl.ts` does, from these. Written by hand because a script's sandbox has
 * no DOM, and the subset an SVG editor exports is small.
 */

/** An SVG transform matrix `[a, b, c, d, e, f]`: x' = a x + c y + e, y' = b x + d y + f. */
export type Affine = [number, number, number, number, number, number];

/** One filled shape, as path data in its own coordinates and the transform to the drawing's. */
export interface DrawnShape {
  d: string;
  transform: Affine;
  /** `#rrggbb`, lower case. */
  color: string;
  fillRule: "nonzero" | "evenodd";
  /** The element as a reader would find it in the file: `<path id="logo">`, `the 3rd <rect>`. */
  element: string;
}

export interface Drawing {
  /** `[x, y, width, height]` in the drawing's own units, when the root `<svg>` says. */
  viewBox?: [number, number, number, number];
  /** The root's `width` and `height` in its own units, when it gives them. */
  size?: [number, number];
  /** Millimetres per unit, when the root's `width` is in a physical unit. */
  mmPerUnit?: number;
  shapes: DrawnShape[];
}

const IDENTITY: Affine = [1, 0, 0, 1, 0, 0];

export function multiply(m: Affine, n: Affine): Affine {
  return [
    m[0] * n[0] + m[2] * n[1],
    m[1] * n[0] + m[3] * n[1],
    m[0] * n[2] + m[2] * n[3],
    m[1] * n[2] + m[3] * n[3],
    m[0] * n[4] + m[2] * n[5] + m[4],
    m[1] * n[4] + m[3] * n[5] + m[5],
  ];
}

export function apply(m: Affine, x: number, y: number): [number, number] {
  return [m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]];
}

/** A transform that keeps circles circles: a turn, a uniform scale, a move, and perhaps a mirror. */
export function isSimilarity(m: Affine): boolean {
  const [a, b, c, d] = m;
  const scale = Math.max(Math.hypot(a, b), Math.hypot(c, d), 1e-300);
  return Math.abs(a * c + b * d) < 1e-9 * scale * scale && Math.abs(Math.hypot(a, b) - Math.hypot(c, d)) < 1e-9 * scale;
}

interface Element {
  name: string;
  attributes: Record<string, string>;
  children: Element[];
  text: string;
  /** 1-based among siblings of the same name, for a refusal that names it. */
  ordinal: number;
}

const ENTITIES: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'" };

function decode(text: string): string {
  return text.replace(/&(#x[0-9a-f]+|#\d+|\w+);/gi, (whole, code: string) => {
    if (code[0] === "#") return String.fromCodePoint(code[1] === "x" || code[1] === "X" ? parseInt(code.slice(2), 16) : parseInt(code.slice(1), 10));
    return ENTITIES[code] ?? whole;
  });
}

/** The element tree of an XML document: tags, attributes and text, no namespaces resolved. */
function parseXml(source: string): Element {
  const root: Element = { name: "#document", attributes: {}, children: [], text: "", ordinal: 1 };
  const stack: Element[] = [root];
  const tag = /<!--[\s\S]*?-->|<!\[CDATA\[([\s\S]*?)\]\]>|<![^>]*>|<\?[\s\S]*?\?>|<(\/?)([\w:.-]+)((?:\s+[\w:.-]+\s*=\s*(?:"[^"]*"|'[^']*'))*)\s*(\/?)>|([^<]+)|(<[^>]*>?)/g;
  const attribute = /([\w:.-]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g;
  for (const match of source.matchAll(tag)) {
    const [whole, cdata, closing, name, attrs, selfClosing, text, unread] = match;
    const top = stack[stack.length - 1];
    if (unread !== undefined) {
      throw new Error(`svg could not read the tag ${JSON.stringify(unread.slice(0, 60))}; every attribute needs quotes, as fill="#202020"`);
    } else if (cdata !== undefined) {
      top.text += cdata;
    } else if (text !== undefined) {
      top.text += decode(text);
    } else if (name === undefined) {
      if (whole.startsWith("<") && !whole.startsWith("<!") && !whole.startsWith("<?")) {
        throw new Error(`svg could not read the tag ${JSON.stringify(whole.slice(0, 40))}; is the file whole?`);
      }
    } else if (closing) {
      if (top.name !== name) {
        throw new Error(`svg found </${name}> where <${top.name}> was still open; the file is not well-formed XML`);
      }
      stack.pop();
    } else {
      const attributes: Record<string, string> = {};
      for (const [, key, double, single] of (attrs ?? "").matchAll(attribute)) attributes[key] = decode(double ?? single ?? "");
      const ordinal = top.children.filter((c) => c.name === name).length + 1;
      const element: Element = { name, attributes, children: [], text: "", ordinal };
      top.children.push(element);
      if (!selfClosing) stack.push(element);
    }
  }
  if (stack.length > 1) throw new Error(`svg reached the end with <${stack[stack.length - 1].name}> still open; the file is cut short`);
  return root;
}

const NAMED_COLORS: Record<string, string> = {
  black: "#000000", white: "#ffffff", red: "#ff0000", lime: "#00ff00", blue: "#0000ff", yellow: "#ffff00",
  cyan: "#00ffff", aqua: "#00ffff", magenta: "#ff00ff", fuchsia: "#ff00ff", silver: "#c0c0c0", gray: "#808080",
  grey: "#808080", maroon: "#800000", olive: "#808000", green: "#008000", purple: "#800080", teal: "#008080",
  navy: "#000080", orange: "#ffa500", pink: "#ffc0cb", brown: "#a52a2a", gold: "#ffd700", darkgray: "#a9a9a9",
  darkgrey: "#a9a9a9", lightgray: "#d3d3d3", lightgrey: "#d3d3d3", darkblue: "#00008b", darkgreen: "#006400",
  darkred: "#8b0000", lightblue: "#add8e6", lightgreen: "#90ee90", skyblue: "#87ceeb", violet: "#ee82ee",
  indigo: "#4b0082", crimson: "#dc143c", coral: "#ff7f50", salmon: "#fa8072", tomato: "#ff6347", beige: "#f5f5dc",
  ivory: "#fffff0", khaki: "#f0e68c", tan: "#d2b48c", chocolate: "#d2691e", whitesmoke: "#f5f5f5",
  dimgray: "#696969", dimgrey: "#696969", slategray: "#708090", slategrey: "#708090", turquoise: "#40e0d0",
  limegreen: "#32cd32", forestgreen: "#228b22", royalblue: "#4169e1", steelblue: "#4682b4", hotpink: "#ff69b4",
};

/** A paint as `#rrggbb`, `"none"`, or the reason it cannot be read. */
function readPaint(value: string, currentColor: string | undefined, where: string): string {
  const v = value.trim().toLowerCase();
  if (v === "none" || v === "transparent") return "none";
  if (v === "currentcolor") {
    if (!currentColor) throw new Error(`${where} is filled with currentColor and nothing above it sets color; give it a fill such as fill="#202020"`);
    return readPaint(currentColor, undefined, where);
  }
  if (v.startsWith("url(")) {
    throw new Error(
      `${where} is filled with a gradient or pattern (${value.trim()}), and a print has one colour per region; ` +
        "give it a flat fill such as fill=\"#202020\" (in Inkscape, set the fill to a flat colour)",
    );
  }
  const hex = /^#([0-9a-f]{3,8})$/.exec(v);
  if (hex) {
    const digits = hex[1];
    if (digits.length === 3 || digits.length === 4) return "#" + [...digits.slice(0, 3)].map((c) => c + c).join("");
    if (digits.length === 6 || digits.length === 8) return "#" + digits.slice(0, 6);
  }
  const rgb = /^rgba?\(\s*([\d.]+%?)\s*[, ]\s*([\d.]+%?)\s*[, ]\s*([\d.]+%?)/.exec(v);
  if (rgb) {
    const byte = (s: string) => Math.max(0, Math.min(255, Math.round(s.endsWith("%") ? (parseFloat(s) * 255) / 100 : parseFloat(s))));
    return "#" + [rgb[1], rgb[2], rgb[3]].map((s) => byte(s).toString(16).padStart(2, "0")).join("");
  }
  if (NAMED_COLORS[v]) return NAMED_COLORS[v];
  throw new Error(`${where} has the colour ${JSON.stringify(value.trim())}, which svg does not read; write it as hex, such as "#202020"`);
}

/** `transform="..."` as one matrix. */
function readTransform(value: string, where: string): Affine {
  let m: Affine = IDENTITY;
  const call = /(matrix|translate|scale|rotate|skewX|skewY)\s*\(([^)]*)\)/g;
  let read = 0;
  for (const [whole, name, args] of value.matchAll(call)) {
    read += whole.length;
    const n = args.split(/[\s,]+/).filter(Boolean).map(Number);
    if (n.some((x) => !Number.isFinite(x))) throw new Error(`${where} has transform ${JSON.stringify(whole)} with an argument that is not a number`);
    const rad = ((n[0] ?? 0) * Math.PI) / 180;
    let t: Affine;
    if (name === "matrix" && n.length === 6) t = n as Affine;
    else if (name === "translate" && n.length >= 1) t = [1, 0, 0, 1, n[0], n[1] ?? 0];
    else if (name === "scale" && n.length >= 1) t = [n[0], 0, 0, n[1] ?? n[0], 0, 0];
    else if (name === "rotate" && n.length >= 1) {
      const turn: Affine = [Math.cos(rad), Math.sin(rad), -Math.sin(rad), Math.cos(rad), 0, 0];
      t = n.length >= 3 ? multiply(multiply([1, 0, 0, 1, n[1], n[2]], turn), [1, 0, 0, 1, -n[1], -n[2]]) : turn;
    } else if (name === "skewX" && n.length === 1) t = [1, 0, Math.tan(rad), 1, 0, 0];
    else if (name === "skewY" && n.length === 1) t = [1, Math.tan(rad), 0, 1, 0, 0];
    else throw new Error(`${where} has transform ${JSON.stringify(whole)}, which takes other arguments`);
    m = multiply(m, t);
  }
  const left = value.replace(call, "").replace(/[\s,]/g, "");
  if (left.length > 0 || (read === 0 && value.trim().length > 0)) {
    throw new Error(`${where} has transform ${JSON.stringify(value)}, and svg reads matrix, translate, scale, rotate, skewX and skewY only`);
  }
  return m;
}

/** A length attribute in the drawing's units; a percentage or a unit other than px is refused. */
function readLength(value: string | undefined, fallback: number, where: string, name: string): number {
  if (value === undefined) return fallback;
  const m = /^\s*(-?[\d.]+(?:e-?\d+)?)\s*(px)?\s*$/i.exec(value);
  if (!m) throw new Error(`${where} has ${name}="${value}", and svg reads lengths as plain numbers in the drawing's units`);
  return parseFloat(m[1]);
}

const PHYSICAL_MM: Record<string, number> = { mm: 1, cm: 10, in: 25.4, pt: 25.4 / 72, pc: 25.4 / 6 };

/** The `width` of the root `<svg>`: its number, and millimetres per unit when it carries a physical unit. */
function rootLength(value: string | undefined): { value: number; mm?: number } | undefined {
  const m = value && /^\s*([\d.]+)\s*(mm|cm|in|pt|pc|px)?\s*$/i.exec(value);
  if (!m) return undefined;
  const unit = m[2]?.toLowerCase();
  return { value: parseFloat(m[1]), mm: unit && PHYSICAL_MM[unit] ? parseFloat(m[1]) * PHYSICAL_MM[unit] : undefined };
}

/** The declarations of a `style` attribute or a CSS rule. */
function declarations(text: string): Record<string, string> {
  const out: Record<string, string> = {};
  for (const part of text.split(";")) {
    const at = part.indexOf(":");
    if (at > 0) out[part.slice(0, at).trim().toLowerCase()] = part.slice(at + 1).trim();
  }
  return out;
}

interface Rule {
  selector: { className?: string; element?: string };
  declarations: Record<string, string>;
}

/** The rules of `<style>` blocks: class and element selectors only, refusing any other so a colour is never lost. */
function readStyles(root: Element): Rule[] {
  const rules: Rule[] = [];
  const visit = (e: Element) => {
    if (e.name === "style") {
      const css = e.text.replace(/\/\*[\s\S]*?\*\//g, "");
      for (const [, selectors, body] of css.matchAll(/([^{}]+)\{([^}]*)\}/g)) {
        for (const raw of selectors.split(",")) {
          const s = raw.trim();
          if (!s) continue;
          const decl = declarations(body);
          if (/^\.[\w-]+$/.test(s)) rules.push({ selector: { className: s.slice(1) }, declarations: decl });
          else if (/^[a-z]+$/i.test(s)) rules.push({ selector: { element: s.toLowerCase() }, declarations: decl });
          else if (s.startsWith("@")) continue;
          else {
            throw new Error(
              `svg reads class (.name) and element (path) selectors in <style>, and this file has ${JSON.stringify(s)}; ` +
                "save it as plain SVG with the colours as attributes (Inkscape: Save As › Plain SVG)",
            );
          }
        }
      }
    }
    e.children.forEach(visit);
  };
  visit(root);
  return rules;
}

/** The properties that pass from a group to what it holds. */
interface Inherited {
  fill: string | undefined;
  fillRule: string | undefined;
  color: string | undefined;
  stroke: string | undefined;
  visibility: string | undefined;
  transform: Affine;
}

const GEOMETRY = new Set(["path", "rect", "circle", "ellipse", "polygon", "polyline", "line"]);
const IGNORED = new Set(["defs", "title", "desc", "metadata", "style", "symbol", "linearGradient", "radialGradient", "pattern", "filter", "marker", "clipPath", "mask", "sodipodi:namedview", "inkscape:grid"]);
const REFUSED: Record<string, string> = {
  use: "a clone (<use>); unlink it first (Inkscape: Edit › Clone › Unlink Clone)",
  text: "text; turn it into paths first (Inkscape: Path › Object to Path)",
  image: "a raster image; trace it into paths first (Inkscape: Path › Trace Bitmap)",
  svg: "an <svg> inside the drawing; ungroup or flatten it first",
  foreignObject: "a foreignObject, which holds no shapes",
  switch: "a <switch>; keep the one branch you mean",
};

function describeElement(e: Element): string {
  const id = e.attributes.id ? ` id="${e.attributes.id}"` : "";
  return id ? `<${e.name}${id}>` : `the ${ordinalWord(e.ordinal)} <${e.name}>`;
}

function ordinalWord(n: number): string {
  const suffix = n % 100 >= 11 && n % 100 <= 13 ? "th" : ["th", "st", "nd", "rd"][n % 10] ?? "th";
  return `${n}${suffix}`;
}

/** A basic shape as path data, or undefined for one with no area. */
function shapePath(e: Element, where: string): string | undefined {
  const a = e.attributes;
  switch (e.name) {
    case "path":
      return a.d;
    case "rect": {
      const x = readLength(a.x, 0, where, "x");
      const y = readLength(a.y, 0, where, "y");
      const w = readLength(a.width, 0, where, "width");
      const h = readLength(a.height, 0, where, "height");
      if (!(w > 0 && h > 0)) return undefined;
      let rx = a.rx !== undefined ? readLength(a.rx, 0, where, "rx") : a.ry !== undefined ? readLength(a.ry, 0, where, "ry") : 0;
      let ry = a.ry !== undefined ? readLength(a.ry, 0, where, "ry") : rx;
      rx = Math.min(rx, w / 2);
      ry = Math.min(ry, h / 2);
      if (!(rx > 0 && ry > 0)) return `M${x} ${y}H${x + w}V${y + h}H${x}Z`;
      return (
        `M${x + rx} ${y}H${x + w - rx}A${rx} ${ry} 0 0 1 ${x + w} ${y + ry}V${y + h - ry}` +
        `A${rx} ${ry} 0 0 1 ${x + w - rx} ${y + h}H${x + rx}A${rx} ${ry} 0 0 1 ${x} ${y + h - ry}` +
        `V${y + ry}A${rx} ${ry} 0 0 1 ${x + rx} ${y}Z`
      );
    }
    case "circle":
    case "ellipse": {
      const cx = readLength(a.cx, 0, where, "cx");
      const cy = readLength(a.cy, 0, where, "cy");
      const rx = e.name === "circle" ? readLength(a.r, 0, where, "r") : readLength(a.rx, 0, where, "rx");
      const ry = e.name === "circle" ? rx : readLength(a.ry, 0, where, "ry");
      if (!(rx > 0 && ry > 0)) return undefined;
      return `M${cx - rx} ${cy}A${rx} ${ry} 0 1 0 ${cx + rx} ${cy}A${rx} ${ry} 0 1 0 ${cx - rx} ${cy}Z`;
    }
    case "polygon":
    case "polyline": {
      const n = (a.points ?? "").split(/[\s,]+/).filter(Boolean).map(Number);
      if (n.length < 6 || n.some((v) => !Number.isFinite(v))) return undefined;
      let d = `M${n[0]} ${n[1]}`;
      for (let i = 2; i + 1 < n.length; i += 2) d += `L${n[i]} ${n[i + 1]}`;
      return d + "Z";
    }
    default:
      return undefined;
  }
}

/** Read an SVG file's text into the filled shapes it paints. */
export function readSvg(source: string): Drawing {
  const doc = parseXml(source);
  const root = doc.children.find((e) => e.name === "svg");
  if (!root) throw new Error("svg found no <svg> element; pass the whole file's text, from <svg to </svg>");
  const rules = readStyles(root);
  const shapes: DrawnShape[] = [];

  const viewBoxNumbers = root.attributes.viewBox?.trim().split(/[\s,]+/).map(Number);
  const viewBox = viewBoxNumbers && viewBoxNumbers.length === 4 && viewBoxNumbers.every(Number.isFinite) && viewBoxNumbers[2] > 0 && viewBoxNumbers[3] > 0
    ? (viewBoxNumbers as [number, number, number, number])
    : undefined;
  const width = rootLength(root.attributes.width);
  const height = rootLength(root.attributes.height);
  const size = width && height ? ([width.value, height.value] as [number, number]) : undefined;
  const mmPerUnit = width?.mm !== undefined ? width.mm / (viewBox ? viewBox[2] : width.value) : undefined;

  // Figma wraps every export in a clip to its frame: one rectangle over the whole drawing, which cuts nothing off it.
  const clips = new Map<string, Element>();
  const collect = (e: Element) => {
    if (e.name === "clipPath" && e.attributes.id) clips.set(e.attributes.id, e);
    e.children.forEach(collect);
  };
  collect(root);
  const clipsNothing = (value: string | undefined): boolean => {
    const id = value && /^url\(\s*#([^)\s]+)\s*\)$/.exec(value.trim())?.[1];
    const clip = id ? clips.get(id) : undefined;
    if (!clip || clip.children.length !== 1 || clip.attributes.transform || clip.attributes.clipPathUnits === "objectBoundingBox") return false;
    const [rect] = clip.children;
    if (rect.name !== "rect" || rect.attributes.transform) return false;
    const frame = viewBox ?? (size ? [0, 0, size[0], size[1]] : undefined);
    if (!frame) return false;
    const x = parseFloat(rect.attributes.x ?? "0");
    const y = parseFloat(rect.attributes.y ?? "0");
    const w = parseFloat(rect.attributes.width ?? "0");
    const h = parseFloat(rect.attributes.height ?? "0");
    return x <= frame[0] && y <= frame[1] && x + w >= frame[0] + frame[2] && y + h >= frame[1] + frame[3];
  };

  const own = (e: Element): Record<string, string> => {
    const props: Record<string, string> = {};
    for (const key of ["fill", "fill-rule", "color", "stroke", "display", "visibility", "opacity", "fill-opacity"]) {
      if (e.attributes[key] !== undefined) props[key] = e.attributes[key];
    }
    for (const rule of rules) {
      const classes = (e.attributes.class ?? "").split(/\s+/);
      if (rule.selector.element === e.name || (rule.selector.className && classes.includes(rule.selector.className))) Object.assign(props, rule.declarations);
    }
    Object.assign(props, declarations(e.attributes.style ?? ""));
    return props;
  };

  const visit = (e: Element, inherited: Inherited) => {
    const where = describeElement(e);
    if (IGNORED.has(e.name)) return;
    if (e !== root && REFUSED[e.name]) throw new Error(`svg cannot read ${where}: it is ${REFUSED[e.name]}`);
    for (const attr of ["clip-path", "mask", "filter"]) {
      if (attr === "clip-path" && clipsNothing(e.attributes[attr])) continue;
      if (e.attributes[attr] !== undefined && e.attributes[attr] !== "none") {
        throw new Error(`svg cannot read ${where}: it has a ${attr}, which changes what is painted; apply or release it first (Inkscape: Object › Clip › Release, or Path › Intersection)`);
      }
    }
    const props = own(e);
    if (props.display?.trim() === "none") return;
    const state: Inherited = {
      fill: props.fill ?? inherited.fill,
      fillRule: props["fill-rule"] ?? inherited.fillRule,
      color: props.color ?? inherited.color,
      stroke: props.stroke ?? inherited.stroke,
      visibility: props.visibility ?? inherited.visibility,
      transform: e.attributes.transform !== undefined ? multiply(inherited.transform, readTransform(e.attributes.transform, where)) : inherited.transform,
    };
    if (e.name === "g" || e.name === "a" || e === root) {
      e.children.forEach((c) => visit(c, state));
      return;
    }
    if (!GEOMETRY.has(e.name)) return;
    if (state.visibility === "hidden" || state.visibility === "collapse") return;
    const opacity = parseFloat(props.opacity ?? "1") * parseFloat(props["fill-opacity"] ?? "1");
    if (opacity === 0) return;
    const paint = readPaint(state.fill ?? "black", state.color, where);
    if (paint === "none" || e.name === "line") {
      const stroke = state.stroke && state.stroke.trim().toLowerCase() !== "none";
      if (stroke) {
        throw new Error(
          `svg cannot read ${where}: it is drawn by its stroke, and svg builds filled regions only; ` +
            "turn the stroke into a shape first (Inkscape: Path › Stroke to Path)",
        );
      }
      return;
    }
    const d = shapePath(e, where);
    if (!d || !d.trim()) return;
    const rule = (state.fillRule ?? "nonzero").trim();
    if (rule !== "nonzero" && rule !== "evenodd") throw new Error(`${where} has fill-rule="${rule}"; it is nonzero or evenodd`);
    shapes.push({ d, transform: state.transform, color: paint, fillRule: rule, element: where });
  };

  visit(root, { fill: undefined, fillRule: undefined, color: undefined, stroke: undefined, visibility: undefined, transform: IDENTITY });
  return { viewBox, size, mmPerUnit, shapes };
}
