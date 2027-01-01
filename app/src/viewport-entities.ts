/**
 * A body's kernel edges and corners as the viewport draws and picks them: the
 * visible edge sets, lightweight local-space picking records, and corner/target
 * materials.
 */

import * as THREE from "three";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import { LineSegments2 } from "three/examples/jsm/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/examples/jsm/lines/LineSegmentsGeometry.js";
import type { VertexPoint } from "./entities";
import { gold, goldHex } from "./scene-tokens";
import type { EdgeCurve, SceneLook, TargetVertex } from "./viewport";

/**
 * Turn logical edges into a body's drawn sets — creases and tangents, one draw
 * each. A draw per edge was 4222 calls a frame on a 66-body part, and a scene
 * object per edge was 19 650 objects on a 146-body assembly. Picking runs
 * directly against lightweight polyline records (`buildPickEdges` / `pickEntities`)
 * instead of per-edge scene nodes. A look that gives edges a width draws its
 * sets as screen-space lines: a GL line is one device pixel, half a CSS pixel on
 * a phone.
 */
export function edgeLines(
  edges: EdgeCurve[],
  look: SceneLook["edges"],
): { group: THREE.Group; hairlines: THREE.LineSegments[]; wide: WideEdges[] } {
  const group = new THREE.Group();
  const creases: number[] = [];
  const tangents: number[] = [];
  for (const edge of edges) {
    const drawnWith = edge.tangent ? tangents : creases;
    const pts = edge.points;
    for (let i = 0; i + 1 < pts.length; i++) {
      const a = pts[i];
      const b = pts[i + 1];
      drawnWith.push(a[0], a[1], a[2], b[0], b[1], b[2]);
    }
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
  return { group, hairlines, wide };
}

/** A drawn set of edges is scenery to the pointer: picking runs on `PickEdge` records. */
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

/** A body's pickable edge in body-local space: flat polyline vertices + tight AABB. */
export interface PickEdge<B = unknown> {
  edge: EdgeCurve;
  body: B;
  /** Flat polyline vertices `[x0,y0,z0, x1,y1,z1, ...]` in body-local space. */
  flat: Float32Array;
  box: THREE.Box3;
}

/** A body's pickable corner in body-local space. */
export interface PickVertex<B = unknown> {
  vertex: VertexPoint;
  body: B;
}

/** Everything a body needs for direct ray-point and ray-segment picking. */
export interface PickableBody<B = unknown> {
  group: THREE.Object3D;
  edges: PickEdge<B>[];
  edgeBox: THREE.Box3;
  vertices: PickVertex<B>[];
  vertexBox: THREE.Box3;
}

export interface PickOptions {
  cameraNear: number;
  maxDistance: number;
  edgeThreshold: number;
  vertexThreshold: number;
}

/** Build lightweight local-space edge picking records and their enclosing AABB. */
export function buildPickEdges<B>(
  edges: readonly EdgeCurve[],
  body: B,
): { edges: PickEdge<B>[]; edgeBox: THREE.Box3 } {
  const out: PickEdge<B>[] = [];
  const edgeBox = new THREE.Box3();
  for (const edge of edges) {
    const pts = edge.points;
    if (pts.length < 2) continue;
    const flat = new Float32Array(pts.length * 3);
    let minX = Infinity;
    let minY = Infinity;
    let minZ = Infinity;
    let maxX = -Infinity;
    let maxY = -Infinity;
    let maxZ = -Infinity;
    for (let i = 0; i < pts.length; i++) {
      const p = pts[i];
      const x = p[0];
      const y = p[1];
      const z = p[2];
      flat[i * 3] = x;
      flat[i * 3 + 1] = y;
      flat[i * 3 + 2] = z;
      if (x < minX) minX = x;
      if (y < minY) minY = y;
      if (z < minZ) minZ = z;
      if (x > maxX) maxX = x;
      if (y > maxY) maxY = y;
      if (z > maxZ) maxZ = z;
    }
    const box = new THREE.Box3(new THREE.Vector3(minX, minY, minZ), new THREE.Vector3(maxX, maxY, maxZ));
    edgeBox.union(box);
    out.push({ edge, body, flat, box });
  }
  return { edges: out, edgeBox };
}

/** Build lightweight local-space corner picking records and their enclosing AABB. */
export function buildPickVertices<B>(
  vertices: readonly VertexPoint[],
  body: B,
): { vertices: PickVertex<B>[]; vertexBox: THREE.Box3 } {
  const out: PickVertex<B>[] = [];
  const vertexBox = new THREE.Box3();
  let minX = Infinity;
  let minY = Infinity;
  let minZ = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  let maxZ = -Infinity;
  for (const vertex of vertices) {
    const [x, y, z] = vertex.point;
    if (x < minX) minX = x;
    if (y < minY) minY = y;
    if (z < minZ) minZ = z;
    if (x > maxX) maxX = x;
    if (y > maxY) maxY = y;
    if (z > maxZ) maxZ = z;
    out.push({ vertex, body });
  }
  if (out.length > 0) {
    vertexBox.min.set(minX, minY, minZ);
    vertexBox.max.set(maxX, maxY, maxZ);
  }
  return { vertices: out, vertexBox };
}

const pickInvMatrix = new THREE.Matrix4();
const pickLocalRay = new THREE.Ray();
const pickExpandedBox = new THREE.Box3();
const pickPoint = new THREE.Vector3();
const pickSegA = new THREE.Vector3();
const pickSegB = new THREE.Vector3();
const pickInterRay = new THREE.Vector3();
const pickInterSeg = new THREE.Vector3();

/**
 * Direct ray-point and ray-segment picking over visible bodies, without scene
 * graph objects per edge or corner. Corners beat edges; within each kind the
 * nearest hit along the ray in `[cameraNear, maxDistance]` wins.
 */
export function pickEntities<B extends PickableBody<B>>(
  worldRay: THREE.Ray,
  bodies: readonly B[],
  options: PickOptions,
): { vertex?: PickVertex<B>; edge?: PickEdge<B> } {
  const { cameraNear, maxDistance, edgeThreshold, vertexThreshold } = options;
  let bestVertex: PickVertex<B> | undefined;
  let bestVertexDist = Infinity;
  let bestEdge: PickEdge<B> | undefined;
  let bestEdgeDist = Infinity;

  for (const body of bodies) {
    if (!body.group.visible) continue;
    const checkVertices = body.vertices.length > 0;
    const checkEdges = !bestVertex && body.edges.length > 0;
    if (!checkVertices && !checkEdges) continue;

    body.group.updateWorldMatrix(true, false);
    const matrixWorld = body.group.matrixWorld;
    if (Math.abs(matrixWorld.determinant()) < 1e-12) continue;
    pickInvMatrix.copy(matrixWorld).invert();
    pickLocalRay.copy(worldRay).applyMatrix4(pickInvMatrix);

    const e = matrixWorld.elements;
    const sx = Math.hypot(e[0], e[1], e[2]);
    const sy = Math.hypot(e[4], e[5], e[6]);
    const sz = Math.hypot(e[8], e[9], e[10]);
    const scale = (sx + sy + sz) / 3 || 1;

    if (checkVertices) {
      const localThreshold = vertexThreshold / scale;
      pickExpandedBox.copy(body.vertexBox).expandByScalar(localThreshold);
      if (pickLocalRay.intersectsBox(pickExpandedBox)) {
        const thresholdSq = localThreshold * localThreshold;
        for (const candidate of body.vertices) {
          const p = candidate.vertex.point;
          pickPoint.set(p[0], p[1], p[2]);
          if (pickLocalRay.distanceSqToPoint(pickPoint) > thresholdSq) continue;
          pickLocalRay.closestPointToPoint(pickPoint, pickInterRay);
          pickInterRay.applyMatrix4(matrixWorld);
          const dist = worldRay.origin.distanceTo(pickInterRay);
          if (dist < cameraNear || dist > maxDistance || dist >= bestVertexDist) continue;
          bestVertexDist = dist;
          bestVertex = candidate;
        }
      }
    }

    if (!bestVertex && body.edges.length > 0) {
      const localThreshold = edgeThreshold / scale;
      pickExpandedBox.copy(body.edgeBox).expandByScalar(localThreshold);
      if (pickLocalRay.intersectsBox(pickExpandedBox)) {
        const thresholdSq = localThreshold * localThreshold;
        for (const candidate of body.edges) {
          pickExpandedBox.copy(candidate.box).expandByScalar(localThreshold);
          if (!pickLocalRay.intersectsBox(pickExpandedBox)) continue;
          const flat = candidate.flat;
          for (let i = 0; i + 5 < flat.length; i += 3) {
            pickSegA.set(flat[i], flat[i + 1], flat[i + 2]);
            pickSegB.set(flat[i + 3], flat[i + 4], flat[i + 5]);
            if (pickLocalRay.distanceSqToSegment(pickSegA, pickSegB, pickInterRay, pickInterSeg) > thresholdSq) {
              continue;
            }
            pickInterRay.applyMatrix4(matrixWorld);
            const dist = worldRay.origin.distanceTo(pickInterRay);
            if (dist < cameraNear || dist > maxDistance || dist >= bestEdgeDist) continue;
            bestEdgeDist = dist;
            bestEdge = candidate;
          }
        }
      }
    }
  }

  return { vertex: bestVertex, edge: bestVertex ? undefined : bestEdge };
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
      ? new THREE.PointsMaterial({ visible: false })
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

/** Each body's edges, in one pass over them all. */
export function edgesByBody(edges: readonly EdgeCurve[]): Map<string | undefined, EdgeCurve[]> {
  const found = new Map<string | undefined, EdgeCurve[]>();
  for (const edge of edges) {
    const own = found.get(edge.body);
    if (own) own.push(edge);
    else found.set(edge.body, [edge]);
  }
  return found;
}
