//! What a plastic's gloss takes from the light on its way to the colour under
//! it and back, by how steeply the light meets it: OSPRay's rough dielectric
//! layer (Kulla and Conty 2017; Kelemen and Szirmay-Kalos 2001), worked out
//! once a surface so the shader only looks it up. The sheen over it, the pale
//! rim of a fibrous or rough surface seen edge-on, takes its share the same way
//! (Conty and Kulla 2017).

use crate::scene::Principled;
use std::f32::consts::{PI, TAU};

/// Angles it is worked out at, by cosine, the middle of each step.
pub const STEPS: usize = 32;
const SAMPLES: u32 = 512;

/// For each angle, what the colour underneath keeps and the gloss light that bounced twice or more.
/// Either is the product of the two taken at the light's angle and the eye's.
pub fn table(s: &Principled) -> [[f32; 2]; STEPS] {
    let alpha = (s.roughness * s.roughness).max(0.0015);
    let cosine = |i: usize| (i as f32 + 0.5) / STEPS as f32;
    let lost: Vec<(f32, f32)> = (0..STEPS).map(|i| reflected(cosine(i), alpha, s.ior)).collect();
    let average = |of: &dyn Fn(usize) -> f32| (0..STEPS).map(|i| 2.0 * cosine(i) * of(i)).sum::<f32>() / STEPS as f32;
    let kept_average = average(&|i| lost[i].1);
    let mirror_average = average(&|i| fresnel(cosine(i), s.ior));
    let again = mirror_average * (1.0 - kept_average) / (1.0 - mirror_average * kept_average);
    let taken = |i: usize| s.specular * (lost[i].0 + again * (1.0 - lost[i].1));
    let taken_average = average(&taken);
    let bounced = (s.specular * again / (PI * (1.0 - kept_average).max(1e-4))).sqrt();
    std::array::from_fn(|i| [(1.0 - taken(i)) / (1.0 - taken_average).sqrt(), bounced * (1.0 - lost[i].1)])
}

/// Of light meeting the gloss at this cosine: the share it reflects, and the share a perfect mirror as rough would.
fn reflected(cosine: f32, alpha: f32, ior: f32) -> (f32, f32) {
    let v = glam::Vec3::new((1.0 - cosine * cosine).sqrt(), 0.0, cosine);
    let stretched = glam::Vec3::new(alpha * v.x, 0.0, v.z).normalize();
    let side = glam::Vec3::Y;
    let over = stretched.cross(side);
    let (mut share, mut mirror) = (0.0, 0.0);
    for k in 0..SAMPLES {
        let radius = ((k as f32 + 0.5) / SAMPLES as f32).sqrt();
        let turn = TAU * (k.reverse_bits() as f32 / u32::MAX as f32);
        let x = radius * turn.cos();
        let lean = 0.5 * (1.0 + stretched.z);
        let y = (1.0 - lean) * (1.0 - x * x).max(0.0).sqrt() + lean * radius * turn.sin();
        let n = side * x + over * y + stretched * (1.0 - x * x - y * y).max(0.0).sqrt();
        let half = glam::Vec3::new(alpha * n.x, alpha * n.y, n.z.max(1e-6)).normalize();
        let out = 2.0 * v.dot(half) * half - v;
        if out.z > 0.0 {
            let unshadowed = 2.0 * out.z / (out.z + (alpha * alpha + (1.0 - alpha * alpha) * out.z * out.z).sqrt());
            mirror += unshadowed;
            share += unshadowed * fresnel(v.dot(half).max(0.0), ior);
        }
    }
    (share / SAMPLES as f32, mirror / SAMPLES as f32)
}

/// For each angle, the share of the light the sheen sends back, before its weight.
pub fn sheen_table(s: &Principled) -> [[f32; 2]; STEPS] {
    let alpha = (s.sheen_roughness * s.sheen_roughness).max(0.0015);
    std::array::from_fn(|i| [sheen((i as f32 + 0.5) / STEPS as f32, alpha), 0.0])
}

fn sheen(cosine: f32, alpha: f32) -> f32 {
    let v = glam::Vec3::new((1.0 - cosine * cosine).sqrt(), 0.0, cosine);
    let sum: f32 = (0..SAMPLES)
        .map(|k| {
            let up = (k as f32 + 0.5) / SAMPLES as f32;
            let turn = TAU * (k.reverse_bits() as f32 / u32::MAX as f32);
            let level = (1.0 - up * up).sqrt();
            let l = glam::Vec3::new(level * turn.cos(), level * turn.sin(), up);
            let lean = (1.0 - (v + l).normalize().z.powi(2)).max(0.0).sqrt();
            let fibres = (2.0 + 1.0 / alpha) * lean.powf(1.0 / alpha) / TAU;
            let softer = 1.0 + 2.0 * (1.0 - up).powi(8);
            fibres / (1.0 + shadow(cosine, alpha) + shadow(up, alpha).powf(softer)) / (4.0 * cosine)
        })
        .sum();
    (sum * TAU / SAMPLES as f32).min(1.0)
}

fn shadow(cosine: f32, alpha: f32) -> f32 {
    let w = (1.0 - alpha) * (1.0 - alpha);
    let fit = |x: f32| {
        let of = |sharp: f32, soft: f32| w * sharp + (1.0 - w) * soft;
        of(25.3245, 21.5473) / (1.0 + of(3.32435, 3.82987) * x.powf(of(0.16801, 0.19823))) + of(-1.27393, -1.97760) * x + of(-4.85967, -4.32054)
    };
    if cosine < 0.5 { fit(cosine).exp() } else { (2.0 * fit(0.5) - fit(1.0 - cosine)).exp() }
}

fn fresnel(cosine: f32, ior: f32) -> f32 {
    let g = (ior * ior - 1.0 + cosine * cosine).max(0.0).sqrt();
    let a = (g - cosine) / (g + cosine);
    let b = (cosine * (g + cosine) - 1.0) / (cosine * (g - cosine) + 1.0);
    0.5 * a * a * (1.0 + b * b)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;

    #[test]
    fn a_sheen_is_a_rim() {
        let table = sheen_table(&Principled { sheen_roughness: 0.5, ..Principled::plastic(Vec3::ONE, 0.5) });
        assert!(table.iter().all(|[share, _]| (0.0..=1.0).contains(share)));
        assert!(table[1][0] > 3.0 * table[STEPS - 1][0], "{table:?}");
    }

    #[test]
    fn white_under_gloss_gives_back_nearly_all_the_light() {
        for roughness in [0.1, 0.5, 0.9] {
            let s = Principled { specular: 1.0, ..Principled::plastic(Vec3::ONE, roughness) };
            let table = table(&s);
            let alpha = roughness * roughness;
            for i in [8, 20, 31] {
                let cosine = (i as f32 + 0.5) / STEPS as f32;
                let gathered = |k: usize| (0..STEPS).map(|j| 2.0 * (j as f32 + 0.5) / STEPS as f32 * table[j][k]).sum::<f32>() / STEPS as f32;
                let under = table[i][0] * gathered(0);
                let again = PI * table[i][1] * gathered(1);
                let whole = under + again + reflected(cosine, alpha, s.ior).0;
                assert!((whole - 1.0).abs() < 0.02, "roughness {roughness}, cosine {cosine}: {whole}");
            }
        }
    }
}
