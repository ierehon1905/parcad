// The photo's path tracer: OSPRay's principled material and light sampling as scene.rs sets them,
// held to the OSPRay picture by eval of both (docs/ARCHITECTURE.md, "A photo for a person").
struct Params {
  eye: vec4f, fwd: vec4f, right: vec4f, up: vec4f,
  centre: vec4f,      // xyz part centre, w radius
  floor: vec4f,       // z, thins, gone, has backdrop
  top: vec4f,         // backdrop top, w reach
  base: vec4f,        // backdrop floor tone, w ambient
  env: vec4f,         // facing x, facing y, strength, eps
  size: vec4u,        // w, h, first sample, samples
  count: vec4u,       // lights, max depth, where the beads and the flats start in `tables`
};
struct Node { lo: vec3f, first: u32, hi: vec3f, count: u32 };
struct Tri { a: vec4f, e1: vec4f, e2: vec4f };
struct Mat { base: vec4f, tint: vec4f, spec: vec4f, coat: vec4f, emit: vec4f, layers: vec4f, across: vec4f };
// Its radiance is the three w's of p, e1 and e2; n.w is its area.
struct Quad { p: vec4f, e1: vec4f, e2: vec4f, n: vec4f };
@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read> nodes: array<Node>;
@group(0) @binding(2) var<storage, read> tris: array<Tri>;
@group(0) @binding(3) var<storage, read> normals: array<f32>;
@group(0) @binding(4) var<storage, read> mats: array<Mat>;
@group(0) @binding(5) var<storage, read> quads: array<Quad>;
@group(0) @binding(6) var<storage, read> envmap: array<f32>;
@group(0) @binding(7) var<storage, read_write> out: array<vec4f>;
@group(0) @binding(8) var<storage, read> tables: array<vec2f>;

const PI = 3.14159265;
var<private> state: u32;
/// How much of the gloss shows at this point (Principled::shine).
var<private> shine: f32;
fn rnd() -> f32 {
  state = state * 747796405u + 2891336453u;
  let w = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
  return f32(((w >> 22u) ^ w) >> 8u) / 16777216.0;
}
fn hash(v: vec3u) -> u32 {
  var x = v * 1664525u + 1013904223u;
  x.x += x.y * x.z; x.y += x.z * x.x; x.z += x.x * x.y;
  x ^= x >> vec3u(16u);
  x.x += x.y * x.z; x.y += x.z * x.x; x.z += x.x * x.y;
  return x.x ^ x.y ^ x.z;
}
struct Hit { t: f32, tri: u32, u: f32, v: f32 };
fn box(o: vec3f, inv: vec3f, lo: vec3f, hi: vec3f, t: f32) -> f32 {
  let a = (lo - o) * inv; let b = (hi - o) * inv;
  let n = min(a, b); let f = max(a, b);
  let near = max(max(n.x, n.y), max(n.z, 0.0));
  let far = min(min(f.x, f.y), min(f.z, t));
  // Rounded outwards, or a ray along a flat box's edge slips past it.
  return select(1e30, near, near <= far * 1.0000005);
}
fn trace(o: vec3f, d: vec3f, tmax: f32, any: bool) -> Hit {
  var h = Hit(tmax, 0xffffffffu, 0.0, 0.0);
  let inv = 1.0 / d;
  var stack: array<u32, 40>;
  var sp = 0u; var i = 0u;
  if (box(o, inv, nodes[0].lo, nodes[0].hi, h.t) > 1e29) { return h; }
  loop {
    let n = nodes[i];
    if (n.count > 0u) {
      for (var k = n.first; k < n.first + n.count; k++) {
        let t = tris[k];
        let p = cross(d, t.e2.xyz); let det = dot(t.e1.xyz, p);
        if (abs(det) < 1e-20) { continue; }
        let id = 1.0 / det; let s = o - t.a.xyz;
        let u = dot(s, p) * id; if (u < 0.0 || u > 1.0) { continue; }
        let q = cross(s, t.e1.xyz); let v = dot(d, q) * id;
        if (v < 0.0 || u + v > 1.0) { continue; }
        let tt = dot(t.e2.xyz, q) * id;
        if (tt > 0.0 && tt < h.t) { h = Hit(tt, k, u, v); if (any) { return h; } }
      }
      if (sp == 0u) { break; }
      sp--; i = stack[sp]; continue;
    }
    let l = n.first; let r = l + 1u;
    let dl = box(o, inv, nodes[l].lo, nodes[l].hi, h.t);
    let dr = box(o, inv, nodes[r].lo, nodes[r].hi, h.t);
    if (dl > 1e29 && dr > 1e29) { if (sp == 0u) { break; } sp--; i = stack[sp]; continue; }
    if (dl <= dr) { i = l; if (dr < 1e29) { stack[sp] = r; sp++; } }
    else { i = r; if (dl < 1e29) { stack[sp] = l; sp++; } }
  }
  return h;
}
fn sky(d: vec3f) -> vec3f {
  if (P.env.z <= 0.0) { return vec3f(P.base.w); }
  let el = asin(clamp(d.z, -1.0, 1.0)) / PI + 0.5;
  let along = d.x * P.env.x + d.y * P.env.y;
  let across = -d.x * P.env.y + d.y * P.env.x;
  let az = atan2(across, along) / (2.0 * PI) + 0.5;
  let i = min(u32(az * 512.0), 511u); let j = min(u32(el * 256.0), 255u);
  let k = (j * 512u + i) * 3u;
  return vec3f(envmap[k], envmap[k + 1u], envmap[k + 2u]) * P.env.z + P.base.w;
}
fn backplate(y: f32) -> vec3f {
  let s = clamp(y / P.top.w, 0.0, 1.0);
  return mix(P.top.xyz, P.base.xyz, s * (3.0 - s * s) / 2.0);
}
fn thin(p: vec3f) -> f32 {
  if (P.floor.w < 0.5) { return 1.0; }
  let r = length(p.xy - P.centre.xy) / P.centre.w;
  let t = clamp((r - P.floor.y) / (P.floor.z - P.floor.y), 0.0, 1.0);
  return 1.0 - t * t * t * (t * (6.0 * t - 15.0) + 10.0);
}
fn basis(n: vec3f) -> mat3x3f {
  let s = select(-1.0, 1.0, n.z >= 0.0); let a = -1.0 / (s + n.z); let b = n.x * n.y * a;
  return mat3x3f(vec3f(1.0 + s * n.x * n.x * a, s * b, -s * n.x), vec3f(b, s + n.y * n.y * a, -n.y), n);
}
fn fresnel(c: f32, eta: f32) -> f32 {
  let g2 = eta * eta - 1.0 + c * c; if (g2 < 0.0) { return 1.0; }
  let g = sqrt(g2); let a = (g - c) / (g + c); let b = (c * (g + c) - 1.0) / (c * (g - c) + 1.0);
  return 0.5 * a * a * (1.0 + b * b);
}
fn ggx_d(h: f32, a: f32) -> f32 { let k = h * h * (a * a - 1.0) + 1.0; return a * a / (PI * k * k); }
fn g1(c: f32, a: f32) -> f32 { return 2.0 * c / (c + sqrt(a * a + (1.0 - a * a) * c * c)); }
fn vndf(v: vec3f, a: f32) -> vec3f {
  let vh = normalize(vec3f(a * v.x, a * v.y, v.z));
  let l2 = vh.x * vh.x + vh.y * vh.y;
  let t1 = select(vec3f(1.0, 0.0, 0.0), vec3f(-vh.y, vh.x, 0.0) / sqrt(max(l2, 1e-12)), l2 > 1e-9);
  let t2 = cross(vh, t1);
  let r = sqrt(rnd()); let ph = 2.0 * PI * rnd();
  let x = r * cos(ph); let s = 0.5 * (1.0 + vh.z);
  let y = (1.0 - s) * sqrt(max(0.0, 1.0 - x * x)) + s * r * sin(ph);
  let n = x * t1 + y * t2 + sqrt(max(0.0, 1.0 - x * x - y * y)) * vh;
  return normalize(vec3f(a * n.x, a * n.y, max(1e-6, n.z)));
}
fn energy(nv: f32, rough: f32) -> f32 {
  let r = rough * vec4f(-1.0, -0.0275, -0.572, 0.022) + vec4f(1.0, 0.0425, 1.04, -0.04);
  let a = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
  let ab = vec2f(-1.04, 1.04) * a + r.zw;
  return clamp(ab.x + ab.y, 0.3, 1.0);
}
const GLOSS_STEPS = 32u;
/// What the colour under a gloss keeps at this angle, and the gloss light that bounced twice (gloss.rs).
fn under_gloss(m: Mat, c: f32) -> vec2f {
  let at = clamp(c * f32(GLOSS_STEPS) - 0.5, 0.0, f32(GLOSS_STEPS - 1u)); let i = min(u32(at), GLOSS_STEPS - 2u);
  let row = u32(m.coat.w) * 2u * GLOSS_STEPS + i;
  let whole = mix(tables[row], tables[row + 1u], at - f32(i));
  return vec2f(mix(1.0, whole.x, shine), whole.y * shine);
}
/// The share of the light a sheen sends back at this angle (gloss.rs).
fn sheen_share(m: Mat, c: f32) -> f32 {
  let at = clamp(c * f32(GLOSS_STEPS) - 0.5, 0.0, f32(GLOSS_STEPS - 1u)); let i = min(u32(at), GLOSS_STEPS - 2u);
  let row = (u32(m.coat.w) * 2u + 1u) * GLOSS_STEPS + i;
  return m.coat.y * mix(tables[row].x, tables[row + 1u].x, at - f32(i));
}
fn sheen_fit(x: f32, w: f32) -> f32 {
  let s = mix(vec4f(21.5473, 3.82987, 0.19823, -1.97760), vec4f(25.3245, 3.32435, 0.16801, -1.27393), w);
  return s.x / (1.0 + s.y * pow(x, s.z)) + s.w * x + mix(-4.32054, -4.85967, w);
}
fn sheen_shadow(c: f32, w: f32) -> f32 {
  if (c < 0.5) { return exp(sheen_fit(max(c, 1e-6), w)); }
  return exp(2.0 * sheen_fit(0.5, w) - sheen_fit(max(1.0 - c, 1e-6), w));
}
/// White whatever the colour under it, times the cosine.
fn sheen_eval(m: Mat, v: vec3f, l: vec3f, h: f32) -> f32 {
  let a = max(m.coat.z * m.coat.z, 0.0015); let w = (1.0 - a) * (1.0 - a);
  let fibres = (2.0 + 1.0 / a) * pow(sqrt(max(1.0 - h * h, 1e-9)), 1.0 / a) / (2.0 * PI);
  let shade = 1.0 + sheen_shadow(v.z, w) + pow(sheen_shadow(l.z, w), 1.0 + 2.0 * pow(1.0 - l.z, 8.0));
  return m.coat.y * fibres / shade / (4.0 * v.z);
}
struct Bsdf { f: vec3f, pdf: f32 };
fn spec_chance(m: Mat, nv: f32) -> f32 {
  let d = m.spec.x * fresnel(nv, m.spec.y);
  return clamp(mix(max(0.2, d), 1.0, m.base.w), 0.0, 1.0);
}
/// Local frame, z the shading normal. Times the cosine.
fn principled(m: Mat, v: vec3f, l: vec3f) -> Bsdf {
  if (l.z <= 0.0 || v.z <= 0.0) { return Bsdf(vec3f(0.0), 0.0); }
  let rough = m.tint.w; let a = max(rough * rough, 0.0015);
  let h = normalize(v + l); let vh = max(dot(v, h), 0.0);
  let d = ggx_d(h.z, a); let gv = g1(v.z, a);
  let s = d * gv * g1(l.z, a) / (4.0 * v.z);
  let f0 = m.base.xyz;
  let fm = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
  let e = energy(v.z, rough);
  let metal = fm * m.spec.x * (1.0 + f0 * (1.0 / e - 1.0)) * s;
  let fd = m.spec.x * fresnel(vh, m.spec.y);
  let gv2 = under_gloss(m, v.z); let gl2 = under_gloss(m, l.z);
  let through = gv2.x * gl2.x;
  let sc = dot(v, l) - v.z * l.z;
  let on = (1.0 + rough * select(sc, sc / max(v.z, l.z), sc > 0.0)) * PI / (PI + (PI / 2.0 - 2.0 / 3.0) * rough);
  let plastic = fd * s + gv2.y * gl2.y * l.z + m.base.xyz * through * on / PI * l.z;
  let coat = min(1.0, (1.0 - m.coat.x * fresnel(l.z, 1.5)) / (1.0 - m.coat.x * fresnel(v.z, 1.5)));
  let ps = spec_chance(m, v.z);
  let pdf = ps * d * gv / (4.0 * v.z) + (1.0 - ps) * l.z / PI;
  let under = mix(plastic, metal, m.base.w) * coat;
  if (m.coat.y <= 0.0) { return Bsdf(under, pdf); }
  let kept = min(1.0 - sheen_share(m, v.z), 1.0 - sheen_share(m, l.z));
  return Bsdf(under * kept + sheen_eval(m, v, l, h.z), pdf);
}
fn mis(a: f32, b: f32) -> f32 { let x = a * a; let y = b * b; return x / max(x + y, 1e-20); }

const ROWS = 4096u;
const ROWS_A_LINE = 16.0;
const LEVELS = 9u;
const PIXELS_A_ROW = 1.3;
const OUTLINES = 2.0;
const LIES_FLAT = 0.998;
const LINE_WIDE = 0.42;
const SIDE = 2u * ROWS - ((2u * ROWS) >> LEVELS);
/// One row of the beads (layers.rs) at one fineness, between its neighbours.
fn bead_row(side: u32, level: u32, lines: f32) -> vec2f {
  let rows = ROWS >> level;
  let at = fract(lines * ROWS_A_LINE / f32(ROWS)) * f32(rows) - 0.5;
  let i = u32(i32(floor(at)) + i32(rows)) % rows;
  let top = P.count.z + side * SIDE + 2u * ROWS - ((2u * ROWS) >> level);
  return mix(tables[top + i], tables[top + (i + 1u) % rows], fract(at));
}
/// A bead between two levels: its tilt, how much of its gloss shows, and the tilt too fine to draw.
fn bead_at(side: u32, fine: u32, share: f32, lines: f32) -> vec3f {
  let spread = P.count.z + 3u * SIDE + side * LEVELS + fine;
  return vec3f(mix(bead_row(side, fine, lines), bead_row(side, fine + 1u, lines), share), mix(tables[spread].x, tables[spread + 1u].x, share));
}
fn inside(at: u32) -> f32 { let two = tables[P.count.w + at / 2u]; return select(two.x, two.y, (at & 1u) == 1u); }
/// How far a point is into a flat face (flats.rs), and the way that grows.
fn inside_at(flat_: u32, p: vec2f) -> vec3f {
  let head = P.count.w + 3u * flat_;
  let texel = tables[head + 1u].x; let starts = u32(tables[head + 1u].y); let size = tables[head + 2u];
  let place = clamp((p - tables[head]) / texel - 0.5, vec2f(0.0), size - 1.001);
  let i = vec2u(place); let t = fract(place); let w = u32(size.x); let k = starts + i.y * w + i.x;
  let a = inside(k); let b = inside(k + 1u); let c = inside(k + w); let d = inside(k + w + 1u);
  let grows = vec2f(mix(b - a, d - c, t.y), mix(c - a, d - b, t.x));
  return vec3f(mix(mix(a, b, t.x), mix(c, d, t.x), t.y), grows / max(length(grows), 1e-9));
}
fn scattered(m: Mat, v: vec3f, l: vec3f, seeped: bool) -> Bsdf {
  if (!seeped) { return principled(m, v, l); }
  let c = max(l.z, 0.0) / PI; return Bsdf(vec3f(c), c);
}
struct Laid { n: vec3f, undrawn: f32, shine: f32 };
/// The bead a printer left here: the normal, the tilt too fine to draw, and how much of its gloss shows.
/// `seen` is how wide a pixel is on a surface that faces the camera.
fn laid_down(m: Mat, flat_: f32, p: vec3f, n: vec3f, ng: vec3f, d: vec3f, seen: f32) -> Laid {
  var ironed = 0.0;
  let up = m.layers.xyz; let c = dot(ng, up); let height = dot(p, up) - m.emit.w;
  var side = 0u; var way = up; var lines = height / m.layers.w; var wide = m.layers.w;
  if (abs(c) > LIES_FLAT) {
    side = select(1u, 2u, c < 0.0);
    way = select(m.across.xyz, cross(up, m.across.xyz), fract(round(lines) * 0.5) > 0.25);
    wide = LINE_WIDE; lines = dot(p, way) / wide;
    if (flat_ > 0.0) {
      let turned = cross(up, m.across.xyz);
      let x = (m.across.xyz - turned) * sqrt(0.5); let y = (m.across.xyz + turned) * sqrt(0.5);
      let edge = inside_at(u32(flat_) - 1u, vec2f(dot(p, x), dot(p, y)));
      if (edge.x < OUTLINES * wide) { way = x * edge.y + y * edge.z; lines = edge.x / wide; }
    }
  }
  else {
    // A wall that leans shows more of each layer, filled with lines as wide as any other (Layers::slope).
    let leans = dot(n, up); let shows = m.layers.w / sqrt(max(1.0 - leans * leans, 1e-6));
    let beads = max(round(shows / LINE_WIDE), 1.0);
    lines *= beads; wide = shows / beads;
    ironed = clamp((shows - m.layers.w) / max(LINE_WIDE - m.layers.w, 1e-3), 0.0, 1.0);
  }
  let over = normalize(way - n * dot(way, n) + vec3f(1e-9));
  // A pixel covers more of a surface that leans away, along the way it leans.
  let covers = seen * length(vec2f(1.0, dot(d, over) / min(dot(d, n), -0.05)));
  let level = clamp(log2(covers * PIXELS_A_ROW * ROWS_A_LINE / wide), 0.0, f32(LEVELS - 1u));
  let fine = min(u32(level), LEVELS - 2u);
  var bead = bead_at(side, fine, level - f32(fine), lines);
  if (ironed > 0.0) { bead = mix(bead, bead_at(1u, fine, level - f32(fine), lines), ironed); }
  return Laid(normalize(n + over * bead.x), bead.z, bead.y);
}
struct Seen { c: vec3f, albedo: vec3f, n: vec3f };
fn path(o0: vec3f, d0: vec3f, y: f32) -> Seen {
  var o = o0; var d = d0;
  var beta = vec3f(1.0); var sum = vec3f(0.0);
  var seen = Seen(vec3f(0.0), vec3f(0.0), vec3f(0.0));
  var pdf = 0.0; var straight = true; var glass = false; var first = true; var travelled = 0.0;
  let eps = P.env.w;
  for (var depth = 0u; depth < P.count.y; ) {
    let h = trace(o, d, 1e30, false);
    var t = h.t; var on_floor = false;
    if (d.z < 0.0 && o.z > P.floor.x) {
      let tf = (P.floor.x - o.z) / d.z;
      if (tf < t && rnd() < thin(o + d * tf)) { t = tf; on_floor = true; }
    }
    if (!straight) {
      for (var i = 0u; i < P.count.x; i++) {
        let q = quads[i]; let c = dot(d, q.n.xyz);
        if (c >= 0.0) { continue; }
        let tq = dot(q.p.xyz - o, q.n.xyz) / c;
        if (tq <= 0.0 || tq >= t) { continue; }
        let r = o + d * tq - q.p.xyz;
        let a = dot(r, q.e1.xyz) / dot(q.e1.xyz, q.e1.xyz); let b = dot(r, q.e2.xyz) / dot(q.e2.xyz, q.e2.xyz);
        if (a < 0.0 || a > 1.0 || b < 0.0 || b > 1.0) { continue; }
        let pl = tq * tq / (-c * q.n.w) / f32(P.count.x);
        sum += beta * vec3f(q.p.w, q.e1.w, q.e2.w) * select(mis(pdf, pl), 1.0, glass);
      }
    }
    if (h.tri == 0xffffffffu && !on_floor) {
      let c = select(sky(d), backplate(y), straight && P.floor.w > 0.5);
      sum += beta * c;
      if (first) { seen.albedo = min(c, vec3f(1.0)); }
      break;
    }
    var p = o + d * t;
    var n: vec3f; var ng: vec3f; var m: Mat;
    if (on_floor) { n = vec3f(0.0, 0.0, 1.0); ng = n; m = mats[0]; }
    else {
      let tr = tris[h.tri]; let k = h.tri * 9u; let w = 1.0 - h.u - h.v;
      n = normalize(w * vec3f(normals[k], normals[k+1u], normals[k+2u]) + h.u * vec3f(normals[k+3u], normals[k+4u], normals[k+5u]) + h.v * vec3f(normals[k+6u], normals[k+7u], normals[k+8u]));
      ng = normalize(cross(tr.e1.xyz, tr.e2.xyz));
      // On the triangle itself: along the ray it is off by the ray's length in rounding.
      p = tr.a.xyz + h.u * tr.e1.xyz + h.v * tr.e2.xyz;
      m = mats[u32(tr.a.w)];
    }
    let front = dot(ng, d) < 0.0;
    if (!front) { ng = -ng; }
    if (dot(n, ng) < 0.0) { n = -n; }
    travelled += t;
    shine = 1.0;
    if (m.layers.w > 0.0 && (first || glass)) {
      let l = laid_down(m, tris[h.tri].e1.w, p, n, ng, d, travelled * 2.0 * length(P.up.xyz) / f32(P.size.y));
      n = l.n;
      m.tint.w = min(pow(pow(m.tint.w, 4.0) + l.undrawn, 0.25), 1.0);
      shine = mix(l.shine, 1.0, m.base.w); m.spec.x *= shine; m.coat.y *= shine;
    }
    if (dot(n, d) > -1e-3) { n = normalize(n - d * (dot(n, d) + 2e-3)); }
    sum += beta * m.emit.xyz;
    if (first) { seen.albedo = select(m.base.xyz, vec3f(1.0), m.spec.z > 0.0); seen.n = n; first = false; }
    let f = basis(n); let v = -d * f;
    depth++;
    if (m.spec.z > 0.0 && rnd() < m.spec.z) {
      if (!front) { beta *= exp(log(max(m.tint.xyz, vec3f(1e-3))) * t / m.spec.w); }
      let a = max(m.tint.w * m.tint.w, 0.0005);
      let mh = vndf(v, a); let c = max(dot(v, mh), 0.0);
      let eta = select(1.0 / m.spec.y, m.spec.y, front);
      let fr = fresnel(c, eta);
      var l: vec3f;
      if (rnd() < fr) { l = reflect(-v, mh); if (l.z <= 0.0) { break; } }
      else { l = refract(-v, mh, 1.0 / eta); if (l.z >= 0.0) { break; } }
      beta *= g1(abs(l.z), a);
      d = normalize(f * l); o = p + ng * select(-eps, eps, l.z > 0.0);
      glass = true; straight = false; continue;
    }
    var org = p + ng * eps;
    let coat = m.coat.x * fresnel(v.z, 1.5);
    if (coat > 0.0 && rnd() < coat) {
      d = normalize(f * vec3f(-v.x, -v.y, v.z)); if (dot(d, ng) <= 0.0) { break; }
      o = org; straight = false; glass = true; continue;
    }
    // What seeps in scatters from the far side of the surface, with no gloss of its own.
    var seeps = m.across.w * (1.0 - m.base.w); var local = f;
    if (seeps > 0.0) {
      if (rnd() < seeps) {
        beta *= m.base.xyz * under_gloss(m, v.z).x * (1.0 - sheen_share(m, v.z)); ng = -ng; org = p + ng * eps; local = basis(-n);
      } else { beta /= 1.0 - seeps; m.base = vec4f(m.base.xyz * (1.0 - seeps), m.base.w); seeps = 0.0; }
    }
    if (P.count.x > 0u) {
      let q = quads[min(u32(rnd() * f32(P.count.x)), P.count.x - 1u)];
      let r = q.p.xyz + q.e1.xyz * rnd() + q.e2.xyz * rnd() - org;
      let dist = length(r); let l = r / dist; let c = -dot(l, q.n.xyz);
      if (c > 0.0 && dot(l, ng) > 0.0) {
        let b = scattered(m, v, l * local, seeps > 0.0);
        if (b.pdf > 0.0 && trace(org, l, dist * 0.9999, true).tri == 0xffffffffu) {
          let pl = dist * dist / (c * q.n.w) / f32(P.count.x);
          sum += beta * b.f * vec3f(q.p.w, q.e1.w, q.e2.w) / pl * mis(pl, b.pdf);
        }
      }
    }
    let a = max(m.tint.w * m.tint.w, 0.0015);
    var l: vec3f;
    if (seeps <= 0.0 && rnd() < spec_chance(m, v.z)) { l = reflect(-v, vndf(v, a)); }
    else { let r = sqrt(rnd()); let ph = 2.0 * PI * rnd(); l = vec3f(r * cos(ph), r * sin(ph), sqrt(max(0.0, 1.0 - r * r))); }
    let b = scattered(m, v, l, seeps > 0.0);
    if (b.pdf <= 0.0) { break; }
    d = normalize(local * l);
    if (dot(d, ng) <= 0.0) { break; }
    beta *= b.f / b.pdf; pdf = b.pdf; o = org; straight = false; glass = false;
    // A path that carries little is mostly dropped, and the ones kept stand for it.
    if (depth >= 3u) {
      let keeps = clamp(max(beta.x, max(beta.y, beta.z)), 0.05, 1.0);
      if (rnd() >= keeps) { break; }
      beta /= keeps;
    }
  }
  seen.c = sum;
  return seen;
}
@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
  let w = P.size.x; let h = P.size.y;
  if (id.x >= w || id.y >= h) { return; }
  var c = vec3f(0.0); var al = vec3f(0.0); var no = vec3f(0.0); var squares = 0.0;
  for (var s = P.size.z; s < P.size.z + P.size.w; s++) {
    state = hash(vec3u(id.x, id.y, s));
    let j = vec2f(rnd(), rnd());
    let x = (f32(id.x) + j.x) / f32(w); let y = (f32(id.y) + j.y) / f32(h);
    let d = normalize(P.fwd.xyz + P.right.xyz * (2.0 * x - 1.0) + P.up.xyz * (1.0 - 2.0 * y));
    let r = path(P.eye.xyz, d, y);
    if (all(r.c == r.c)) { c += r.c; let l = dot(r.c, vec3f(0.2126, 0.7152, 0.0722)); squares += l * l; }
    al += r.albedo; no += r.n;
  }
  let i = id.y * w + id.x; let n = w * h;
  let k = f32(P.size.w);
  out[i] += vec4f(c, k); out[n + i] += vec4f(al, squares); out[2u * n + i] += vec4f(no, k);
}
