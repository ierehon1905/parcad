//! Threads, held to the closed form of each end: docs/GOTCHAS.md, "Threads: how an end
//! is finished".

use super::*;

/// How far a built thread's volume may read from its closed form, relative.
/// Every ISO coarse size M2 to M20, 1 to 20 turns, both hands, read within
/// 3e-6; a boolean that dropped a piece reads 16% or more.
pub(in crate::backend) const THREAD_VOLUME_TOLERANCE: f64 = 2e-5;

/// An ISO basic-profile thread from `from` to `to`, centred on the Z axis.
///
/// The construction and why it is this one are in docs/DEV_GOTCHAS.md, "Threads":
/// the tooth is swept along a helix of one edge per turn, the core cylinder
/// spans exactly the swept height, and the ends are squared by cutting two
/// boxes. A core shorter than the sweep, or a common with a cylinder in place
/// of the boxes, returns valid closed solids of the wrong volume.
///
/// A countersink is part of the core, so the tooth is fused once: two cones
/// fused onto the threaded core gave a cutter that measured right and cut a
/// box whose surface did not close. A chamfer is a ring cut last.
pub(in crate::backend) fn build_thread(form: &ThreadForm, from: f64, to: f64, bottom: ThreadEnd, top: ThreadEnd) -> Result<Shape> {
    let (z0, turns) = form.sweep_span(from, to);
    let height = f64::from(turns) * form.pitch;
    let helix = HelixByTurn {
        radius: form.minor_radius(),
        pitch: form.pitch,
        turns,
        left_handed: form.hand == Hand::Left,
        z0,
    };
    let spine = helix.spine().map_err(|e| anyhow::anyhow!(e))?;
    let deviation = helix.deviation(&spine, 200);
    breadcrumb(&format!(
        "thread spine of {turns} turns strays at most {deviation:.2e} mm from the exact helix"
    ));
    if !(deviation <= HELIX_TOLERANCE_MM) {
        bail!(
            "the thread's helix strays {deviation:.2e} mm from the exact helix, over the {HELIX_TOLERANCE_MM:e} mm this backend accepts. A larger diameter or a coarser pitch fits better; please report the size"
        );
    }

    let (r_in, r_out) = (form.tooth_root_radius(), form.major_radius());
    let (w_in, w_out) = (form.tooth_root_half_width(), form.crest_half_width());
    let tooth: Vec<DVec3> = vec![
        DVec3::new(r_in, 0.0, z0 - w_in),
        DVec3::new(r_out, 0.0, z0 - w_out),
        DVec3::new(r_out, 0.0, z0 + w_out),
        DVec3::new(r_in, 0.0, z0 + w_in),
    ];
    let edges: Vec<Edge> = (0..tooth.len())
        .map(|i| Edge::segment(tooth[i], tooth[(i + 1) % tooth.len()]))
        .collect();
    let section = Wire::from_edges(&edges);
    let swept = Shape::sweep_shell(&section, &spine, SweepFrame::Frenet, 1.0)
        .map_err(|e| anyhow::anyhow!(e))?;
    let swept = facing_outward(swept.single_solid().unwrap_or(swept), &|| "the thread's swept tooth".to_string())?;

    let core = match (bottom, top) {
        (ThreadEnd::Countersink { .. }, _) | (_, ThreadEnd::Countersink { .. }) => {
            turned_about_z(&flared_core(form, (from, to), (z0, z0 + height), bottom, top))?
        }
        _ => AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, z0), form.minor_radius(), height).0,
    };
    let rod = unified(core.union(&swept).shape);
    let reach = r_out.max(form.mouth_radius() + (to - from)) + form.pitch + 1.0;
    let above = AdHocShape::make_box_point_point(
        DVec3::new(-reach, -reach, to),
        DVec3::new(reach, reach, z0 + height + form.pitch),
    )
    .0;
    let below = AdHocShape::make_box_point_point(
        DVec3::new(-reach, -reach, z0 - form.pitch),
        DVec3::new(reach, reach, from),
    )
    .0;
    let rod = unified(rod.subtract(&above).shape);
    let rod = unified(rod.subtract(&below).shape);
    let mut rod = rod.single_solid().unwrap_or(rod);
    for (end, at, up) in [(bottom, from, -1.0), (top, to, 1.0)] {
        if end == ThreadEnd::Chamfer {
            let land = form.land_radius();
            let past = form.pitch / 2.0;
            let outside = r_out + past - land;
            let ring = turned_about_z(&[
                DVec3::new(land - past, 0.0, at + up * past),
                DVec3::new(land + outside, 0.0, at - up * outside),
                DVec3::new(land + outside, 0.0, at + up * past),
            ])?;
            rod = unified(rod.subtract(&ring).shape);
            rod = rod.single_solid().unwrap_or(rod);
        }
    }

    let expected = form.volume(to - from) + form.ends_volume(from, to, bottom, top);
    let volume = rod.signed_volume();
    let slip = (volume - expected).abs() / expected;
    breadcrumb(&format!(
        "thread volume {volume:.6} mm³ against {expected:.6} in closed form ({slip:.1e})"
    ));
    if !(slip <= THREAD_VOLUME_TOLERANCE) {
        bail!(
            "the thread built as {volume:.4} mm³ where its profile gives {expected:.4} mm³ in closed form, {:.2}% off, so a boolean inside it returned the wrong solid. A length a little different often builds; please report the size, pitch and range",
            slip * 100.0
        );
    }
    Ok(rod)
}

/// Half the section of a thread's core with its countersunk ends flared, over
/// the swept height `z0` to `z1`. Each cone runs half a pitch past its end,
/// where the boxes cut it.
pub(in crate::backend) fn flared_core(form: &ThreadForm, (from, to): (f64, f64), (z0, z1): (f64, f64), bottom: ThreadEnd, top: ThreadEnd) -> Vec<DVec3> {
    let (root, mouth, past) = (form.minor_radius(), form.mouth_radius(), form.pitch / 2.0);
    // Drawn on -X: turned from +X, the core's seam lies where the tooth's faces
    // join, and a left-handed cutter of whole turns came back the wrong solid.
    let at = |r: f64, z: f64| DVec3::new(-r, 0.0, z);
    // Each flare from the swept end inward; the last point is on the root.
    let flare = |end: ThreadEnd, stop: f64, swept: f64, up: f64| match end {
        ThreadEnd::Countersink { face } => {
            let wide = mouth + (stop - face).abs() + past;
            vec![at(wide, swept), at(wide, stop + up * past), at(root, face - up * (mouth - root))]
        }
        _ => vec![at(root, swept)],
    };
    let mut below = flare(bottom, from, z0, -1.0);
    let mut above = flare(top, to, z1, 1.0);
    if let (ThreadEnd::Countersink { face: low }, ThreadEnd::Countersink { face: high }) = (bottom, top) {
        let meet = mouth - (high - low) / 2.0;
        if meet > root {
            // Too short for both: the cones cross before either reaches the root.
            below.pop();
            *above.last_mut().expect("a flare has points") = at(meet, (high + low) / 2.0);
        }
    }
    let mut outline = vec![at(0.0, z0)];
    outline.extend(below);
    outline.extend(above.into_iter().rev());
    outline.push(at(0.0, z1));
    outline
}

/// The solid a closed outline in the XZ half-plane sweeps about the Z axis.
pub(in crate::backend) fn turned_about_z(outline: &[DVec3]) -> Result<Shape> {
    let edges: Vec<Edge> = (0..outline.len())
        .map(|i| Edge::segment(outline[i], outline[(i + 1) % outline.len()]))
        .collect();
    let turned = Wire::from_edges(&edges).to_face().revolve(DVec3::ZERO, DVec3::Z, None);
    facing_outward(Shape::from(turned), &|| "the cone at the thread's end".to_string())
}

