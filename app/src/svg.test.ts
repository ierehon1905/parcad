/**
 * `svg()`: a whole SVG file read into one solid per colour. The geometry is
 * held by eval/cases/svg-colour-layers.json; these hold what the file says.
 */
import { describe, expect, test } from "bun:test";
import { build, printedTogether, svg } from "./dsl";
import { readSvg } from "./svg-file";

describe("reading an SVG file", () => {
  test("colours are read in every way an editor writes them, and a group passes its fill on", () => {
    const drawing = readSvg(`<svg viewBox="0 0 10 10">
      <rect width="1" height="1" fill="#abc"/>
      <rect width="1" height="1" style="fill: rgb(255, 0, 0)"/>
      <g fill="navy"><circle r="1"/><circle r="1" fill="#00FF0080"/></g>
      <path d="M0 0 L1 0 L0 1 Z"/>
    </svg>`);
    expect(drawing.shapes.map((s) => s.color)).toEqual(["#aabbcc", "#ff0000", "#000080", "#00ff00", "#000000"]);
  });

  test("a style attribute beats a class rule, which beats an attribute", () => {
    const drawing = readSvg(`<svg viewBox="0 0 10 10"><style>.a { fill: #111111 } path { fill-rule: evenodd }</style>
      <path class="a" fill="#222222" d="M0 0 L1 0 L0 1 Z"/>
      <path class="a" fill="#222222" style="fill:#333333" d="M0 0 L1 0 L0 1 Z"/>
    </svg>`);
    expect(drawing.shapes.map((s) => [s.color, s.fillRule])).toEqual([
      ["#111111", "evenodd"],
      ["#333333", "evenodd"],
    ]);
  });

  test("transforms compose from the outermost group in, and hidden or unfilled shapes paint nothing", () => {
    const drawing = readSvg(`<svg viewBox="0 0 10 10">
      <g transform="translate(5 0)"><g transform="scale(2)"><rect width="1" height="1" transform="rotate(90)"/></g></g>
      <rect width="1" height="1" display="none"/>
      <g style="display:none"><rect width="1" height="1"/></g>
      <rect width="1" height="1" fill="none"/>
      <rect width="1" height="1" opacity="0"/>
    </svg>`);
    expect(drawing.shapes).toHaveLength(1);
    const [a, b, c, d, e, f] = drawing.shapes[0].transform;
    expect([a, b, c, d, e, f].map((v) => Math.round(v * 1e9) / 1e9)).toEqual([0, 2, -2, 0, 5, 0]);
  });

  test("Figma's clip to its frame cuts nothing and is passed over; a clip that cuts is refused", () => {
    const framed = (w: number) =>
      `<svg width="24" height="24" viewBox="0 0 24 24"><g clip-path="url(#clip0_1_2)"><path d="M2 2 H22 V22 Z" fill="#0f62fe"/></g>` +
      `<defs><clipPath id="clip0_1_2"><rect width="${w}" height="24" fill="white"/></clipPath></defs></svg>`;
    expect(readSvg(framed(24)).shapes.map((s) => s.color)).toEqual(["#0f62fe"]);
    expect(() => readSvg(framed(12))).toThrow("clip-path");
  });

  test("a width in millimetres sets the scale, and pixels do not", () => {
    expect(readSvg(`<svg width="60mm" height="30mm" viewBox="0 0 120 60"><rect width="1" height="1"/></svg>`).mmPerUnit).toBe(0.5);
    expect(readSvg(`<svg width="120" height="60" viewBox="0 0 120 60"><rect width="1" height="1"/></svg>`).mmPerUnit).toBeUndefined();
  });

  test("what changes the painting and is not read is refused, naming the fix", () => {
    const refuses = (body: string, fix: string) => expect(() => readSvg(`<svg viewBox="0 0 10 10">${body}</svg>`)).toThrow(fix);
    refuses(`<rect width="1" height="1" fill="none" stroke="black"/>`, "Stroke to Path");
    refuses(`<rect width="1" height="1" fill="url(#g)"/>`, "flat fill");
    refuses(`<text>LEO</text>`, "Object to Path");
    refuses(`<use href="#a"/>`, "Unlink Clone");
    refuses(`<rect id="badge" width="1" height="1" clip-path="url(#c)"/>`, `<rect id="badge">`);
    refuses(`<rect width="1" height="1" fill="papayawhip"/>`, "write it as hex");
    refuses(`<style>g > path { fill: red }</style>`, "Plain SVG");
  });
});

describe("svg()", () => {
  const logo = `<svg viewBox="0 0 40 20"><rect width="40" height="20" fill="#202020"/><circle cx="20" cy="10" r="6" fill="#f2f2ef"/></svg>`;

  test("each colour is a body in paint order, wearing its colour, ready for printedTogether", () => {
    const layers = svg(logo, 0.6, { width: 50 });
    expect(Object.keys(layers)).toEqual(["#202020", "#f2f2ef"]);
    const doc = build({ tag: printedTogether(layers) } as never);
    const bodies = (doc.nodes[doc.root] as { bodies: { name: string; printed_together?: string }[] }).bodies;
    expect(bodies.map((b) => [b.name, b.printed_together])).toEqual([
      ["#202020", "tag"],
      ["#f2f2ef", "tag"],
    ]);
    expect(doc.nodes.filter((n) => n.material).map((n) => (n.material as { color: string } | undefined)?.color).sort()).toEqual(["#202020", "#f2f2ef"]);
  });

  test("the field painted under the circle is cut by it, and the circle is not", () => {
    const doc = build({ tag: printedTogether(svg(logo, 0.6)) } as never);
    expect(doc.nodes.filter((n) => n.op === "difference")).toHaveLength(1);
  });

  test("only a later shape that covers some of it cuts a colour: a box overlapping its box, or an outline shared with it, does not", () => {
    const cuts = (body: string) => build({ art: printedTogether(svg(`<svg viewBox="0 0 60 40">${body}</svg>`, 1)) } as never).nodes.filter((n) => n.op === "difference").length;
    const circle = `<circle cx="15" cy="15" r="10" fill="red"/>`;
    expect(cuts(`${circle}<path d="M24 29 L29 24 L29 29 Z" fill="blue"/>`)).toBe(0);
    expect(cuts(`<path d="M0 0 H10 C12 4 8 6 10 10 H0 Z" fill="red"/><path d="M10 0 C12 4 8 6 10 10 H20 V0 Z" fill="blue"/>`)).toBe(0);
    expect(cuts(`${circle}<rect x="24.9" y="10" width="10" height="10" fill="blue"/>`)).toBe(1);
    const frame = `<path fill-rule="evenodd" d="M0 0 H30 V30 H0 Z M5 5 H25 V25 H5 Z" fill="red"/>`;
    expect(cuts(`${frame}<circle cx="15" cy="15" r="8" fill="blue"/>`)).toBe(cuts(frame + circle.replace("cx=\"15\"", "cx=\"50\"").replace("red", "blue")));
  });

  test("a shape under any later one whole leaves no layer", () => {
    const hidden = `<svg viewBox="0 0 60 40"><rect x="43" y="10" width="4" height="4" fill="red"/><circle cx="45" cy="12" r="6" fill="blue"/></svg>`;
    expect(Object.keys(svg(hidden, 1))).toEqual(["#0000ff"]);
    const same = `<svg viewBox="0 0 60 40"><circle cx="45" cy="12" r="6" fill="red"/><circle cx="45" cy="12" r="6" fill="blue"/></svg>`;
    expect(Object.keys(svg(same, 1))).toEqual(["#0000ff"]);
  });

  test("a shape a later rectangle covers whole leaves no layer, rather than an empty cut", () => {
    const covered = `<svg viewBox="0 0 20 20"><rect x="5" y="5" width="10" height="10" fill="red"/><rect width="20" height="20" fill="blue"/></svg>`;
    expect(Object.keys(svg(covered, 1))).toEqual(["#0000ff"]);
  });

  test("an attribute without quotes and a transform svg does not read are refused", () => {
    expect(() => svg(`<svg viewBox="0 0 1 1"><rect width=1 height=1/></svg>`, 1)).toThrow("needs quotes");
    expect(() => svg(`<svg viewBox="0 0 1 1"><rect width="1" height="1" transform="translate(1 0) perspective(3)"/></svg>`, 1)).toThrow("skewY only");
  });

  test("one path's d, an empty drawing and a bad option are refused with the fix", () => {
    expect(() => svg("M0 0 L1 0 L0 1 Z", 1)).toThrow("for one path's d, use svgPath");
    expect(() => svg(`<svg viewBox="0 0 1 1"><rect width="1" height="1" fill="none"/></svg>`, 1)).toThrow("no filled shape");
    expect(() => svg(logo, 1, { size: 50 } as never)).toThrow("width");
    expect(() => svg(logo, 0)).toThrow("above zero");
    expect(() => svg(`<svg viewBox="0 0 1 1"><path id="logo" d="M0 0 L1 Q"/></svg>`, 1)).toThrow('<path id="logo">');
  });
});
