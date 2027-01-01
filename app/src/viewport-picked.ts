/**
 * What marks a picked edge or corner. One object of each kind for the whole
 * viewport, moved onto the body it is about: an object per edge was 19 650 of
 * them on a 146-body assembly. None is picked itself.
 */

import * as THREE from "three";
import { goldHex } from "./scene-tokens";
import { vertexMaterial, type PickEdge, type PickVertex } from "./viewport-entities";
import { releaseMaterial } from "./viewport-materials";

interface OnABody {
  group: THREE.Group;
}

export class PickedMarks {
  private edge?: THREE.LineSegments;
  private hovered?: THREE.Points;
  private selected?: THREE.Points;

  /** The pinned edge's own material, which a section must cut like the part's. */
  get edgeMaterial(): THREE.Material | THREE.Material[] | undefined {
    return this.edge?.material;
  }

  /** Gold over the pinned edge. */
  pinEdge(pick?: PickEdge<OnABody>) {
    if (!pick || pick.flat.length < 6) {
      hide(this.edge);
      return;
    }
    this.edge ??= unpicked(new THREE.LineSegments(new THREE.BufferGeometry(), new THREE.LineBasicMaterial({ color: goldHex() })), 2);
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.BufferAttribute(asSegments(pick.flat), 3));
    this.edge.geometry.dispose();
    this.edge.geometry = geometry;
    show(this.edge, pick.body);
  }

  /** The corner pointed at and the one pinned; gold wins where they are one. */
  showCorners(hovered?: PickVertex<OnABody>, selected?: PickVertex<OnABody>) {
    this.selected = placed(this.selected, "selected", selected);
    this.hovered = placed(this.hovered, "hover", hovered === selected ? undefined : hovered);
  }

  /** Off the part, and kept for the next one. */
  putAway() {
    for (const mark of [this.edge, this.hovered, this.selected]) hide(mark);
  }

  dispose() {
    this.putAway();
    for (const mark of [this.edge, this.hovered, this.selected]) {
      mark?.geometry.dispose();
      releaseMaterial(mark?.material);
    }
    this.edge = undefined;
    this.hovered = undefined;
    this.selected = undefined;
  }
}

function placed(marker: THREE.Points | undefined, kind: "hover" | "selected", target?: PickVertex<OnABody>): THREE.Points | undefined {
  if (!target) {
    hide(marker);
    return marker;
  }
  if (!marker) {
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.Float32BufferAttribute([0, 0, 0], 3));
    marker = unpicked(new THREE.Points(geometry, vertexMaterial(kind)), 7);
    marker.frustumCulled = false;
  }
  const position = marker.geometry.getAttribute("position") as THREE.BufferAttribute;
  position.setXYZ(0, ...target.vertex.point);
  position.needsUpdate = true;
  show(marker, target.body);
  return marker;
}

function unpicked<T extends THREE.Object3D>(mark: T, renderOrder: number): T {
  mark.renderOrder = renderOrder;
  mark.raycast = () => {};
  return mark;
}

function show(mark: THREE.Object3D, body: OnABody) {
  body.group.add(mark);
  mark.visible = true;
}

function hide(mark?: THREE.Object3D) {
  if (!mark) return;
  mark.visible = false;
  mark.removeFromParent();
}

/** A polyline as the pairs of points `LineSegments` draws. */
function asSegments(flat: ArrayLike<number>): Float32Array {
  const segments = new Float32Array((flat.length / 3 - 1) * 6);
  for (let at = 0; at < segments.length / 6; at++) {
    for (let i = 0; i < 6; i++) segments[at * 6 + i] = flat[at * 3 + i];
  }
  return segments;
}
