/**
 * Marks as three.js objects, built in a body's own frame for
 * `Viewport.overlay`: a pin's dome, a drawn line's strip, a loop's patch, and
 * the number each mark goes by. All wear `--color-mark`: an accent rim or
 * line, a pale see-through inside.
 */

import * as THREE from "three";

import type { Spot } from "./mark-geometry";

/** How see-through the inside of a pin or a loop is, and a painted stroke. */
const INSIDE_OPACITY = 0.32;
const STROKE_OPACITY = 0.45;
/** A number's disc on screen, in pixels. */
const NUMBER_PX = 26;
/**
 * A mark lies in the surface itself, so it is drawn this little in front of it,
 * clear of the see-through part's own offset (`SEE_THROUGH_OFFSET`, -1). More would pull it
 * through whatever stands just before a slanted face.
 */
const IN_FRONT = -2;
/** All after the lit face under the pointer (`faceHighlight`: 3 and 4), and a line over its own inside. */
const INSIDE_ORDER = 5;
const LINE_ORDER = 6;

let markColour: string | undefined;
/** `--color-mark` from the stylesheet, read once it has loaded. */
function colour(): string {
  if (markColour === undefined) {
    markColour = getComputedStyle(document.documentElement).getPropertyValue("--color-mark").trim();
    if (!/^#[0-9a-f]{6}$/i.test(markColour)) {
      throw new Error(`--color-mark read as ${markColour || "nothing"}; marks take it from the @theme block in app/src/tokens.css.`);
    }
  }
  return markColour;
}

/** A pin: a low dome standing on the surface, see-through inside an accent rim. */
export function dome(spot: Spot, radius: number): THREE.Object3D {
  const pin = new THREE.Group();
  const cap = new THREE.Mesh(
    new THREE.SphereGeometry(radius, 32, 12, 0, Math.PI * 2, 0, Math.PI / 2),
    new THREE.MeshBasicMaterial({ color: colour(), transparent: true, opacity: INSIDE_OPACITY, depthWrite: false }),
  );
  cap.scale.set(1, 0.45, 1);
  cap.renderOrder = INSIDE_ORDER;
  const rim = onTheSurface(new THREE.RingGeometry(radius * 0.9, radius * 1.05, 48), 1, LINE_ORDER);
  rim.rotation.x = -Math.PI / 2;
  pin.add(cap, rim);
  pin.position.set(...spot.point);
  pin.quaternion.setFromUnitVectors(new THREE.Vector3(0, 1, 0), new THREE.Vector3(...spot.normal).normalize());
  return pin;
}

/** A loop's outline, or a painted stroke, which is see-through; `triangles` lie in the surface. */
export function line(triangles: readonly number[], outline: boolean): THREE.Object3D {
  return onTheSurface(asGeometry(triangles), outline ? 1 : STROKE_OPACITY, LINE_ORDER);
}

/** A loop's inside; `triangles` lie in the surface. */
export function patch(triangles: readonly number[]): THREE.Object3D {
  return onTheSurface(asGeometry(triangles), INSIDE_OPACITY, INSIDE_ORDER);
}

function asGeometry(triangles: readonly number[]): THREE.BufferGeometry {
  const geometry = new THREE.BufferGeometry();
  geometry.setAttribute("position", new THREE.Float32BufferAttribute(triangles, 3));
  return geometry;
}

/** Drawn over the surface it was laid on, in depth only, so the surface never shows through it and nothing is lifted off it. */
function onTheSurface(geometry: THREE.BufferGeometry, opacity: number, order: number): THREE.Object3D {
  const material = new THREE.MeshBasicMaterial({
    color: colour(),
    // Even at full opacity: three draws opaque things first, and the lit face would then tint it.
    transparent: true,
    opacity,
    depthWrite: false,
    side: THREE.DoubleSide,
    polygonOffset: true,
    polygonOffsetFactor: IN_FRONT,
    polygonOffsetUnits: IN_FRONT,
  });
  const mesh = new THREE.Mesh(geometry, material);
  mesh.renderOrder = order;
  return mesh;
}

/**
 * A mark's number at `at`, drawn over everything so it never goes behind the
 * part. A point sprite rather than a mesh: the outline pass draws no edge
 * round points.
 */
export function number(n: number, at: THREE.Vector3): THREE.Object3D {
  const canvas = document.createElement("canvas");
  canvas.width = 64;
  canvas.height = 64;
  const g = canvas.getContext("2d")!;
  g.fillStyle = colour();
  g.beginPath();
  g.arc(32, 32, 30, 0, Math.PI * 2);
  g.fill();
  g.fillStyle = "white";
  g.font = "600 34px system-ui, sans-serif";
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(String(n), 32, 34);
  const material = new THREE.PointsMaterial({
    map: new THREE.CanvasTexture(canvas),
    size: NUMBER_PX,
    sizeAttenuation: false,
    transparent: true,
    alphaTest: 0.1,
    depthTest: false,
    depthWrite: false,
  });
  const label = new THREE.Points(new THREE.BufferGeometry().setFromPoints([at]), material);
  label.renderOrder = 9;
  return label;
}

/** Free what a mark's objects hold on the GPU. */
export function dispose(object: THREE.Object3D) {
  object.traverse((part) => {
    const drawn = part as THREE.Mesh | THREE.Points;
    if (!drawn.geometry) return;
    drawn.geometry.dispose();
    for (const material of Array.isArray(drawn.material) ? drawn.material : [drawn.material]) {
      (material as THREE.MeshBasicMaterial).map?.dispose();
      material.dispose();
    }
  });
}
