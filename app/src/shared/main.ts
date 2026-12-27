/**
 * The page of a part shared by link (`shared_page.rs` writes it): this turns
 * its picture into the part, drawn as the window draws it. Everything else on
 * the page, the files included, works without this script.
 */

import "./shared.css";
import { VIEWS, Viewport } from "../viewport";
import { MESH_FORMAT, unpacked, type PackedMesh } from "../viewer/packed";

/** How far round the part stands when it appears, and how long it takes to face the page: enough to be seen to turn. */
const TURN_DEG = 55;
const TURN_MS = 1900;

function turned([x, y, z]: readonly [number, number, number], deg: number): [number, number, number] {
  const by = (deg * Math.PI) / 180;
  return [x * Math.cos(by) - y * Math.sin(by), x * Math.sin(by) + y * Math.cos(by), z];
}

async function draw(view: HTMLElement, from: string) {
  const reply = await fetch(from);
  if (!reply.ok) throw new Error(`the part's mesh answered ${reply.status}`);
  const packed = (await reply.json()) as PackedMesh & { format: string };
  if (packed.format !== MESH_FORMAT) throw new Error(`this page reads ${MESH_FORMAT} and was sent ${packed.format}`);
  const { geometry, bounds } = unpacked(packed);
  const stage = document.createElement("div");
  stage.className = "stage";
  view.append(stage);
  const viewport = new Viewport(stage, {}, true);
  viewport.setPicking(false);
  viewport.setGeometry(geometry, bounds);
  const still = matchMedia("(prefers-reduced-motion: reduce)").matches;
  viewport.look(still ? VIEWS.threeQuarter : turned(VIEWS.threeQuarter, -TURN_DEG), false);
  if (!still) viewport.look(VIEWS.threeQuarter, true, TURN_MS);
  // Over its picture only once a frame of it is painted: a tab in the background paints none.
  requestAnimationFrame(() => requestAnimationFrame(() => (view.dataset.drawn = "true")));
}

const view = document.getElementById("view");
const mesh = view?.dataset.mesh;
// Where it cannot be drawn, the picture stays, and the page is whole with it.
if (view && mesh) draw(view, mesh).catch((e: unknown) => console.error(e));
