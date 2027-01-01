/** What the surfaces in the viewport are made of: the look's own material, an author's, and which body wears which. */

import * as THREE from "three";
import type { FaceMaterial, Geometry, SceneLook } from "./viewport";

/** Diagnostic modes, via `?debug=` in the URL: `normals`, `flat`, `noedge`. */
export const DEBUG = new URLSearchParams(location.search).get("debug") ?? "";

const shared = {
  flatShading: DEBUG === "flat",
  // Pushed back a hair so the edge lines lying on it win the depth test.
  polygonOffset: true,
  polygonOffsetFactor: 1,
  polygonOffsetUnits: 1,
};

/** A see-through face sits a hair in front instead, so in an opaque face's plane its tint shows every frame, not every other. */
export const SEE_THROUGH_OFFSET = { polygonOffsetFactor: -1, polygonOffsetUnits: -1 };

export function solidMaterial(look: SceneLook, color = look.part): THREE.Material {
  const surface = look.surface;
  return surface.kind === "phong"
    ? new THREE.MeshPhongMaterial({ color, shininess: surface.shininess, specular: surface.specular, ...shared })
    : new THREE.MeshStandardMaterial({ color, roughness: surface.roughness, metalness: surface.metalness, ...shared });
}

export const TONE_MAPPINGS: Record<SceneLook["toneMapping"], THREE.ToneMapping> = {
  neutral: THREE.NeutralToneMapping,
  none: THREE.NoToneMapping,
};

/**
 * The colour to fill the backdrop with so it shows as `hex` after the look's
 * tone mapping, which the backdrop goes through with everything else. Khronos
 * PBR Neutral's toe pulls a dark grey nearly to black and its shoulder dims a
 * light one; this is its inverse, exact for a grey.
 */
export function backdrop(hex: string, look: SceneLook): string {
  if (look.toneMapping === "none") return hex;
  const start = 0.76;
  const knee = 1 - start;
  const shown = new THREE.Color(hex);
  const unrolled = [shown.r, shown.g, shown.b].map((y) => (y < start ? y : (knee * knee) / (1 - Math.min(y, 0.999)) - knee + start));
  const low = Math.min(...unrolled);
  const offset = low < 0.04 ? 0.4 * Math.sqrt(low) - low : 0.04;
  const [r, g, b] = unrolled.map((u) => (u + offset) / look.exposure);
  return `#${new THREE.Color().setRGB(r, g, b).getHexString()}`;
}

/**
 * An authored look. It carries the environment itself because three ignores a
 * material's `envMapIntensity` under `scene.environment`, and a metal lit at the
 * scene's 0.62 has almost nothing to reflect: steel drew black.
 */
function authoredMaterial(look: FaceMaterial, environment: THREE.Texture | null): THREE.MeshPhysicalMaterial {
  const seeThrough = look.opacity < 1;
  return new THREE.MeshPhysicalMaterial({
    color: look.color,
    roughness: look.roughness,
    metalness: look.metalness,
    envMap: environment,
    envMapIntensity: 0.62 + 0.9 * look.metalness,
    clearcoat: look.clearcoat,
    clearcoatRoughness: 0.08,
    emissive: look.emissive ?? 0x000000,
    opacity: look.opacity,
    transparent: seeThrough,
    // A see-through body must not hide what is behind it from the depth test.
    depthWrite: !seeThrough,
    ...shared,
    ...(seeThrough ? SEE_THROUGH_OFFSET : {}),
  });
}

/**
 * One material for a plain part; for a part with authored materials, a group
 * per face run, and triangles no run covers left on the default so a gap in
 * the runs can never make surface disappear.
 */
export function dressFaces(
  g: THREE.BufferGeometry,
  geo: Geometry,
  look: SceneLook,
  environment: THREE.Texture | null,
): THREE.Material | THREE.Material[] {
  const looks = geo.faceMaterials ?? [];
  const runs = [...(geo.faceRuns ?? [])].sort((a, b) => a.start - b.start);
  if (!looks.some(Boolean) || runs.length === 0 || geo.indices.length === 0) return solidMaterial(look);

  const materials: THREE.Material[] = [solidMaterial(look)];
  const slotOf = new Map<string, number>();
  const slot = (look?: FaceMaterial) => {
    if (!look) return 0;
    const key = JSON.stringify(look);
    let index = slotOf.get(key);
    if (index === undefined) {
      index = materials.push(authoredMaterial(look, environment)) - 1;
      slotOf.set(key, index);
    }
    return index;
  };
  const triangles = geo.indices.length / 3;
  // three draws a group a call: neighbouring faces in one look are one group, or a 1860-face part is 1860 calls a pass.
  const add = (start: number, count: number, materialIndex: number) => {
    const last = g.groups[g.groups.length - 1];
    if (last && last.materialIndex === materialIndex && last.start + last.count === start) last.count += count;
    else g.addGroup(start, count, materialIndex);
  };
  let covered = 0;
  for (const run of runs) {
    if (run.start > covered) add(covered * 3, (run.start - covered) * 3, 0);
    add(run.start * 3, run.count * 3, slot(looks[run.face]));
    covered = Math.max(covered, run.start + run.count);
  }
  if (covered < triangles) add(covered * 3, (triangles - covered) * 3, 0);
  return materials;
}

/** Free a material unless it is shared — the corner materials outlive any one part. */
export function releaseMaterial(material: THREE.Material | THREE.Material[] | undefined) {
  if (!material) return;
  if (Array.isArray(material)) {
    material.forEach(releaseMaterial);
    return;
  }
  if (material.userData.shared) return;
  material.dispose();
}

/** Drop everything under an object. Not geometry: the stencil helpers share the part's buffers. */
export function disposeTree(root: THREE.Object3D) {
  root.traverse((object) => {
    const drawable = object as THREE.Mesh | THREE.LineSegments;
    releaseMaterial(drawable.material);
  });
}

/** A part of one body: its own colour is the default slot, and what a face wears itself stays. */
export function wornAlone(material: Worn, look: SceneLook, color?: string): Worn {
  if (!color || DEBUG === "normals") return material;
  const [first, ...rest] = Array.isArray(material) ? material : [material];
  releaseMaterial(first);
  const own = solidMaterial(look, color);
  return Array.isArray(material) ? [own, ...rest] : own;
}

/**
 * One body of several: copies of its own, so one can be drawn faint and the
 * rest not, and only of the slots its triangles use — `body` gets the groups
 * of `whole` it draws, numbered by those.
 */
export function wornBy(body: THREE.BufferGeometry, whole: THREE.BufferGeometry, material: Worn, look: SceneLook, color?: string): Worn {
  const colored = color && DEBUG !== "normals" ? color : undefined;
  if (!Array.isArray(material)) return colored ? solidMaterial(look, colored) : material.clone();
  const from = body.drawRange.start;
  const to = from + body.drawRange.count;
  const slots: number[] = [];
  for (const group of whole.groups) {
    if (group.start >= to || group.start + group.count <= from) continue;
    const slot = group.materialIndex ?? 0;
    if (!slots.includes(slot)) slots.push(slot);
    body.addGroup(group.start, group.count, slots.indexOf(slot));
  }
  const copies = slots.map((slot) => (slot === 0 && colored ? solidMaterial(look, colored) : material[slot].clone()));
  if (copies.length > 1) return copies;
  body.clearGroups();
  return copies[0] ?? (colored ? solidMaterial(look, colored) : material[0].clone());
}

type Worn = THREE.Material | THREE.Material[];
