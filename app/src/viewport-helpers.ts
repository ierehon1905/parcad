/** Small arithmetic and textures the viewport draws with, apart from the scene they are for. */

import * as THREE from "three";

import type { Geometry } from "./viewport";
import type { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";

/** A camera as the photo renderer takes it (`Eye` in crates/parcad-photo). */
export interface Eye {
  position: [number, number, number];
  direction: [number, number, number];
  fovy_deg: number;
}

/** The eight corners of a box. */
export function boxCorners(box: THREE.Box3): THREE.Vector3[] {
  const corners: THREE.Vector3[] = [];
  for (const x of [box.min.x, box.max.x]) {
    for (const y of [box.min.y, box.max.y]) {
      for (const z of [box.min.z, box.max.z]) corners.push(new THREE.Vector3(x, y, z));
    }
  }
  return corners;
}

/** Room left around a part a preset frames, for the controls that sit on the view. */
const FIT_MARGIN = 1.18;

/**
 * Where the camera stands to fill the view with `box` seen from `from`: the
 * nearest distance at which every corner is inside the view, rather than a
 * sphere around the box, which leaves a flat part small seen square-on.
 * `covered` is the share of the view's height something lies over at the foot:
 * the box is framed above it.
 */
export function fitting(camera: THREE.PerspectiveCamera, box: THREE.Box3, from: THREE.Vector3, covered = 0): { position: THREE.Vector3; target: THREE.Vector3 } {
  const target = box.getCenter(new THREE.Vector3());
  const across = new THREE.Vector3().crossVectors(camera.up, from);
  if (across.lengthSq() < 1e-9) across.set(1, 0, 0);
  across.normalize();
  const up = new THREE.Vector3().crossVectors(from, across);
  const whole = Math.tan((camera.fov * Math.PI) / 360);
  const under = Math.min(0.5, covered);
  const halfHigh = (whole * (1 - under)) / FIT_MARGIN;
  const halfWide = (whole * camera.aspect) / FIT_MARGIN;
  let distance = 1e-3;
  for (const corner of boxCorners(box)) {
    corner.sub(target);
    const off = Math.max(Math.abs(corner.dot(across)) / halfWide, Math.abs(corner.dot(up)) / halfHigh);
    distance = Math.max(distance, corner.dot(from) + off);
  }
  // Up by half of what is covered, so the part stands in the middle of what is not.
  target.addScaledVector(up, -under * whole * distance);
  return { position: target.clone().addScaledVector(from, distance), target };
}

/** Round to 1, 2 or 5 times a power of ten. */
export function niceStep(v: number): number {
  if (!(v > 0) || !Number.isFinite(v)) return 1;
  const decade = 10 ** Math.floor(Math.log10(v));
  const n = v / decade;
  const snapped = n < 1.5 ? 1 : n < 3.5 ? 2 : n < 7.5 ? 5 : 10;
  return snapped * decade;
}

/** Vertical gradient used as the canvas backdrop. */
export function gradientTexture([top, bottom]: [string, string]): THREE.Texture {
  const c = document.createElement("canvas");
  c.width = 2;
  c.height = 256;
  const ctx = c.getContext("2d")!;
  const g = ctx.createLinearGradient(0, 0, 0, 256);
  g.addColorStop(0, top);
  g.addColorStop(1, bottom);
  ctx.fillStyle = g;
  ctx.fillRect(0, 0, 2, 256);

  const tex = new THREE.CanvasTexture(c);
  tex.colorSpace = THREE.SRGBColorSpace;
  return tex;
}

export function isTranslation(matrix: THREE.Matrix4): boolean {
  const m = matrix.elements;
  const diagonal = m[0] === 1 && m[5] === 1 && m[10] === 1;
  return diagonal && m[1] === 0 && m[2] === 0 && m[4] === 0 && m[6] === 0 && m[8] === 0 && m[9] === 0;
}

/** A mesh as three reads it, over the arrays the kernel sent. */
export function bufferGeometry(geo: Geometry): THREE.BufferGeometry {
  const g = new THREE.BufferGeometry();
  g.setAttribute("position", new THREE.BufferAttribute(geo.positions, 3));
  g.setAttribute("normal", new THREE.BufferAttribute(geo.normals, 3));
  // Expanded triangles carry per-corner normals, so there is nothing to index.
  if (geo.indices.length > 0) g.setIndex(new THREE.BufferAttribute(geo.indices, 1));
  g.computeBoundingSphere();
  return g;
}

/** The box one body's triangles fill, as drawn. */
export function spanBox(geo: Geometry, span: { start: number; count: number }): THREE.Box3 {
  const box = new THREE.Box3();
  const point = new THREE.Vector3();
  const indexed = geo.indices.length > 0;
  for (let corner = span.start * 3; corner < (span.start + span.count) * 3; corner++) {
    box.expandByPoint(point.fromArray(geo.positions, (indexed ? geo.indices[corner] : corner) * 3));
  }
  return box;
}

/** The box `points` fill once `matrix` has moved them. */
export function reachOf(points: Float32Array, matrix: THREE.Matrix4): THREE.Box3 {
  const m = matrix.elements;
  const lo = [Infinity, Infinity, Infinity];
  const hi = [-Infinity, -Infinity, -Infinity];
  for (let i = 0; i < points.length; i += 3) {
    const x = points[i];
    const y = points[i + 1];
    const z = points[i + 2];
    // Column-major, as three keeps it.
    for (let axis = 0; axis < 3; axis++) {
      const v = m[axis] * x + m[axis + 4] * y + m[axis + 8] * z + m[axis + 12];
      if (v < lo[axis]) lo[axis] = v;
      if (v > hi[axis]) hi[axis] = v;
    }
  }
  return new THREE.Box3(new THREE.Vector3(...lo), new THREE.Vector3(...hi));
}

/** Calls `turned` as a hand moves the camera. `start` is the press itself, which a click has too, so the camera has to move while it is held. */
export function whenTurned(controls: OrbitControls, turned: () => void) {
  let held = false;
  controls.addEventListener("start", () => (held = true));
  controls.addEventListener("end", () => (held = false));
  controls.addEventListener("change", () => {
    if (held) turned();
  });
}
