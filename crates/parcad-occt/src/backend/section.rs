use super::*;

pub(in crate::backend) fn v(p: V3) -> DVec3 {
    DVec3::new(p.x, p.y, p.z)
}

/// The wire of a resolved section, every corner, arc point and control point
/// placed by `place`, which must be affine for the curves to stay exact.
///
/// A fitted curve is built here by the kernel and measured before it is
/// used: its deviation from the points goes to [`record_fit`] for the
/// report, and a fit that cannot hold its tolerance is refused. An inset
/// section is its outline's wire stepped inward by [`inset_wire`].
pub(in crate::backend) fn section_wire(section: &Section, place: impl Fn([f64; 2]) -> DVec3, what: &str) -> Result<Wire> {
    Ok(section_wire_fitted(section, place, what)?.0)
}

/// Every fitted segment of a section, by index, as the exact curve the kernel
/// built for it, back in the section's own plane.
pub(in crate::backend) type FittedCurves = Vec<(usize, parcad_core::section::BSpline<2>)>;

/// [`section_wire`], and the curves its fits became, for [`checked_face`].
pub(in crate::backend) fn section_wire_fitted(section: &Section, place: impl Fn([f64; 2]) -> DVec3, what: &str) -> Result<(Wire, FittedCurves)> {
    let mut fitted: FittedCurves = Vec::new();
    let wire = if let Some(points) = &section.polygon {
        // A polygon is built exactly as it was before sections had curves, so
        // every straight-edged part keeps its geometry to the bit.
        let points: Vec<DVec3> = points.iter().map(|p| place(*p)).collect();
        let edges: Vec<Edge> = points
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                let b = points[(i + 1) % points.len()];
                // Skip a repeated point: OCCT refuses a zero-length edge, and
                // the polygon is unchanged without it.
                (a.distance(b) > 1e-9).then(|| Edge::segment(*a, b))
            })
            .collect();
        Wire::from_edges(&edges)
    } else {
        let edges = section
            .segments
            .iter()
            .enumerate()
            .map(|(index, segment)| match segment {
                Segment::Line { a, b } => Ok(Edge::segment(place(*a), place(*b))),
                Segment::Arc { a, mid, b, .. } => Ok(Edge::arc(place(*a), place(*mid), place(*b))),
                Segment::Curve(curve) => {
                    let poles: Vec<DVec3> = curve.poles.iter().map(|p| place(*p)).collect();
                    let (knots, mults) = curve.distinct_knots();
                    let edge = Edge::bspline(&poles, &knots, &mults, curve.degree).map_err(|e| anyhow::anyhow!(e))?;
                    match section.held.iter().find(|(i, _)| *i == index) {
                        Some((_, held)) => check_held(edge, held, &place, what),
                        None => Ok(edge),
                    }
                }
                Segment::Fit { points, tolerance, closed: true } => {
                    let (edge, curve) = closed_fit_edge(points, *tolerance, &place, what)?;
                    fitted.push((index, curve));
                    Ok(edge)
                }
                Segment::Fit { points, tolerance, closed } => {
                    let placed: Vec<DVec3> = points.iter().map(|p| place(*p)).collect();
                    let (edge, fit) = match Edge::fit(&placed, *tolerance, *closed) {
                        Ok(fitted) => fitted,
                        Err(e) => {
                            // The fitter gives up below the points' own scatter.
                            // Measure the tolerance that does hold, doubling
                            // up, so the refusal is a number to write in.
                            let holds = (1..=10)
                                .map(|k| tolerance * f64::powi(2.0, k))
                                .find(|t| Edge::fit(&placed, *t, *closed).is_ok());
                            let (at, turn) = sharpest_turn(points, *closed);
                            bail!(
                                "the {what}'s curve through {} points could not be fitted within {tolerance} mm: {e}. {}Raise the tolerance{}, or thin the points where they scatter",
                                points.len(),
                                if turn > 60.0 {
                                    format!("The points turn {turn:.0}° at point {at}, a corner no smooth curve can follow within a small tolerance: drop or smooth the points that fold there, or list that point as a corner [x, y] with a fit on either side. ")
                                } else {
                                    "A tolerance below the points' own scatter leaves nothing smooth to fit. ".to_string()
                                },
                                match holds {
                                    Some(t) => format!(" — {t:.3} mm is measured to hold"),
                                    None => String::new(),
                                }
                            );
                        }
                    };
                    if fit.deviation_mm > *tolerance {
                        bail!(
                            "the {what}'s curve fitted through {} points is {:.4} mm from them at worst, past the {tolerance} mm asked. Raise the tolerance to {:.3} mm, or thin the points where they scatter",
                            points.len(),
                            fit.deviation_mm,
                            (fit.deviation_mm * 1000.0).ceil() / 1000.0
                        );
                    }
                    // Between two of its points a fit is held to nothing, and
                    // a tolerance below the points' own scatter makes it
                    // interpolate and loop between them — loops far smaller
                    // than the validity check on the face resolves. Checked
                    // on the curve sampled eight times per span, back in the
                    // section's own plane.
                    let flat = in_section_plane(&fit.samples, &place);
                    if let Some((i, j)) = parcad_core::section::polyline_self_intersection(&flat, *closed) {
                        let per_span = 8;
                        bail!(
                            "the {what}'s curve fitted through {} points crosses itself between points {} and {}: holding {tolerance} mm needed {} poles for {} points, so the curve interpolates the points' scatter and loops between them. Raise the tolerance above the scatter, or thin the points there",
                            points.len(),
                            i / per_span,
                            j / per_span + 1,
                            fit.poles,
                            points.len()
                        );
                    }
                    let sampled_area = flat
                        .iter()
                        .zip(flat.iter().cycle().skip(1))
                        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
                        .sum::<f64>()
                        / 2.0;
                    note(&format!(
                        "fitted {} points to a degree {} curve of {} poles, {:.4} mm off at worst; the samples enclose {:.3} mm²",
                        points.len(),
                        fit.degree,
                        fit.poles,
                        fit.deviation_mm,
                        sampled_area
                    ));
                    record_fit(fit.deviation_mm);
                    if let Ok(curve) = parcad_core::section::BSpline::with_knots(
                        in_section_plane(&fit.curve_poles, &place),
                        fit.degree,
                        fit.curve_knots.clone(),
                    ) {
                        fitted.push((index, curve));
                    }
                    Ok(edge)
                }
            })
            .collect::<Result<Vec<Edge>>>()?;
        Wire::from_edges(&edges)
    };
    match section.inset {
        Some(distance) => Ok((inset_wire(&wire, distance, what, &place)?, fitted)),
        None => Ok((wire, fitted)),
    }
}

/// A closed `{ fit }` — a whole section — as the periodic cubic a skinned
/// loft fits its sections with (`skinned::fit_closed`): parameters that
/// follow the curve, knots that follow the parameters, the fewest spans that
/// hold, and no seam. Its deviation is measured again on the edge as built;
/// the curve comes back too, in the section's plane, for [`checked_face`].
pub(in crate::backend) fn closed_fit_edge(
    points: &[[f64; 2]],
    tolerance: f64,
    place: &impl Fn([f64; 2]) -> DVec3,
    what: &str,
) -> Result<(Edge, parcad_core::section::BSpline<2>)> {
    let fitted = match crate::skinned::fit_closed(points, tolerance)? {
        Ok(fitted) => fitted,
        Err((spans, why)) => {
            // Below the points' own scatter nothing holds. Measure the
            // tolerance that does, doubling up, so the refusal is a number to
            // write in.
            let closest = crate::skinned::closest_closed_fit(points);
            let holds = (1..=10)
                .map(|k| tolerance * f64::powi(2.0, k))
                .find(|t| closest.is_some_and(|off| off <= *t));
            let (at, turn) = sharpest_turn(points, true);
            bail!(
                "the {what}'s curve through {} points could not be fitted within {tolerance} mm: {why}{}. {}Raise the tolerance{}, or thin the points where they scatter",
                points.len(),
                if spans > 0 { format!(" on {spans} spans, the most {} points allow", points.len()) } else { String::new() },
                if turn > 60.0 {
                    format!("The points turn {turn:.0}° at point {at}, a corner no smooth curve can follow within a small tolerance: drop or smooth the points that fold there, or list that point as a corner [x, y] with a fit on either side. ")
                } else {
                    "A tolerance below the points' own scatter leaves nothing smooth to fit. ".to_string()
                },
                match holds {
                    Some(t) => format!(" — {t:.3} mm is measured to hold"),
                    None => String::new(),
                }
            );
        }
    };
    let curve = &fitted.curve;
    let poles: Vec<DVec3> = curve.poles.iter().map(|p| place(*p)).collect();
    let (knots, mults) = curve.distinct_knots();
    let edge = Edge::bspline(&poles, &knots, &mults, curve.degree).map_err(|e| anyhow::anyhow!(e))?;
    let placed: Vec<DVec3> = points.iter().map(|p| place(*p)).collect();
    let deviation = edge.deviation_from(&placed).map_err(|e| anyhow::anyhow!(e))?.max(fitted.deviation_mm);
    if deviation > tolerance {
        bail!(
            "the {what}'s curve fitted through {} points is {deviation:.4} mm from them at worst, past the {tolerance} mm asked. Raise the tolerance to {:.3} mm, or thin the points where they scatter",
            points.len(),
            (deviation * 1000.0).ceil() / 1000.0
        );
    }
    let flat = &fitted.samples;
    let sampled_area = flat
        .iter()
        .zip(flat.iter().cycle().skip(1))
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        / 2.0;
    note(&format!(
        "fitted {} points to a closed periodic cubic of {} poles on {} spans, {deviation:.4} mm off at worst; the samples enclose {sampled_area:.3} mm²",
        points.len(),
        curve.poles.len(),
        curve.poles.len() - 3,
    ));
    record_fit(deviation);
    Ok((edge, fitted.curve))
}

/// Measure a curve drawn from a function against points of that function it
/// was not built through, and refuse when the built curve is further from
/// them than the bound the script stated — a stated bound the kernel's own
/// curve contradicts is not one to report.
pub(in crate::backend) fn check_held(edge: Edge, held: &parcad_core::section::Held, place: &impl Fn([f64; 2]) -> DVec3, what: &str) -> Result<Edge> {
    // Room for the projection and the rounding of poles computed in the
    // script, far below any bound worth stating.
    const SLACK_MM: f64 = 1e-6;
    let check: Vec<DVec3> = held.check.iter().map(|p| place(*p)).collect();
    let deviation = edge.deviation_from(&check).map_err(|e| anyhow::anyhow!(e))?;
    if deviation > held.within + SLACK_MM {
        bail!(
            "the {what}'s curve drawn from a function is {deviation:.3e} mm from the function at one of its {} check points, past the {:.3e} mm the script stated ({}). The poles, knots or check points in the graph do not describe one curve: rebuild the graph from the script, or report the function that did this",
            check.len(),
            held.within,
            if held.certified { "certified" } else { "estimated" }
        );
    }
    note(&format!(
        "a curve drawn from a function measures {deviation:.2e} mm from {} of its points; the script states {:.2e} mm, {}",
        check.len(),
        held.within,
        if held.certified { "certified" } else { "estimated" }
    ));
    record_fit(deviation);
    Ok(edge)
}

/// The sharpest turn a chain of points makes, in degrees, and the point it
/// turns at: the corner that bounds how tightly a smooth curve can be held
/// to the chain.
pub(in crate::backend) fn sharpest_turn(points: &[[f64; 2]], closed: bool) -> (usize, f64) {
    let n = points.len();
    let range = if closed { 0..n } else { 1..n.saturating_sub(1) };
    let mut worst = (0, 0.0f64);
    for i in range {
        let (p, q, r) = (points[(i + n - 1) % n], points[i], points[(i + 1) % n]);
        let a = (q[1] - p[1]).atan2(q[0] - p[0]);
        let b = (r[1] - q[1]).atan2(r[0] - q[0]);
        let turn = ((b - a + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI).abs().to_degrees();
        if turn > worst.1 {
            worst = (i, turn);
        }
    }
    worst
}

/// Points of a section's plane back in the section's own coordinates, given
/// the affine `place` that put them there: the two axis images are read off
/// `place` and each point is resolved against them.
pub(in crate::backend) fn in_section_plane(points: &[DVec3], place: &impl Fn([f64; 2]) -> DVec3) -> Vec<[f64; 2]> {
    let origin = place([0.0, 0.0]);
    let u = place([1.0, 0.0]) - origin;
    let v = place([0.0, 1.0]) - origin;
    let (uu, uv, vv) = (u.dot(u), u.dot(v), v.dot(v));
    let det = uu * vv - uv * uv;
    points
        .iter()
        .map(|p| {
            let d = *p - origin;
            let (du, dv) = (d.dot(u), d.dot(v));
            [(du * vv - dv * uv) / det, (dv * uu - du * uv) / det]
        })
        .collect()
}

/// Why an inset was refused, sorted by what a smaller distance would do
/// about it: that decides whether the refusal may name one.
pub(in crate::backend) enum InsetRefusal {
    /// The outline is too narrow for the distance somewhere — nothing left,
    /// several loops, a wall thinner than asked — so a smaller distance fits,
    /// and the one measured to is worth naming.
    TooNarrow(String),
    /// The offset builder gave up. A smaller distance may build, and is
    /// named when one does, but the outline's width is not the question.
    NotBuilt,
    /// The kernel's answer is wrong where the outline gives it no reason to
    /// be. A smaller distance that happens to measure clean says nothing
    /// about this outline, so none is looked for.
    Defect(String),
}

/// An outline stepped inward by `distance`, refused unless the kernel's
/// answer measures as one loop lying that far inside it.
///
/// `BRepOffsetAPI_MakeOffset` is trusted the way `offset_surface` is, which
/// is not at all: `offset_slip` exists because that builder returns a valid
/// shape with a body missing, and this one is assumed to have wires it fails
/// on quietly. So every inset is measured — the distance from points along
/// it back to the outline, and that its area shrank — and a fold, a dropped
/// stretch or a loop that ran the wrong way is a refusal rather than a wall
/// that is wrong. The one distance allowed to exceed the asked one is a
/// valley's: where the outline turns inward the two offsets meet past it,
/// which is the corner the wall thickens into, and `Wire::inset` holds that
/// to `distance / cos(turn / 2)` from the corner. Where the outline is too
/// narrow for the distance, the refusal names the largest distance measured
/// to build; where the kernel is wrong, it says so and where.
pub(in crate::backend) fn inset_wire(outline: &Wire, distance: f64, what: &str, place: &impl Fn([f64; 2]) -> DVec3) -> Result<Wire> {
    use opencascade::curve::InsetOutcome;
    let (way, by, step) = if distance < 0.0 { ("outward", -distance, "outset") } else { ("inward", distance, "inset") };
    let room = if distance < 0.0 {
        "A hollow or a valley narrower than twice the step closes up, so widen the outline there or step it less"
    } else {
        "A wall thicker than the narrowest lobe or valley of the outline is half that lobe's width, so widen the outline there or thin the wall"
    };
    note(&format!("stepping the {what} {way} by {by} mm"));
    let in_section = |p: DVec3| -> String {
        let [x, y] = in_section_plane(&[p], place)[0];
        format!("({x:.2}, {y:.2})")
    };
    let attempt = |d: f64| -> Result<Wire, InsetRefusal> {
        let (wire, report) = match outline.inset(d, SLIP_TOLERANCE_MM).map_err(InsetRefusal::Defect)? {
            InsetOutcome::Built(wire, report) => (wire, report),
            InsetOutcome::NothingLeft => {
                return Err(InsetRefusal::TooNarrow(format!("nothing is left {} mm {} the outline", d.abs(), if distance < 0.0 { "outside" } else { "inside" })));
            }
            InsetOutcome::Split { loops } => {
                return Err(InsetRefusal::TooNarrow(format!(
                    "stepping {way} by {} mm splits the outline into {loops} loops", d.abs()
                )));
            }
            InsetOutcome::NotBuilt => return Err(InsetRefusal::NotBuilt),
        };
        note(&format!(
            "{step} of {} mm: {} poles, {:.4} mm short at {}, {:.4} mm over at {}, valley to {:.3} mm at {}, {:.2} of {:.2} mm²",
            d.abs(),
            report.poles,
            report.short_mm,
            in_section(report.short_at),
            report.excess_mm,
            in_section(report.excess_at),
            report.valley_mm,
            in_section(report.valley_at),
            report.area_mm2,
            report.outline_area_mm2
        ));
        if report.short_mm > SLIP_TOLERANCE_MM {
            return Err(InsetRefusal::TooNarrow(format!(
                "the {step} comes within {:.3} mm of the outline at {}, where the wall was to be {} mm",
                d.abs() - report.short_mm,
                in_section(report.short_at),
                d.abs()
            )));
        }
        if report.excess_mm > SLIP_TOLERANCE_MM {
            return Err(InsetRefusal::Defect(format!(
                "the kernel's {step} lies {:.3} mm from the outline at {}, {:.3} mm beyond the {} mm asked, and the outline has no {way} corner there to explain it",
                d.abs() + report.excess_mm,
                in_section(report.excess_at),
                report.excess_mm,
                d.abs()
            )));
        }
        if report.dropped_mm > SLIP_TOLERANCE_MM {
            return Err(InsetRefusal::TooNarrow(format!(
                "a neck of the outline closes and leaves a second loop behind it, at {}",
                in_section(report.dropped_at)
            )));
        }
        if (report.area_mm2 >= report.outline_area_mm2) != (distance < 0.0) {
            return Err(InsetRefusal::Defect(format!(
                "the kernel took the outline from {:.2} to {:.2} mm², the wrong way for a step {way}",
                report.outline_area_mm2, report.area_mm2
            )));
        }
        Ok(wire)
    };
    // The largest distance measured to build, by bisection, so a refusal can
    // name a number the author can write in rather than a fact about the
    // kernel. Only a distance that built is ever named.
    let builds_up_to = || -> Option<f64> {
        let (mut lo, mut hi) = (0.0, distance);
        for _ in 0..8 {
            let mid = (lo + hi) / 2.0;
            match attempt(mid) {
                Ok(_) => lo = mid,
                Err(InsetRefusal::TooNarrow(why) | InsetRefusal::Defect(why)) => {
                    note(&format!("{step} of {:.4} mm refused: {why}", mid.abs()));
                    hi = mid;
                }
                Err(InsetRefusal::NotBuilt) => {
                    note(&format!("{step} of {:.4} mm refused: the offset builder could not step the outline {way}", mid.abs()));
                    hi = mid;
                }
            }
        }
        (lo != 0.0).then_some(lo.abs())
    };
    match attempt(distance) {
        Ok(wire) => {
            let describe = |w: &Wire| -> String {
                let edges: Vec<Edge> = w.to_shape().edges().collect();
                match (edges.first(), edges.last()) {
                    (Some(a), Some(b)) => format!(
                        "{} edges, from {:.3} to {:.3}",
                        edges.len(),
                        a.start_point(),
                        b.end_point()
                    ),
                    _ => "no edges".to_string(),
                }
            };
            note(&format!("outline {}; {step} {}", describe(outline), describe(&wire)));
            Ok(wire)
        }
        Err(InsetRefusal::TooNarrow(reason)) => {
            note(&format!("{step} of {by} mm refused: {reason}"));
            let most = match builds_up_to() {
                Some(most) => format!("the most this outline takes is about {most:.2} mm"),
                None => format!("no smaller {step} built either"),
            };
            bail!(
                "the {what} cannot be stepped {way} by {by} mm: {reason}; {most}. {room}"
            )
        }
        Err(InsetRefusal::NotBuilt) => {
            note(&format!("{step} of {by} mm refused: the offset builder could not step the outline {way}"));
            let smaller = match builds_up_to() {
                Some(most) => format!("it builds up to about {most:.2} mm"),
                None => "nor at any smaller distance".to_string(),
            };
            bail!(
                "the {what} cannot be stepped {way} by {by} mm: the kernel's offset builder could not step this outline {way}, {smaller}. This is a limit of the kernel on this outline rather than of the outline's width; simplifying the outline where its pieces meet (one curve in place of two that join tangent) is the one change known to help"
            )
        }
        Err(InsetRefusal::Defect(reason)) => {
            note(&format!("{step} of {by} mm refused: {reason}"));
            bail!(
                "the {what} cannot be stepped {way} by {by} mm: {reason}. This is the kernel's {step} being wrong rather than the outline being too narrow, so no smaller distance is offered; simplifying the outline near that point (one curve in place of two that join tangent) is the one change known to help"
            )
        }
    }
}

/// The outline under a seam's line, stepped back from it by the gap.
pub(in crate::backend) fn stepped_seam_wire(stepped: &parcad_core::seam::SteppedBack, place: impl Fn([f64; 2]) -> DVec3) -> Result<Wire> {
    let close = near_seam_wire(stepped, &place).and_then(|wire| {
        checked_face(&stepped.near, &wire, &Vec::new(), "seam")?;
        Ok(wire)
    });
    close.or_else(|why| {
        note(&format!("the seam's gap close round the line: {why:#}; stepping the whole outline"));
        let (wire, fitted) = section_wire_fitted(&stepped.whole, &place, "seam")?;
        checked_face(&stepped.whole, &wire, &fitted, "seam")?;
        Ok(wire)
    })
}

/// The line's own part of the inset made close round it, closed round the
/// whole part with straight walls.
fn near_seam_wire(stepped: &parcad_core::seam::SteppedBack, place: &impl Fn([f64; 2]) -> DVec3) -> Result<Wire> {
    const WRITTEN_OUT_MM: f64 = 1e-5;
    let near = section_wire(&stepped.near, place, "seam")?;
    let mut edges: Vec<(Edge, [bool; 2], [[f64; 2]; 2])> = near
        .edges()
        .map(|edge| {
            let ends = in_section_plane(&[edge.start_point(), edge.end_point()], place);
            let ends = [ends[0], ends[1]];
            (edge, ends.map(|p| stepped.walls.hold(p)), ends)
        })
        .collect();
    let is_wall = |on_wall: [bool; 2]| on_wall == [true, true];
    let after_the_walls = (0..edges.len()).find(|&i| !is_wall(edges[i].1) && is_wall(edges[(i + edges.len() - 1) % edges.len()].1));
    edges.rotate_left(after_the_walls.unwrap_or(0));
    edges.retain(|(_, on_wall, _)| !is_wall(*on_wall));
    // Left is a straight run in from one wall, the line, and a straight run out to the other.
    let run = |edge: Option<&(Edge, [bool; 2], [[f64; 2]; 2])>| match edge {
        Some((_, [true, false], [wall, free])) | Some((_, [false, true], [free, wall])) => Some((*wall, *free)),
        _ => None,
    };
    let (true, Some((wall, start)), Some((_, end))) = (edges.len() > 2, run(edges.first()), run(edges.last())) else {
        bail!("the seam's line, stepped back by its gap, does not run from one side of the part to the other");
    };
    let mut far = stepped.far;
    if (wall[1] > 0.0) == (far[0][1] > 0.0) {
        far.reverse();
    }
    let line = 1..edges.len() - 1;
    // The line's edges go first: each keeps the vertex it shares with the next, and the straight walls take theirs.
    let mut closed = edges[line]
        .iter()
        .map(|(edge, ..)| edge.written_out(WRITTEN_OUT_MM))
        .collect::<Result<Vec<Edge>, String>>()
        .map_err(|e| anyhow::anyhow!(e))?;
    closed.push(Edge::segment(place(end), place(far[0])));
    closed.extend(far.windows(2).map(|w| Edge::segment(place(w[0]), place(w[1]))));
    closed.push(Edge::segment(place(far[3]), place(start)));
    Ok(Wire::from_edges(&closed))
}

/// The planar face a section wire bounds, checked by `BRepCheck` unless the
/// section is a convex polygon, which cannot touch itself.
///
/// The graph refuses a line, arc or curve that runs into another by name. A
/// fitted curve is the kernel's, so it is searched here, exactly, as the
/// curve `fitted` holds; `BRepCheck` passes some crossings
/// (docs/SECTION_CHECKS.md) and stays behind as the backstop.
pub(in crate::backend) fn checked_face(section: &Section, wire: &Wire, fitted: &FittedCurves, what: &str) -> Result<Face> {
    let face = Face::from_wire(wire);
    // The face builder hands back a null shape for a wire that does not
    // close, and the validity check below aborts the worker on one.
    if Shape::from(face.clone()).faces().next().is_none() {
        bail!(
            "the {what} does not close into one face: its edges do not meet end to end. Every curve or arc must start where the last one ended, and the last must end on the first corner"
        );
    }
    if section.polygon.as_deref().is_some_and(parcad_core::section::polygon_is_convex) {
        return Ok(face);
    }
    const FIT_FIX: &str = "A fitted curve can cross itself where its points are simple: dense points round a tight fold overshoot. Raise the tolerance so the curve follows them less closely, or thin the points at the fold";
    if section.inset.is_none() && !fitted.is_empty() {
        if let Some(crossing) = parcad_core::section_crossing::fitted_crossing(&section.segments, fitted) {
            bail!(
                "the {what} touches or crosses itself — an arc or curve runs into another edge — so it bounds no single region. Exactly, {crossing}. {FIT_FIX}"
            );
        }
    }
    if let Err(report) = Shape::from(face.clone()).check_validity(true) {
        let fix = if section.has_fit() {
            FIT_FIX
        } else {
            "Move the through point, radius or control points so the outline passes each place once"
        };
        bail!(
            "the {what} touches or crosses itself — an arc or curve runs into another edge — so it bounds no single region. {}{fix}. The kernel's check said: {}",
            locate_crossing(section).unwrap_or_default(),
            report.lines().take(3).collect::<Vec<_>>().join("; ")
        );
    }
    Ok(face)
}

/// The kernel's own verdict on a resolved section — its wire and checked face
/// in the XY plane — with none of the graph's checks in front of it. How the
/// section corpus asks whether the kernel would take what the core refused.
pub fn section_face_verdict(section: &Section) -> Result<()> {
    let (wire, fitted) = section_wire_fitted(section, |[x, y]| DVec3::new(x, y, 0.0), "extrude profile")?;
    checked_face(section, &wire, &fitted, "extrude profile")?;
    Ok(())
}

/// Where a section the validity check refused meets itself, found on the
/// curves as built — a fitted curve refitted and sampled, the rest sampled
/// from the core's — as a sentence for the refusal, or `None` when sampling
/// finds nothing the check did.
pub(in crate::backend) fn locate_crossing(section: &Section) -> Option<String> {
    let mut chain: Vec<[f64; 2]> = Vec::new();
    let mut owners: Vec<usize> = Vec::new();
    for (i, segment) in section.segments.iter().enumerate() {
        let points = match segment {
            Segment::Fit { points, tolerance, closed: true } => {
                let mut samples = crate::skinned::fit_closed(points, *tolerance).ok()?.ok()?.samples;
                samples.push(samples[0]);
                samples
            }
            Segment::Fit { points, tolerance, closed } => {
                let placed: Vec<DVec3> = points.iter().map(|p| DVec3::new(p[0], p[1], 0.0)).collect();
                let (_, fit) = Edge::fit(&placed, *tolerance, *closed).ok()?;
                fit.samples.iter().map(|p| [p.x, p.y]).collect()
            }
            other => parcad_core::section_crossing::sample_segment(other, 32),
        };
        // Each piece's last point is the next one's first.
        let kept = points.len().saturating_sub(1);
        chain.extend_from_slice(&points[..kept]);
        owners.extend(std::iter::repeat_n(i, kept));
    }
    let (a, b) = parcad_core::section::polyline_self_intersection(&chain, true)?;
    let describe = |i: usize| match &section.segments[owners[i]] {
        Segment::Line { a, b } => format!("the straight edge from [{}, {}] to [{}, {}]", a[0], a[1], b[0], b[1]),
        Segment::Arc { a, b, .. } => format!("the arc from [{}, {}] to [{}, {}]", a[0], a[1], b[0], b[1]),
        Segment::Curve(c) => {
            let (s, e) = (c.poles[0], c.poles[c.poles.len() - 1]);
            format!("the curve from [{}, {}] to [{}, {}]", s[0], s[1], e[0], e[1])
        }
        Segment::Fit { points, .. } => format!("the curve fitted through {} points from [{}, {}]", points.len(), points[0][0], points[0][1]),
    };
    let n = chain.len();
    let (p, r) = (chain[a], [chain[(a + 1) % n][0] - chain[a][0], chain[(a + 1) % n][1] - chain[a][1]]);
    let (q, d) = (chain[b], [chain[(b + 1) % n][0] - chain[b][0], chain[(b + 1) % n][1] - chain[b][1]]);
    let denom = r[0] * d[1] - r[1] * d[0];
    // Where the two sampled pieces cross; where they only touch end on, the end.
    let near = if denom.abs() > 1e-12 {
        let t = (((q[0] - p[0]) * d[1] - (q[1] - p[1]) * d[0]) / denom).clamp(0.0, 1.0);
        [p[0] + r[0] * t, p[1] + r[1] * t]
    } else {
        q
    };
    let what = if owners[a] == owners[b] {
        format!("{} crosses itself", describe(a))
    } else {
        format!("{} runs into {}", describe(a), describe(b))
    };
    Some(format!("Sampled, {what} near [{:.4}, {:.4}]. ", near[0], near[1]))
}

/// How far apart two lofts through the same sections lie: the furthest a
/// point of either's faces is from the other's boundary.
pub(in crate::backend) fn facet_sag_between(ruled: &Shape, smooth: &Shape) -> f64 {
    let mut worst: f64 = 0.0;
    for (from, to) in [(ruled, smooth), (smooth, ruled)] {
        for distance in boundary_distances(&from.face_grid(FACET_GRID), to).into_iter().flatten() {
            worst = worst.max(distance);
        }
    }
    worst
}

/// How far each of `points` is from `to`'s boundary, in order. A query reads
/// only its own point, so the points are asked in runs side by side, each
/// thread with a lookup of its own.
pub(in crate::backend) fn boundary_distances(points: &[DVec3], to: &Shape) -> Vec<Option<f64>> {
    // A finished shape is only read here, and OCCT reads one from many threads: docs/DEV_GOTCHAS.md, "A sweep reads one shape from every core".
    struct Read<'a>(&'a Shape);
    unsafe impl Sync for Read<'_> {}
    impl Read<'_> {
        fn lookup(&self) -> opencascade::primitives::NearestBoundary {
            self.0.nearest_boundary()
        }
    }
    let to = Read(to);
    let runs: Vec<&[DVec3]> = points.chunks(FACET_RUN).collect();
    parcad_core::par::map_with(
        &runs,
        || to.lookup(),
        |nearest, run| run.iter().map(|&p| nearest.nearest_within(p, f64::INFINITY).map(|hit| hit.distance)).collect::<Vec<_>>(),
    )
    .into_iter()
    .flatten()
    .collect()
}

/// Points of a facet sag measured on one thread before it takes the next run.
pub(in crate::backend) const FACET_RUN: usize = 32;

/// Points a side each face of a loft is sampled at for its facet sag.
pub(in crate::backend) const FACET_GRID: usize = 6;

