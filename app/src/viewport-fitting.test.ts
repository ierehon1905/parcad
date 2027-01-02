import { expect, test } from "bun:test";
import * as THREE from "three";

import { boxCorners, fitting } from "./viewport-helpers";

/** Where a box's corners land on the screen, from -1 to 1 each way, once the camera stands where `fitting` puts it. */
function onScreen(covered: number, aspect: number) {
  const camera = new THREE.PerspectiveCamera(35, aspect, 0.1, 10000);
  camera.up.set(0, 0, 1);
  const box = new THREE.Box3(new THREE.Vector3(-45, -38, 0), new THREE.Vector3(45, 38, 108));
  const { position, target } = fitting(camera, box, new THREE.Vector3(1, -2, 1).normalize(), covered);
  camera.position.copy(position);
  camera.lookAt(target);
  camera.updateMatrixWorld();
  const corners = boxCorners(box).map((corner) => corner.project(camera));
  const ys = corners.map(({ y }) => y);
  return { bottom: Math.min(...ys), top: Math.max(...ys), side: Math.max(...corners.map(({ x }) => Math.abs(x))) };
}

test("a part is framed above what covers the foot of the view", () => {
  for (const aspect of [0.55, 1.5]) {
    for (const covered of [0.15, 0.3]) {
      const { bottom, top, side } = onScreen(covered, aspect);
      expect(bottom).toBeGreaterThan(-1 + 2 * covered);
      expect(top).toBeLessThan(1);
      expect(side).toBeLessThan(1);
    }
  }
});

test("with nothing over the foot a part fills the view as before", () => {
  const { bottom, top } = onScreen(0, 1.5);
  expect(Math.max(-bottom, top)).toBeCloseTo(1 / 1.18, 6);
});
