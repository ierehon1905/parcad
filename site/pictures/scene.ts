// Draws one part from its exported STLs, for the gallery. shoot.ts drives it.
import * as THREE from "three";
import { STLLoader } from "three/examples/jsm/loaders/STLLoader.js";
import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
import { mergeVertices, toCreasedNormals } from "three/examples/jsm/utils/BufferGeometryUtils.js";
import { LineSegments2 } from "three/examples/jsm/lines/LineSegments2.js";
import { LineSegmentsGeometry } from "three/examples/jsm/lines/LineSegmentsGeometry.js";
import { LineMaterial } from "three/examples/jsm/lines/LineMaterial.js";
import type { Body, Picture } from "./parts";

const SIZE = 900;
const TILE = "#16181c"; // app.css, --color-tile
const EDGE = "#1a1b1f";
const CREASE_DEG = 28;

const renderer = new THREE.WebGLRenderer({ antialias: true, preserveDrawingBuffer: true });
renderer.setPixelRatio(2);
renderer.setSize(SIZE, SIZE);
renderer.shadowMap.enabled = true;
renderer.shadowMap.type = THREE.PCFSoftShadowMap;
renderer.toneMapping = THREE.NeutralToneMapping;
document.body.append(renderer.domElement);

const studio = new THREE.PMREMGenerator(renderer).fromScene(new RoomEnvironment(), 0.04).texture;
const edgeMaterial = new LineMaterial({ color: EDGE, linewidth: 2.2 });
edgeMaterial.resolution.set(SIZE, SIZE);

async function load(body: Body) {
  const raw = await new STLLoader().loadAsync(`/stl/${body.stl}.stl`);
  raw.deleteAttribute("normal");
  raw.translate(0, 0, body.lift ?? 0);
  const material = new THREE.MeshStandardMaterial({
    color: body.color,
    roughness: 0.55,
    metalness: 0,
    side: THREE.DoubleSide,
    polygonOffset: true,
    polygonOffsetFactor: 2,
    polygonOffsetUnits: 6,
  });
  const mesh = new THREE.Mesh(toCreasedNormals(raw, THREE.MathUtils.degToRad(CREASE_DEG)), material);
  mesh.castShadow = true;
  mesh.receiveShadow = true;
  const welded = mergeVertices(new THREE.BufferGeometry().setAttribute("position", raw.getAttribute("position")), 1e-3);
  const creases = new THREE.EdgesGeometry(welded, CREASE_DEG);
  const lines = new LineSegments2(new LineSegmentsGeometry().fromEdgesGeometry(creases), edgeMaterial);
  return [mesh, lines];
}

async function draw(picture: Picture) {
  const scene = new THREE.Scene();
  scene.background = new THREE.Color(TILE);
  scene.environment = studio;
  scene.environmentIntensity = 0.5;

  const part = new THREE.Group();
  for (const body of picture.bodies) part.add(...(await load(body)));
  scene.add(part);

  const box = new THREE.Box3().setFromObject(part);
  const ball = box.getBoundingSphere(new THREE.Sphere());

  const floor = new THREE.Mesh(new THREE.PlaneGeometry(ball.radius * 40, ball.radius * 40), new THREE.ShadowMaterial({ opacity: 0.45 }));
  floor.position.z = box.min.z - 0.01;
  floor.receiveShadow = true;
  scene.add(floor);

  const camera = new THREE.PerspectiveCamera(24, 1, 1, ball.radius * 40);
  camera.up.set(0, 0, 1);
  const from = new THREE.Vector3(...(picture.from ?? [0.8, -1, 0.75])).normalize();
  const distance = (ball.radius / Math.sin(THREE.MathUtils.degToRad(12))) * (picture.zoomOut ?? 1);
  camera.position.copy(ball.center).addScaledVector(from, distance);
  camera.lookAt(ball.center);

  const sun = new THREE.DirectionalLight("#ffffff", 2.4);
  sun.position.copy(ball.center).add(new THREE.Vector3(-0.7, -0.5, 1.5).multiplyScalar(ball.radius * 3));
  sun.target.position.copy(ball.center);
  sun.castShadow = true;
  sun.shadow.mapSize.set(4096, 4096);
  sun.shadow.radius = 6;
  sun.shadow.bias = -0.0004;
  sun.shadow.normalBias = ball.radius / 800;
  const reach = ball.radius * 1.6;
  Object.assign(sun.shadow.camera, { left: -reach, right: reach, top: reach, bottom: -reach, near: 1, far: ball.radius * 12 });
  scene.add(sun, sun.target);

  renderer.render(scene, camera);
}

Object.assign(window, { __draw: draw });
