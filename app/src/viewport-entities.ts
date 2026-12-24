/**
 * A body's kernel edges and corners as the viewport draws them: the visible
 * sets, the per-edge lines that are picked and lit, and the corner markers.
 */

import * as THREE from "three";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import { LineSegments2 } from "three/examples/jsm/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/examples/jsm/lines/LineSegmentsGeometry.js";
import type { VertexPoint } from "./entities";
import type { EdgeCurve, SceneLook, TargetVertex } from "./viewport";

/**
 * `--color-gold` from the stylesheet rather than a second copy of it.
 *
 * Gold means the same thing in the scene as it does in the DOM — *this is the
 * one you are pointing at* — and the editor's treatment mark and the target
 * preview already read it from the theme. Every other colour in this file is
 * the scene's own shading palette and is deliberately not a token: nothing in
 * the DOM wears them.
 *
 * Read lazily, because a custom property does not resolve until the CSS is in.
 */
let goldCache: string | undefined;
export function gold(): string {
  if (goldCache === undefined) {
    goldCache = getComputedStyle(document.documentElement).getPropertyValue("--color-gold").trim();
    if (!/^#[0-9a-f]{6}$/i.test(goldCache)) {
      throw new Error(
        `--color-gold read as ${goldCache || "nothing"}. The viewport takes it from ` +
          `the @theme block in app/src/style.css; a renamed or removed token lands here.`,
      );
    }
  }
  return goldCache;
}

export const goldHex = () => Number.parseInt(gold().slice(1), 16);

/**
 * Turn logical edges into a body's drawn sets — creases and tangents, one draw
 * each — and a line per edge that is not drawn but picked, and drawn gold once
 * pinned. A draw per edge was 4222 calls a frame on a 66-body part. A look that
 * gives edges a width draws its sets as screen-space lines: a GL line is one
 * device pixel, half a CSS pixel on a phone.
 */
export function edgeLines(
  edges: EdgeCurve[],
  look: SceneLook["edges"],
): { group: THREE.Group; lines: THREE.LineSegments[]; hairlines: THREE.LineSegments[]; wide: WideEdges[] } {
  const group = new THREE.Group();
  const lines: THREE.LineSegments[] = [];
  const creases: number[] = [];
  const tangents: number[] = [];
  for (const edge of edges) {
    const pts: number[] = [];
    for (let i = 0; i + 1 < edge.points.length; i++) {
      pts.push(...edge.points[i], ...edge.points[i + 1]);
    }
    const drawnWith = edge.tangent ? tangents : creases;
    for (const value of pts) drawnWith.push(value);
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.Float32BufferAttribute(pts, 3));
    const line = new THREE.LineSegments(
      geometry,
      // Not drawn until pinned (`paintEdge`), and still raycast: a raycaster does not read `material.visible`.
      new THREE.LineBasicMaterial({ color: goldHex(), visible: false }),
    );
    line.userData.edge = edge;
    line.castShadow = false;
    line.receiveShadow = false;
    line.renderOrder = 2;
    group.add(line);
    lines.push(line);
  }
  const hairlines: THREE.LineSegments[] = [];
  const wide: WideEdges[] = [];
  for (const [positions, tangent] of [
    [creases, false],
    [tangents, true],
  ] as const) {
    if (positions.length === 0) continue;
    if (look.width === undefined) {
      const geometry = new THREE.BufferGeometry();
      geometry.setAttribute("position", new THREE.Float32BufferAttribute(positions, 3));
      const line = new THREE.LineSegments(
        geometry,
        new THREE.LineBasicMaterial({ color: look.color, transparent: true, opacity: hairlineOpacity(tangent, look) }),
      );
      line.userData.tangent = tangent;
      hairlines.push(line);
      group.add(finishEdgeSet(line));
      continue;
    }
    const geometry = new LineSegmentsGeometry();
    geometry.setPositions(positions);
    const line = new LineSegments2(
      geometry,
      new LineMaterial({ color: look.color, transparent: look.opacity < 1, opacity: look.opacity }),
    );
    group.add(finishEdgeSet(line));
    wide.push({ line, width: tangent ? look.width * look.tangent : look.width });
  }
  return { group, lines, hairlines, wide };
}

/** A drawn set of edges is scenery to the pointer: each edge's own line is what is picked. */
function finishEdgeSet<T extends THREE.Object3D>(line: T): T {
  line.raycast = () => {};
  line.castShadow = false;
  line.renderOrder = 1;
  return line;
}

/** One weight of a body's wide edges, and its width in CSS px. */
export interface WideEdges {
  line: LineSegments2;
  width: number;
}

/** A hairline is one device pixel whatever it is, so a tangent edge is drawn fainter, not thinner. */
function hairlineOpacity(tangent: boolean, look: SceneLook["edges"]): number {
  return tangent ? look.opacity * look.tangent : look.opacity;
}

/** The corner sprite: white disc, ink ring, white glow — a shape a plain `PointsMaterial` cannot be. */
function cornerSprite(fill: string, ring: string): THREE.Texture {
  const size = 64;
  const canvas = document.createElement("canvas");
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext("2d")!;
  const centre = size / 2;

  // The glow first, and wider than the ring, or it is a smudge under the mark.
  ctx.shadowColor = "rgba(255,255,255,0.95)";
  ctx.shadowBlur = 9;
  ctx.fillStyle = "rgba(255,255,255,0.9)";
  ctx.beginPath();
  ctx.arc(centre, centre, 19, 0, Math.PI * 2);
  ctx.fill();
  ctx.shadowBlur = 0;

  ctx.beginPath();
  ctx.arc(centre, centre, 14, 0, Math.PI * 2);
  ctx.fillStyle = fill;
  ctx.fill();
  ctx.lineWidth = 5;
  ctx.strokeStyle = ring;
  ctx.stroke();

  const texture = new THREE.CanvasTexture(canvas);
  texture.colorSpace = THREE.SRGBColorSpace;
  return texture;
}

/** One material per state, shared by every corner. Lazy, so importing needs no DOM. */
const VERTEX_MATERIALS: Partial<Record<"hidden" | "hover" | "selected", THREE.PointsMaterial>> = {};

export function vertexMaterial(state: "hidden" | "hover" | "selected"): THREE.PointsMaterial {
  const existing = VERTEX_MATERIALS[state];
  if (existing) return existing;

  const made =
    state === "hidden"
      ? // Not drawn, but still raycast — see `paintVertex`.
        new THREE.PointsMaterial({ visible: false })
      : new THREE.PointsMaterial({
          map: cornerSprite(state === "selected" ? gold() : "#ffffff", "#0b0e13"),
          size: state === "selected" ? 15 : 13,
          sizeAttenuation: false,
          transparent: true,
          depthWrite: false,
          depthTest: false,
        });
  made.userData.shared = true;
  VERTEX_MATERIALS[state] = made;
  return made;
}

/** Turn exact edge endpoints into pickable corners, drawn only when pointed at. */
export function vertexMarkers(vertices: VertexPoint[]): { group: THREE.Group; markers: THREE.Points[] } {
  const group = new THREE.Group();
  const markers: THREE.Points[] = [];
  for (const vertex of vertices) {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.Float32BufferAttribute(vertex.point, 3));
    const marker = new THREE.Points(geometry, vertexMaterial("hidden"));
    marker.userData.vertex = vertex;
    marker.castShadow = false;
    marker.receiveShadow = false;
    marker.renderOrder = 7;
    group.add(marker);
    markers.push(marker);
  }
  return { group, markers };
}

/** Gold exact corner targets, intentionally visible through their replacement patch. */
export function targetVertexMarkers(vertices: TargetVertex[]): THREE.Group {
  const group = new THREE.Group();
  for (const vertex of vertices) {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.Float32BufferAttribute(vertex.point, 3));
    const marker = new THREE.Points(
      geometry,
      new THREE.PointsMaterial({
        color: goldHex(),
        size: 12,
        sizeAttenuation: false,
        depthTest: false,
        transparent: true,
        opacity: 1,
      }),
    );
    marker.renderOrder = 3;
    group.add(marker);
  }
  return group;
}
