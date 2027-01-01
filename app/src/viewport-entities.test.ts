import { describe, expect, test } from "bun:test";
import * as THREE from "three";
import { verticesFromEdges } from "./entities";
import type { EdgeCurve } from "./viewport";
import {
  buildPickEdges,
  buildPickVertices,
  edgeLines,
  pickEntities,
  type PickableBody,
} from "./viewport-entities";

interface TestBody extends PickableBody<TestBody> {
  name: string;
}

function makeEdge(id: string, points: [number, number, number][], tangent = false): EdgeCurve {
  const first = points[0];
  const last = points[points.length - 1];
  return {
    id,
    points,
    center: [(first[0] + last[0]) / 2, (first[1] + last[1]) / 2, (first[2] + last[2]) / 2],
    direction: null,
    length_mm: 10,
    tangent,
  };
}

function makeBody(name: string, edges: EdgeCurve[], group = new THREE.Group()): TestBody {
  const body: TestBody = {
    name,
    group,
    edges: [],
    edgeBox: new THREE.Box3(),
    vertices: [],
    vertexBox: new THREE.Box3(),
  };
  const builtEdges = buildPickEdges(edges, body);
  body.edges = builtEdges.edges;
  body.edgeBox = builtEdges.edgeBox;
  const builtVertices = buildPickVertices(verticesFromEdges(edges), body);
  body.vertices = builtVertices.vertices;
  body.vertexBox = builtVertices.vertexBox;
  return body;
}

describe("viewport-entities scene object reduction and picking", () => {
  test("edgeLines creates only drawn sets (<= 2 objects), never per-edge LineSegments", () => {
    const edges: EdgeCurve[] = [];
    for (let i = 0; i < 200; i++) {
      edges.push(makeEdge(`e${i}`, [[i, 0, 0], [i, 10, 0]], i % 3 === 0));
    }
    const hairlineResult = edgeLines(edges, { color: "#2b3440", opacity: 1, tangent: 0.45 });
    expect(hairlineResult.group.children.length).toBe(2);
    expect(hairlineResult.hairlines.length).toBe(2);
    expect(hairlineResult.wide.length).toBe(0);
    expect(hairlineResult.hairlines.filter((l) => l.userData.tangent).length).toBe(1);

    const wideResult = edgeLines(edges, { color: "#2b3440", opacity: 1, width: 1.5, tangent: 0.45 });
    expect(wideResult.group.children.length).toBe(2);
    expect(wideResult.hairlines.length).toBe(0);
    expect(wideResult.wide.length).toBe(2);
  });

  test("picks segments within edgeThreshold and rejects misses outside it", () => {
    const edgeA = makeEdge("a", [[0, 0, 0], [10, 0, 0], [10, 10, 0]]);
    const body = makeBody("part", [edgeA]);
    const options = { cameraNear: 0.1, maxDistance: 1000, edgeThreshold: 0.5, vertexThreshold: 0.3 };

    // Ray passes 0.25mm above the middle of the second segment (10, 5, 0)
    const hitRay = new THREE.Ray(new THREE.Vector3(10.25, 5, 20), new THREE.Vector3(0, 0, -1));
    const hit = pickEntities(hitRay, [body], options);
    expect(hit.vertex).toBeUndefined();
    expect(hit.edge?.edge.id).toBe("a");
    expect(hit.edge?.body).toBe(body);

    // Ray passes 1.0mm away from the segment (> edgeThreshold)
    const missRay = new THREE.Ray(new THREE.Vector3(11.0, 5, 20), new THREE.Vector3(0, 0, -1));
    const miss = pickEntities(missRay, [body], options);
    expect(miss.vertex).toBeUndefined();
    expect(miss.edge).toBeUndefined();
  });

  test("corners take precedence over edges at endpoints", () => {
    const edge = makeEdge("e", [[0, 0, 0], [10, 0, 0]]);
    const body = makeBody("part", [edge]);
    const ray = new THREE.Ray(new THREE.Vector3(0.1, 0.1, 10), new THREE.Vector3(0, 0, -1));
    const hit = pickEntities(ray, [body], {
      cameraNear: 0.1,
      maxDistance: 1000,
      edgeThreshold: 0.5,
      vertexThreshold: 0.3,
    });
    expect(hit.vertex?.vertex.point).toEqual([0, 0, 0]);
    expect(hit.edge).toBeUndefined();
  });

  test("nearest hit along the ray wins and maxDistance/cameraNear filter occluded or behind hits", () => {
    const nearEdge = makeEdge("near", [[0, 0, 5], [10, 0, 5]]);
    const farEdge = makeEdge("far", [[0, 0, -5], [10, 0, -5]]);
    const bodyNear = makeBody("near", [nearEdge]);
    const bodyFar = makeBody("far", [farEdge]);

    const ray = new THREE.Ray(new THREE.Vector3(5, 0, 20), new THREE.Vector3(0, 0, -1));
    // Both within maxDistance: nearEdge (dist 15) beats farEdge (dist 25)
    const closest = pickEntities(ray, [bodyFar, bodyNear], {
      cameraNear: 0.1,
      maxDistance: 100,
      edgeThreshold: 0.5,
      vertexThreshold: 0.3,
    });
    expect(closest.edge?.edge.id).toBe("near");

    // Occluded behind a surface at distance 18: farEdge (dist 25) is rejected
    const occluded = pickEntities(ray, [bodyFar], {
      cameraNear: 0.1,
      maxDistance: 18,
      edgeThreshold: 0.5,
      vertexThreshold: 0.3,
    });
    expect(occluded.edge).toBeUndefined();

    // Behind ray origin (z = 25 while camera is at z = 20 looking toward -Z)
    const behindEdge = makeEdge("behind", [[0, 0, 25], [10, 0, 25]]);
    const bodyBehind = makeBody("behind", [behindEdge]);
    const behind = pickEntities(ray, [bodyBehind], {
      cameraNear: 0.1,
      maxDistance: 100,
      edgeThreshold: 10,
      vertexThreshold: 10,
    });
    expect(behind.edge).toBeUndefined();
    expect(behind.vertex).toBeUndefined();
  });

  test("skips hidden bodies and transforms rays into posed body-local space", () => {
    const group = new THREE.Group();
    group.matrixAutoUpdate = false;
    // Rotate +90° about Z and translate by (20, 30, 0): local (5, 0, 0) -> world (20, 35, 0)
    const pose = [
      0, -1, 0, 20,
      1, 0, 0, 30,
      0, 0, 1, 0,
      0, 0, 0, 1,
    ];
    group.matrix.fromArray(pose).transpose();
    group.matrixWorldNeedsUpdate = true;

    const edge = makeEdge("posed", [[0, 0, 0], [10, 0, 0]]);
    const body = makeBody("arm", [edge], group);
    const options = { cameraNear: 0.1, maxDistance: 100, edgeThreshold: 0.5, vertexThreshold: 0.3 };

    const posedMidRay = new THREE.Ray(new THREE.Vector3(20, 35, 10), new THREE.Vector3(0, 0, -1));
    const posedCornerRay = new THREE.Ray(new THREE.Vector3(20, 40, 10), new THREE.Vector3(0, 0, -1));

    expect(pickEntities(posedMidRay, [body], options).edge?.edge.id).toBe("posed");
    expect(pickEntities(posedCornerRay, [body], options).vertex?.vertex.point).toEqual([10, 0, 0]);

    // Hidden body is ignored
    group.visible = false;
    expect(pickEntities(posedMidRay, [body], options).edge).toBeUndefined();
    expect(pickEntities(posedCornerRay, [body], options).vertex).toBeUndefined();
  });
});
