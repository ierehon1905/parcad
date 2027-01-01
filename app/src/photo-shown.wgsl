// The smoothed light over its colour as a picture: toned and rounded as crates/parcad-photo/src/scene.rs does it
// (pbr_neutral, srgb_pixel).
@group(0) @binding(0) var<uniform> size: vec4u;
@group(0) @binding(1) var<storage, read> sums: array<vec4f>;
@group(0) @binding(2) var<storage, read> smoothed: array<vec4f>;

@vertex
fn corner(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
  return vec4f(f32(i & 1u) * 4.0 - 1.0, f32(i >> 1u) * 4.0 - 1.0, 0.0, 1.0);
}

fn pbr_neutral(lit: vec3f) -> vec3f {
  let start = 0.76;
  let x = min(lit.x, min(lit.y, lit.z));
  let c = lit - select(0.04, x - 6.25 * x * x, x < 0.08);
  let peak = max(c.x, max(c.y, c.z));
  if (peak < start) { return c; }
  let d = 1.0 - start;
  let new_peak = 1.0 - d * d / (peak + d - start);
  let g = 1.0 - 1.0 / (0.15 * (peak - new_peak) + 1.0);
  return mix(c * (new_peak / peak), vec3f(new_peak), g);
}

@fragment
fn shown(@builtin(position) at: vec4f) -> @location(0) vec4f {
  let pixel = vec2u(at.xy);
  let number = pixel.y * size.x + pixel.x;
  let colour = max(sums[size.x * size.y + number].xyz / max(sums[number].w, 1.0), vec3f(0.02));
  let c = clamp(pbr_neutral(smoothed[number].xyz * colour), vec3f(0.0), vec3f(1.0));
  let screen = select(1.055 * pow(c, vec3f(1.0 / 2.4)) - 0.055, 12.92 * c, c <= vec3f(0.0031308));
  // Less than one step either way, or a backdrop's slow fade comes out as bands.
  let nudge = fract(52.9829189 * fract(dot(at.xy, vec2f(0.06711056, 0.00583715)))) - 0.5;
  return vec4f(screen + nudge / 255.0, 1.0);
}
