// The noise of a few samples smoothed out, edge-avoiding: an à-trous wavelet led by how noisy each pixel still is
// (Schied et al. 2017, "Spatiotemporal Variance-Guided Filtering", its spatial half). The more samples, the less it
// does, so the picture ends as traced. The light is smoothed without the colour under it, and the normals it stops at
// carry the lines a printer leaves.
struct Pass { width: u32, height: u32, reach: u32, first: u32 };
@group(0) @binding(0) var<uniform> P: Pass;
@group(0) @binding(1) var<storage, read> sums: array<vec4f>;
@group(0) @binding(2) var<storage, read> rough: array<vec4f>;
@group(0) @binding(3) var<storage, read_write> smoothed: array<vec4f>;

/// How far apart two pixels may be, in their own noise, and still be one tone.
const TONE = 3.0;
const SAME_WAY = 96.0;
const SAME_COLOUR = 40.0;
/// With this many samples a pixel unlike all its neighbours is a detail, not noise.
const LONE_UNDER = 16.0;

fn bright(c: vec3f) -> f32 { return dot(c, vec3f(0.2126, 0.7152, 0.0722)); }

/// The light on a pixel with the colour under it divided out, and how much its mean still varies.
fn traced(i: u32) -> vec4f {
  let light = sums[i]; let under = sums[P.width * P.height + i];
  let samples = max(light.w, 1.0);
  let mean = light.xyz / samples; let colour = max(under.xyz / samples, vec3f(0.02));
  let l = bright(mean); let l2 = under.w / samples;
  // Two or three samples may agree by chance: what they leave unsaid counts as noise.
  let varies = max(l2 - l * l, 0.0) / max(samples - 1.0, 1.0) + 0.5 * l * l / (samples * samples);
  let under_l = max(bright(colour), 0.02);
  return vec4f(mean / colour, varies / (under_l * under_l));
}
fn at(p: vec2i) -> vec4f {
  let i = u32(p.y) * P.width + u32(p.x);
  if (P.first == 1u) { return traced(i); }
  return rough[i];
}

/// No brighter and no darker than what is round it: a lone pixel on an edge has no neighbour alike to be smoothed with.
fn among_neighbours(own: vec4f, here: vec2i, most: vec2i) -> vec4f {
  var low = 1e9; var high = 0.0;
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
    if (x == 0 && y == 0) { continue; }
    let l = bright(at(clamp(here + vec2i(x, y), vec2i(0), most)).xyz);
    low = min(low, l); high = max(high, l);
  } }
  let l = bright(own.xyz);
  if (l < low) { return vec4f(select(vec3f(low), own.xyz * (low / l), l > 1e-4), own.w); }
  if (l > high) { return vec4f(own.xyz * (high / l), own.w); }
  return own;
}

@compute @workgroup_size(8, 8)
fn main(@builtin(global_invocation_id) id: vec3u) {
  if (id.x >= P.width || id.y >= P.height) { return; }
  let n = P.width * P.height; let i = id.y * P.width + id.x;
  let most = vec2i(i32(P.width), i32(P.height)) - 1; let here = vec2i(id.xy);
  let samples = max(sums[i].w, 1.0);
  var middle = at(here);
  if (P.first == 1u && samples < LONE_UNDER) { middle = among_neighbours(middle, here, most); }
  let l = bright(middle.xyz);
  let facing = sums[2u * n + i].xyz / samples; let colour = sums[n + i].xyz / samples;
  var noise = 0.0; var weighed = 0.0;
  for (var y = -1; y <= 1; y++) { for (var x = -1; x <= 1; x++) {
    let w = 1.0 / f32((1 + abs(x)) * (1 + abs(y)));
    noise += w * at(clamp(here + vec2i(x, y), vec2i(0), most)).w; weighed += w;
  } }
  let spread = TONE * sqrt(max(noise / weighed, 0.0)) + 1e-4;
  var kernel = array<f32, 3>(0.375, 0.25, 0.0625);
  var sum = middle.xyz * 0.140625; var varies = middle.w * 0.019775; var whole = 0.140625;
  for (var y = -2; y <= 2; y++) { for (var x = -2; x <= 2; x++) {
    if (x == 0 && y == 0) { continue; }
    let q = here + vec2i(x, y) * i32(P.reach);
    if (any(q < vec2i(0)) || any(q > most)) { continue; }
    let j = u32(q.y) * P.width + u32(q.x);
    let theirs = at(q);
    let turned = sums[2u * n + j].xyz / samples - facing; let other = sums[n + j].xyz / samples - colour;
    let alike = exp(-abs(bright(theirs.xyz) - l) / spread - SAME_WAY * 0.5 * dot(turned, turned) - SAME_COLOUR * dot(other, other));
    let w = kernel[abs(x)] * kernel[abs(y)] * alike;
    sum += theirs.xyz * w; varies += theirs.w * w * w; whole += w;
  } }
  smoothed[i] = vec4f(sum / whole, varies / (whole * whole));
}
