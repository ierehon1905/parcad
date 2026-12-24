/**
 * The face under the pointer, lit: a patch over its triangles and a line round
 * it. A patch rather than a second material on the part.
 */

import * as THREE from "three";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import { LineSegments2 } from "three/examples/jsm/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/examples/jsm/lines/LineSegmentsGeometry.js";

/** The boundary of the face under the pointer: enough to cover the dark edge it runs along. */
const FACE_OUTLINE_PX = 1.25;

/** The lit patch over `run`'s triangles of `source`, with its boundary hung on it. */
export function faceHighlight(
  source: THREE.BufferGeometry,
  index: THREE.BufferAttribute,
  run: { start: number; count: number },
  color: number,
  clippingPlanes: THREE.Plane[] | null,
): THREE.Mesh {
  const patch = new THREE.BufferGeometry();
  patch.setAttribute("position", source.getAttribute("position"));
  patch.setIndex(
    new THREE.Uint32BufferAttribute(
      Array.from(index.array).slice(run.start * 3, (run.start + run.count) * 3),
      1,
    ),
  );

  const mesh = new THREE.Mesh(
    patch,
    new THREE.MeshBasicMaterial({
      color,
      transparent: true,
      opacity: 0.22,
      blending: THREE.AdditiveBlending,
      depthWrite: false,
      // Coplanar with the face it covers, so it z-fights without this.
      polygonOffset: true,
      polygonOffsetFactor: -4,
      polygonOffsetUnits: -4,
      side: THREE.DoubleSide,
      clippingPlanes,
    }),
  );
  mesh.renderOrder = 3;
  mesh.castShadow = false;
  mesh.receiveShadow = false;
  mesh.raycast = () => {};

  // `EdgesGeometry` drops near-coplanar edges, which is what leaves the
  // patch boundary — except onto a *tangent* neighbour, where there is no
  // angle to find and the tint alone has to carry the highlight.
  //
  // Quads, not GL lines: it runs along the part's own dark edges, at their
  // depth, and only a polygon can be offset in front of them.
  const boundary = new THREE.EdgesGeometry(patch, 25);
  const outline = new LineSegments2(
    new LineSegmentsGeometry().fromEdgesGeometry(boundary),
    new LineMaterial({
      color,
      // In CSS px as it stands: three sizes a fat line against the viewport at each draw.
      linewidth: FACE_OUTLINE_PX,
      transparent: true,
      opacity: 0.85,
      depthWrite: false,
      polygonOffset: true,
      polygonOffsetFactor: -4,
      polygonOffsetUnits: -4,
      clippingPlanes,
    }),
  );
  boundary.dispose();
  outline.renderOrder = 4;
  outline.raycast = () => {};
  mesh.add(outline);
  return mesh;
}

/** Free what a lit face holds on the GPU. */
export function disposeFaceHighlight(highlight: THREE.Mesh) {
  highlight.traverse((object) => {
    const drawn = object as THREE.Mesh<THREE.BufferGeometry, THREE.Material>;
    drawn.geometry.dispose();
    drawn.material.dispose();
  });
}
