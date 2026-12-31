use crate::backend::*;

/// A sweep's spine as a wire, where it starts, its direction there, and the
/// box its points lie in.
pub(in crate::backend) fn sweep_spine_wire(spine: &SweepSpine, path: &[V3], id: NodeId, label: &str) -> Result<(Wire, DVec3, DVec3, (DVec3, DVec3))> {
    let p3 = |p: &parcad_core::graph::V3| DVec3::new(p.x, p.y, p.z);
    let spine_parts = match spine {
        SweepSpine::Path(pieces) => {
            let spine_edges: Vec<Edge> = pieces
                .iter()
                .map(|piece| match piece {
                    SpinePiece::Run { from, to } => Edge::segment(p3(from), p3(to)),
                    SpinePiece::Bend { from, mid, to } => {
                        Edge::arc(p3(from), p3(mid), p3(to))
                    }
                })
                .collect();
            // The first piece is always a run: validation trims a
            // corner strictly short of the leg before it.
            let (start, tangent) = match pieces[0] {
                SpinePiece::Run { from, to } => {
                    (p3(&from), (p3(&to) - p3(&from)).normalize())
                }
                SpinePiece::Bend { .. } => bail!(
                    "node {id} ({label}): sweep spine unexpectedly starts with a bend"
                ),
            };
            let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
            for p in path {
                lo = lo.min(p3(p));
                hi = hi.max(p3(p));
            }
            (Wire::from_edges(&spine_edges), start, tangent, (lo, hi))
        }
        SweepSpine::Spline(curve) => {
            let poles: Vec<DVec3> = curve.poles.iter().map(|&[x, y, z]| DVec3::new(x, y, z)).collect();
            let (knots, mults) = curve.distinct_knots();
            let edge = Edge::bspline(&poles, &knots, &mults, curve.degree)
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            let d = curve.derivatives(curve.domain().0, 1);
            let (mut lo, mut hi) = (DVec3::splat(f64::MAX), DVec3::splat(f64::MIN));
            for p in &poles {
                lo = lo.min(*p);
                hi = hi.max(*p);
            }
            (
                Wire::from_edges([&edge]),
                DVec3::from(d[0]),
                DVec3::from(d[1]).normalize(),
                (lo, hi),
            )
        }
        SweepSpine::Helix(h) => {
            let exact = SweptHelix {
                start_radius: h.radius,
                end_radius: h.end_radius(),
                pitch: h.pitch,
                turns: h.turns,
                left_handed: h.hand == Hand::Left,
            };
            let wire = exact
                .spine()
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            // The kernel sweeps a B-spline fitted to the helix, not
            // the helix; how far apart the two are is measured here.
            let deviation = exact.deviation(&wire, HELIX_SAMPLES);
            breadcrumb(&format!(
                "helix spine of node {id} strays at most {deviation:.2e} mm from the exact helix"
            ));
            if !(deviation <= HELIX_TOLERANCE_MM) {
                bail!(
                    "node {id} ({label}): the helix's fitted curve strays {deviation:.2e} mm from the exact helix, over the {HELIX_TOLERANCE_MM:e} mm this backend accepts. Fewer turns per sweep, or a union of shorter helices, keeps the fit inside it"
                );
            }
            let theta = 2.0 * std::f64::consts::PI * h.turns;
            let hand = if exact.left_handed { -1.0 } else { 1.0 };
            let tangent = DVec3::new(
                (exact.end_radius - exact.start_radius) / theta,
                hand * exact.start_radius,
                h.height() / theta,
            )
            .normalize();
            let r = exact.start_radius.max(exact.end_radius);
            let half = h.height() / 2.0;
            (
                wire,
                DVec3::new(exact.start_radius, 0.0, -half),
                tangent,
                (DVec3::new(-r, -r, -half), DVec3::new(r, r, half)),
            )
        }
    };
    Ok(spine_parts)
}

/// The in-plane axes a swept profile is drawn on at a spine's start: its +Y
/// as close to global +Z as the tangent allows; on a helix +X points away
/// from the axis.
pub(in crate::backend) fn profile_axes(tangent: DVec3, helix: bool) -> (DVec3, DVec3) {
    let v_axis = if tangent.z.abs() < 1.0 - 1e-9 {
        (DVec3::Z - tangent * tangent.z).normalize()
    } else {
        DVec3::Y
    };
    let mut u_axis = v_axis.cross(tangent);
    if helix && u_axis.x < 0.0 {
        u_axis = -u_axis;
    }
    (u_axis, v_axis)
}


pub(in crate::backend) fn lower_revolve(node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, profile: &[parcad_core::section::SectionEntry]) -> Result<BuiltShape> {
    Ok({
    breadcrumb(&format!(
        "revolve node {id} ({label}) of a {}-entry section",
        profile.len()
    ));
    // The graph owns the rules; the kernel only reports where they
    // were broken.
    let section = Op::validate_profile(profile)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;

    // The section is drawn in the XZ plane at y = 0: x is the radius,
    // which is the plane the revolution sweeps out of.
    let (wire, fitted) = section_wire_fitted(&section, |[r, z]| DVec3::new(r, 0.0, z), "revolve profile")
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    // The graph checked a fit's points and an inset's outline against
    // the axis; the curve between the points and the inset itself are
    // the kernel's, so they are measured here.
    if section.has_fit() || section.inset.is_some() {
        if let Some((lo, _)) = wire.to_shape().bounds_optimal() {
            if lo.x < -1e-6 {
                bail!(
                    "node {id} ({label}): the revolve profile's {} reaches radius {:.4}, left of the axis. A profile that crosses the axis sweeps through itself; {}",
                    if section.inset.is_some() { "inset" } else { "fitted curve" },
                    lo.x,
                    if section.inset.is_some() {
                        "draw the outline no further past the axis than the inset's distance"
                    } else {
                        "keep the points at radius >= 0 and, where they touch the axis, tighten the tolerance"
                    }
                );
            }
        }
    }
    let face = checked_face(&section, &wire, &fitted, "revolve profile")
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    let solid = face.revolve(DVec3::ZERO, DVec3::Z, None);

    let placed = facing_outward(Shape::from(solid), &|| format!("node {id} ({label})'s revolution"))?;
    let placed = if offset == DVec3::ZERO {
        placed
    } else {
        placed.translated(offset)
    };

    BuiltShape::primitive(placed, node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_torus(node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, major: &f64, minor: &f64, sweep: &f64) -> Result<BuiltShape> {
    Ok({
    breadcrumb(&format!(
        "torus node {id} ({label}), major {major} minor {minor}, {sweep}° of sweep"
    ));
    Op::validate_torus(*major, *minor, *sweep)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;

    // `BRepPrimAPI_MakeTorus` is not bound, but a torus is a circle
    // revolved about a parallel axis — the same construction as
    // `Op::Revolve`, with `Edge::circle` in place of the segments. The
    // circle is drawn in the XZ plane so the revolution sweeps out of
    // it, exactly as a revolve section is.
    let circle = Edge::circle(DVec3::new(*major, 0.0, 0.0), DVec3::Y, *minor);
    let face = Face::from_wire(&Wire::from_edges([&circle]));
    let arc = (*sweep < 360.0).then(|| Angle::Degrees(*sweep));
    let solid = face.revolve(DVec3::ZERO, DVec3::Z, arc);

    let placed = facing_outward(Shape::from(solid), &|| format!("node {id} ({label})'s torus"))?;
    let placed = if offset == DVec3::ZERO {
        placed
    } else {
        placed.translated(offset)
    };
    BuiltShape::primitive(placed, node.tag.as_deref())
    })
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn lower_extrude(
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    profile: &[parcad_core::section::SectionEntry],
    holes: &[Vec<parcad_core::section::SectionEntry>],
    height: &f64,
    draft: &f64,
) -> Result<BuiltShape> {
    Ok({
    breadcrumb(&format!(
        "extrude node {id} ({label}) of a {}-entry outline with {} hole(s), {height} mm thick, {draft}° draft",
        profile.len(),
        holes.len()
    ));
    if !height.is_finite() || *height <= 0.0 {
        bail!("node {id} ({label}) extrudes by {height}, which is not a thickness");
    }
    // The graph owns the rules, including how much draft this outline
    // can carry, so the refusal is decided before the kernel builds.
    let (section, _, top, hole_sections) =
        parcad_core::extrude_holes::validate_extrude_holes(profile, holes, *height, *draft)
            .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;

    // The outline is drawn at z = -height/2 and swept up, which centres
    // the solid on the origin like every other primitive.
    let base = -height / 2.0;
    if !hole_sections.is_empty() {
        let (outer_wire, outer_fitted) =
            section_wire_fitted(&section, |[x, y]| DVec3::new(x, y, base), "extrude profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
        checked_face(&section, &outer_wire, &outer_fitted, "extrude profile")
            .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
        let mut hole_wires = Vec::with_capacity(hole_sections.len());
        for (index, hole_section) in hole_sections.iter().enumerate() {
            let what = format!("extrude hole {}", index + 1);
            let (wire, fitted) =
                section_wire_fitted(hole_section, |[x, y]| DVec3::new(x, y, base), &what)
                    .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            checked_face(hole_section, &wire, &fitted, &what)
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            hole_wires.push(wire);
        }
        let hole_refs: Vec<&Wire> = hole_wires.iter().collect();
        let holed_face = Face::from_wire_with_holes(&outer_wire, &hole_refs, base)
            .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
        if let Err(report) = Shape::from(holed_face.clone()).check_validity(true) {
            bail!(
                "node {id} ({label}): the planar region with holes failed validity check: {}",
                report.lines().take(3).collect::<Vec<_>>().join("; ")
            );
        }
        let solid = holed_face.extrude(DVec3::Z * *height);
        let placed = facing_outward(Shape::from(solid), &|| format!("node {id} ({label})'s extrusion"))?;
        let placed = if offset == DVec3::ZERO { placed } else { placed.translated(offset) };
        return Ok(BuiltShape::primitive(placed, node.tag.as_deref()));
    }
    let solid = match top {
        None if section.is_polygon() => {
            let (wire, fitted) = section_wire_fitted(&section, |[x, y]| DVec3::new(x, y, base), "extrude profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            checked_face(&section, &wire, &fitted, "extrude profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?
                .extrude(DVec3::Z * *height)
        }
        // A curved outline is swept as a ruled loft between the
        // section at its two heights rather than by MakePrism. The
        // solid is the same; its side faces are B-spline surfaces
        // instead of Geom_SurfaceOfLinearExtrusion, which the
        // kernel's volume integral misreads by up to 3 % on a fitted
        // curve (docs/GOTCHAS.md, "The volume integral misreads a wavy
        // B-spline wall") — and that integral is what the mesh
        // backstop checks every mesh against.
        None => {
            let (bottom, fitted) = section_wire_fitted(&section, |[x, y]| DVec3::new(x, y, base), "extrude profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            checked_face(&section, &bottom, &fitted, "extrude profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            let top = section_wire(&section, |[x, y]| DVec3::new(x, y, base + height), "extrude profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            let swept = Shape::loft_through(&[LoftProfile::Wire(&bottom), LoftProfile::Wire(&top)], true)
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            let swept = facing_outward(swept.single_solid().unwrap_or(swept), &|| format!("node {id} ({label})'s extrusion"))?;
            let placed = if offset == DVec3::ZERO { swept } else { swept.translated(offset) };
            return Ok(BuiltShape::primitive(placed, node.tag.as_deref()));
        }
        // A drafted prism is a loft between the outline and its inset
        // copy. `BRepOffsetAPI_DraftAngle` is not bound, and it would be
        // the wrong tool anyway: it modifies faces of a finished solid,
        // while this builds the tapered walls directly. The graph only
        // lets a convex polygon carry a draft.
        Some(top) => {
            let ring = |points: &[[f64; 2]], z: f64| {
                let points: Vec<DVec3> = points
                    .iter()
                    .map(|[x, y]| DVec3::new(*x, *y, z))
                    .collect();
                let edges: Vec<Edge> = points
                    .iter()
                    .enumerate()
                    .filter_map(|(i, a)| {
                        let b = points[(i + 1) % points.len()];
                        // Skip a repeated point: OCCT refuses a zero-length
                        // edge, and the polygon is unchanged without it.
                        (a.distance(b) > 1e-9).then(|| Edge::segment(*a, b))
                    })
                    .collect();
                Wire::from_edges(&edges)
            };
            let outline = section.polygon.as_deref().unwrap_or_default();
            Solid::loft([&ring(outline, base), &ring(&top, base + height)])
        }
    };

    let placed = facing_outward(Shape::from(solid), &|| format!("node {id} ({label})'s extrusion"))?;
    let placed = if offset == DVec3::ZERO {
        placed
    } else {
        placed.translated(offset)
    };

    BuiltShape::primitive(placed, node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_loft(node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, sections: &[parcad_core::graph::LoftSection], smooth: &bool, wall: &Option<parcad_core::graph::LoftWall>) -> Result<BuiltShape> {
    Ok({
    breadcrumb(&format!(
        "loft node {id} ({label}) through {} sections",
        sections.len()
    ));
    let resolved = Op::validate_loft(sections, *smooth)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    if let Some(wall) = wall {
        Op::validate_loft_wall(sections, &resolved, wall)
            .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    }
    let fits = crate::skinned::fit_sections(sections, &resolved);
    let mut unproven = Op::loft_walls_unproven(sections, &resolved, *smooth);
    let (shape, built_extent) = match fits {
        Some(fits) => {
            let skinned = crate::skinned::build(&fits, *smooth, wall.as_ref(), &format!("node {id} ({label})"))?;
            record(Measured {
                deviation_mm: Some(skinned.deviation_mm),
                loft_wall_mm: skinned.wall.map(|w| [w.min_mm, w.max_mm]),
                facet_sag_mm: skinned.facet_sag_mm,
                ..Measured::default()
            });
            unproven = skinned.unsettled;
            (skinned.shape, Some(skinned.sections_extent))
        }
        None => {
            let mut wires: Vec<Option<Wire>> = Vec::with_capacity(sections.len());
            for (i, (section, outline)) in sections.iter().zip(&resolved).enumerate() {
                wires.push(match outline {
                    Some(outline) => {
                        let z = section.z;
                        let (wire, fitted) = section_wire_fitted(outline, |[x, y]| DVec3::new(x, y, z), "loft section")
                            .map_err(|e| anyhow::anyhow!("node {id} ({label}) section {i}: {e}"))?;
                        checked_face(outline, &wire, &fitted, "loft section")
                            .map_err(|e| anyhow::anyhow!("node {id} ({label}) section {i}: {e}"))?;
                        Some(wire)
                    }
                    None => None,
                });
            }
            let plain = resolved.iter().all(|s| s.as_ref().is_some_and(Section::is_polygon));
            let profiles: Vec<LoftProfile> = sections
                .iter()
                .zip(&wires)
                .map(|(section, wire)| match (wire, section.point) {
                    (Some(wire), _) => LoftProfile::Wire(wire),
                    (None, Some([x, y])) => LoftProfile::Point(DVec3::new(x, y, section.z)),
                    (None, None) => unreachable!("validate_loft gives every section an outline or a point"),
                })
                .collect();
            let lofted = if plain {
                Shape::from(Solid::loft_sections(wires.iter().flatten(), !*smooth))
            } else {
                let lofted = Shape::loft_through(&profiles, !*smooth)
                    .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
                lofted.single_solid().unwrap_or(lofted)
            };
            // A skinned loft states its outward side and checks it; this one is classified.
            let lofted = facing_outward(lofted, &|| format!("node {id} ({label})'s loft"))?;
            if !*smooth && sections.len() > 2 {
                match Shape::loft_through(&profiles, false) {
                    Ok(rounded) => {
                        let sag = facet_sag_between(&lofted, &rounded);
                        breadcrumb(&format!(
                            "node {id} ({label}): the ruled loft lies up to {sag:.4} mm from the smooth one through its sections"
                        ));
                        record(Measured { facet_sag_mm: Some(sag), ..Measured::default() });
                    }
                    Err(e) => breadcrumb(&format!(
                        "node {id} ({label}): no smooth loft through its sections to measure the facets against ({e})"
                    )),
                }
            } else if !*smooth {
                record(Measured { facet_sag_mm: Some(0.0), ..Measured::default() });
            }
            // A fitted section's curve can reach past its points between
            // two of them, where a smooth curve has its extreme; the
            // curve as built is the section.
            let built_extent = resolved.iter().flatten().any(Section::has_fit).then(|| {
                let boxes = wires.iter().flatten().filter_map(|w| w.to_shape().bounds_optimal());
                let points = sections.iter().filter_map(|s| s.point).map(|[x, y]| (DVec3::new(x, y, 0.0), DVec3::new(x, y, 0.0)));
                boxes.chain(points).fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), (a, b)| {
                    ([lo[0].min(a.x), lo[1].min(a.y)], [hi[0].max(b.x), hi[1].max(b.y)])
                })
            });
            (lofted, built_extent)
        }
    };

    // A loft stays inside its sections' bounding box: ruled walls
    // cannot leave it, and a smooth fit through three or more sections
    // can, in principle, bulge past it — so it is measured on the shape
    // in hand rather than assumed, the same bargain as offset's slip
    // check. A fitted section is the curve fitted through its points.
    let (xy_lo, xy_hi) = built_extent.unwrap_or_else(|| loft_extent(sections, &resolved));
    let lo = DVec3::new(xy_lo[0], xy_lo[1], sections[0].z);
    let hi = DVec3::new(xy_hi[0], xy_hi[1], sections[sections.len() - 1].z);
    // Exact bounds: a mesh at the report's deflection is millions of
    // triangles on a fine smooth loft, and was most of its build.
    // Proven inside first: the measurement is an optimisation over every band of the skin.
    if !shape.proven_within(lo - SLIP_TOLERANCE_MM, hi + SLIP_TOLERANCE_MM) {
        let after = shape.bounds_optimal().unwrap_or_else(|| bbox(&shape));
        let bulge = (lo - after.0).max(after.1 - hi).max_element().max(0.0);
        if bulge > SLIP_TOLERANCE_MM {
            let surface = if *smooth { "smooth surface" } else { "wall" };
            let fix = if *smooth { parcad_core::loft_advice::bulging_loft_fix(sections, &resolved) } else { "Add an intermediate section where it bulges".to_string() };
            bail!("node {id} ({label}) lofts a {surface} that bulges {bulge:.2} mm outside its sections' own extent. {fix}");
        }
    }

    // Ruled walls between polygons were proven apart by the graph, and
    // skins on their poles; anything else is measured on the solid.
    if unproven {
        if let Some(crossing) = self_crossing(&shape, None) {
            bail!(
                "node {id} ({label}) lofts through {} sections, and {crossing}. Walls join each section's edges to the next section's in order, so two sections turned or shaped too differently make the walls between them pass through each other. Start each outline at the edge that sits above the previous section's first edge, or add sections between them that change less at a time{}",
                sections.len(),
                if *smooth { "; a smooth surface can also swing through itself between sections, which ruled walls cannot" } else { "" }
            );
        }
    }

    let placed = if offset == DVec3::ZERO {
        shape
    } else {
        shape.translated(offset)
    };
    BuiltShape::primitive(placed, node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_sweep(node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, profile: &[parcad_core::section::SectionEntry], circle: &f64, path: &[V3], bend: &f64, helix: &Option<parcad_core::graph::Helix>, spline: &[V3], taper: &f64) -> Result<BuiltShape> {
    Ok({
    breadcrumb(&format!(
        "sweep node {id} ({label}) of a {} along {}, taper {taper}",
        if profile.is_empty() {
            format!("round section of radius {circle}")
        } else {
            format!("{}-entry profile", profile.len())
        },
        match helix {
            Some(h) => format!(
                "a helix of radius {} to {}, pitch {}, {} turns",
                h.radius,
                h.end_radius(),
                h.pitch,
                h.turns
            ),
            None if !spline.is_empty() => format!("a spline through {} points", spline.len()),
            None => format!("{} path points", path.len()),
        }
    ));
    // One resolver, shared with the bounds: what it refuses here, the
    // graph refuses with the same words.
    let (section, spine) =
        Op::validate_sweep(profile, *circle, path, *bend, helix.as_ref(), spline, *taper)
            .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;

    let (spine_wire, start, tangent, envelope) = sweep_spine_wire(&spine, path, id, label)?;
    let (u_axis, v_axis) = profile_axes(tangent, matches!(spine, SweepSpine::Helix(_)));
    let section_wire = match &section {
        SweepSection::Outline(outline) => {
            let (wire, fitted) = section_wire_fitted(outline, |[x, y]| start + u_axis * x + v_axis * y, "sweep profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            checked_face(outline, &wire, &fitted, "sweep profile")
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
            wire
        }
        SweepSection::Circle(r) => Wire::from_edges([&Edge::circle(start, tangent, *r)]),
    };

    let frame = match &spine {
        SweepSpine::Path(_) | SweepSpine::Spline(_) => SweepFrame::CorrectedFrenet,
        SweepSpine::Helix(_) => SweepFrame::Frenet,
    };
    let swept = match (&spine, *taper == 1.0, &section) {
        // The original sweep, untouched: MakePipe's corrected Frenet
        // frame along runs and arcs.
        (SweepSpine::Path(_), true, SweepSection::Outline(_)) => {
            let face = Face::from_wire(&section_wire);
            Shape::sweep_profile_along(&face, &spine_wire)
        }
        _ => Shape::sweep_shell(&section_wire, &spine_wire, frame, *taper)
            .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?,
    };
    let swept = facing_outward(swept.single_solid().unwrap_or(swept), &|| format!("node {id} ({label})'s sweep"))?;

    // Same bargain as the loft above: the graph told the pipeline the
    // sweep stays within the section's reach of the spine, so measure
    // that on the result instead of assuming OCCT agreed.
    let reach = section.reach() * taper.max(1.0);
    let (lo, hi) = envelope;
    let after = bbox(&swept);
    let bulge = ((lo - DVec3::splat(reach)) - after.0)
        .max(after.1 - (hi + DVec3::splat(reach)))
        .max_element()
        .max(0.0);
    if bulge > SLIP_TOLERANCE_MM {
        bail!(
            "node {id} ({label}) swept a shape that reaches {bulge:.2} mm \
             outside the envelope its spine and section allow, so the \
             kernel's frame turned the section somewhere along the way. \
             Shorten the runs between bends or enlarge the bend radius, \
             and report this shape — it should not happen on a tangent \
             path"
        );
    }

    // A spine that comes back near itself can carry the section into
    // itself; see `spine_contact`. A helix was cleared by the graph.
    let tightest = match &spine {
        SweepSpine::Path(pieces) if pieces.iter().any(|p| matches!(p, SpinePiece::Bend { .. })) => *bend,
        SweepSpine::Path(_) => f64::INFINITY,
        SweepSpine::Spline(curve) => tightest_bend(curve).0,
        SweepSpine::Helix(_) => f64::INFINITY,
    };
    let approach = match &spine {
        SweepSpine::Helix(_) => Approach::Clear,
        _ => spine_approach(&spine, reach, tightest),
    };
    if approach != Approach::Clear {
        breadcrumb(&format!("sweep node {id} spine: {approach:?} at reach {reach:.3}"));
        if let Some(crossing) = self_crossing(&swept, None) {
            let why = match approach {
                Approach::Near { at: [a, b], along, gap } => format!(
                    "The path passes ({:.2}, {:.2}, {:.2}) and, {along:.1} mm further along, ({:.2}, {:.2}, {:.2}), only {gap:.2} mm away, while the section reaches {reach:.2} mm from the path, so the two stretches overlap. Keep those stretches at least {:.2} mm apart, or use a smaller section",
                    a[0] + offset.x, a[1] + offset.y, a[2] + offset.z,
                    b[0] + offset.x, b[1] + offset.y, b[2] + offset.z,
                    2.0 * reach
                ),
                _ => format!(
                    "The path bends to {tightest:.2} mm somewhere, inside the section's full {reach:.2} mm reach, so the section can fold into itself there or where the path comes back near itself. Enlarge the bends, spread the path apart, or use a smaller section"
                ),
            };
            bail!("node {id} ({label}) sweeps a section along its path, and {crossing}. {why}");
        }
    }

    let placed = if offset == DVec3::ZERO {
        swept
    } else {
        swept.translated(offset)
    };
    BuiltShape::primitive(placed, node.tag.as_deref())
    })
}

pub(in crate::backend) fn lower_thread(node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, diameter: &f64, pitch: &f64, from: &f64, to: &f64, hand: &Hand, shift: &f64, bottom: &ThreadEnd, top: &ThreadEnd) -> Result<BuiltShape> {
    Ok({
    let form = ThreadForm {
        diameter: *diameter,
        pitch: *pitch,
        shift: *shift,
        hand: *hand,
    };
    form.validate(*from, *to)
        .and_then(|()| form.validate_ends(*from, *to, *bottom, *top))
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    breadcrumb(&format!(
        "thread node {id} ({label}): diameter {diameter}, pitch {pitch}, z {from}..{to}, shift {shift}, ends {bottom:?} and {top:?}"
    ));
    let shape = build_thread(&form, *from, *to, *bottom, *top)
        .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;
    let placed = if offset == DVec3::ZERO {
        shape
    } else {
        shape.translated(offset)
    };
    BuiltShape::primitive(placed, node.tag.as_deref())
    })
}

