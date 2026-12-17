//! Lowering the intent graph onto OCCT.
//!
//! The [`Doc`](parcad_core::graph::Doc) says what a part is; this file says how
//! OCCT builds it. A `blend` on a union is "do the boolean, then fillet the
//! edges the boolean created" — mechanism, not intent, which is the whole
//! reason the graph does not mention it.
//!
//! This code runs only inside the worker process. It is allowed to die.

use anyhow::{bail, Result};
use opencascade::primitives::{BlendContinuity, Treatment, Unification};
use parcad_core::selectors::Dihedral;
use std::collections::HashMap;
use glam::{DMat3, DVec3};
use opencascade::{
    adhoc::AdHocShape,
    angle::Angle,
    primitives::{BooleanShape, Edge, Face, Identity, OffsetJoin, PointState, SecondLeg, Shape, Solid, Wire},
    curve::LoftProfile,
    sweep::{Helix as SweptHelix, HelixByTurn, SweepFrame},
};
use parcad_core::{
    graph::{
        loft_extent, ChamferCorner, ChamferFace, ChamferLegs, Doc, EdgeTarget, FilletContinuity, FilletCorner, Hand, NodeId, Op, ShellCorners,
        js_string, tightest_bend, SpinePiece, SweepSection, SweepSpine, ThreadEnd, ThreadForm, V3,
    },
    section::{Section, Segment},
    spine_contact::{spine_approach, Approach},
    selectors::{
        parse_edge_selector, parse_vertex_selector, Axis, AxisDirection, CurveKind,
        EdgeExpectation, EdgeExtrema, EdgeQuery, EdgeRole, EdgeSelector, EdgeSelectorTerm,
        Extreme, VertexQuery, VertexSelector,
    },
};

use crate::protocol::{breadcrumb, edge_curve, Collision, EdgeCurve, TargetVertex, TreatmentEdges};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

#[path = "surfaces.rs"]
pub(crate) mod surfaces;
pub use surfaces::{kind_of, Kind};

fn v(p: V3) -> DVec3 {
    DVec3::new(p.x, p.y, p.z)
}

/// The wire of a resolved section, every corner, arc point and control point
/// placed by `place`, which must be affine for the curves to stay exact.
///
/// A fitted curve is built here by the kernel and measured before it is
/// used: its deviation from the points goes to [`record_fit`] for the
/// report, and a fit that cannot hold its tolerance is refused. An inset
/// section is its outline's wire stepped inward by [`inset_wire`].
fn section_wire(section: &Section, place: impl Fn([f64; 2]) -> DVec3, what: &str) -> Result<Wire> {
    Ok(section_wire_fitted(section, place, what)?.0)
}

/// Every fitted segment of a section, by index, as the exact curve the kernel
/// built for it, back in the section's own plane.
type FittedCurves = Vec<(usize, parcad_core::section::BSpline<2>)>;

/// [`section_wire`], and the curves its fits became, for [`checked_face`].
fn section_wire_fitted(section: &Section, place: impl Fn([f64; 2]) -> DVec3, what: &str) -> Result<(Wire, FittedCurves)> {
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
                    breadcrumb(&format!(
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
fn closed_fit_edge(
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
    breadcrumb(&format!(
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
fn check_held(edge: Edge, held: &parcad_core::section::Held, place: &impl Fn([f64; 2]) -> DVec3, what: &str) -> Result<Edge> {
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
    breadcrumb(&format!(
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
fn sharpest_turn(points: &[[f64; 2]], closed: bool) -> (usize, f64) {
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
fn in_section_plane(points: &[DVec3], place: &impl Fn([f64; 2]) -> DVec3) -> Vec<[f64; 2]> {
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
enum InsetRefusal {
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
fn inset_wire(outline: &Wire, distance: f64, what: &str, place: &impl Fn([f64; 2]) -> DVec3) -> Result<Wire> {
    use opencascade::curve::InsetOutcome;
    breadcrumb(&format!("stepping the {what} inward by {distance} mm"));
    let in_section = |p: DVec3| -> String {
        let [x, y] = in_section_plane(&[p], place)[0];
        format!("({x:.2}, {y:.2})")
    };
    let attempt = |d: f64| -> Result<Wire, InsetRefusal> {
        let (wire, report) = match outline.inset(d, SLIP_TOLERANCE_MM).map_err(InsetRefusal::Defect)? {
            InsetOutcome::Built(wire, report) => (wire, report),
            InsetOutcome::NothingLeft => {
                return Err(InsetRefusal::TooNarrow(format!("nothing is left {d} mm inside the outline")));
            }
            InsetOutcome::Split { loops } => {
                return Err(InsetRefusal::TooNarrow(format!(
                    "stepping inward by {d} mm splits the outline into {loops} loops"
                )));
            }
            InsetOutcome::NotBuilt => return Err(InsetRefusal::NotBuilt),
        };
        breadcrumb(&format!(
            "inset of {d} mm: {} poles, {:.4} mm short at {}, {:.4} mm over at {}, valley to {:.3} mm at {}, {:.2} of {:.2} mm²",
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
                "the inset comes within {:.3} mm of the outline at {}, where the wall was to be {d} mm",
                d - report.short_mm,
                in_section(report.short_at)
            )));
        }
        if report.excess_mm > SLIP_TOLERANCE_MM {
            return Err(InsetRefusal::Defect(format!(
                "the kernel's inset lies {:.3} mm from the outline at {}, {:.3} mm beyond the {d} mm asked, and the outline has no inward corner there to explain it",
                d + report.excess_mm,
                in_section(report.excess_at),
                report.excess_mm
            )));
        }
        if report.area_mm2 >= report.outline_area_mm2 {
            return Err(InsetRefusal::Defect(format!(
                "the kernel's inset grew the outline from {:.2} to {:.2} mm² instead of shrinking it",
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
                    breadcrumb(&format!("inset of {mid:.4} mm refused: {why}"));
                    hi = mid;
                }
                Err(InsetRefusal::NotBuilt) => {
                    breadcrumb(&format!("inset of {mid:.4} mm refused: the offset builder could not step the outline inward"));
                    hi = mid;
                }
            }
        }
        (lo > 0.0).then_some(lo)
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
            breadcrumb(&format!("outline {}; inset {}", describe(outline), describe(&wire)));
            Ok(wire)
        }
        Err(InsetRefusal::TooNarrow(reason)) => {
            breadcrumb(&format!("inset of {distance} mm refused: {reason}"));
            let most = match builds_up_to() {
                Some(most) => format!("the most this outline takes is about {most:.2} mm"),
                None => "no smaller inset built either".to_string(),
            };
            bail!(
                "the {what} cannot be stepped inward by {distance} mm: {reason}; {most}. A wall thicker than the narrowest lobe or valley of the outline is half that lobe's width, so widen the outline there or thin the wall"
            )
        }
        Err(InsetRefusal::NotBuilt) => {
            breadcrumb(&format!("inset of {distance} mm refused: the offset builder could not step the outline inward"));
            let smaller = match builds_up_to() {
                Some(most) => format!("it builds up to about {most:.2} mm"),
                None => "nor at any smaller distance".to_string(),
            };
            bail!(
                "the {what} cannot be stepped inward by {distance} mm: the kernel's offset builder could not step this outline inward, {smaller}. This is a limit of the kernel on this outline rather than of the outline's width; simplifying the outline where its pieces meet (one curve in place of two that join tangent) is the one change known to help"
            )
        }
        Err(InsetRefusal::Defect(reason)) => {
            breadcrumb(&format!("inset of {distance} mm refused: {reason}"));
            bail!(
                "the {what} cannot be stepped inward by {distance} mm: {reason}. This is the kernel's inset being wrong rather than the outline being too narrow, so no smaller distance is offered; simplifying the outline near that point (one curve in place of two that join tangent) is the one change known to help"
            )
        }
    }
}

/// The planar face a section wire bounds, checked by `BRepCheck` unless the
/// section is a convex polygon, which cannot touch itself.
///
/// The graph refuses a line, arc or curve that runs into another by name. A
/// fitted curve is the kernel's, so it is searched here, exactly, as the
/// curve `fitted` holds; `BRepCheck` passes some crossings
/// (docs/SECTION_CHECKS.md) and stays behind as the backstop.
fn checked_face(section: &Section, wire: &Wire, fitted: &FittedCurves, what: &str) -> Result<Face> {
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
fn locate_crossing(section: &Section) -> Option<String> {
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
fn facet_sag_between(ruled: &Shape, smooth: &Shape) -> f64 {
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
fn boundary_distances(points: &[DVec3], to: &Shape) -> Vec<Option<f64>> {
    // A finished shape is only read here, and OCCT reads one from many threads: docs/GOTCHAS.md, "A sweep reads one shape from every core".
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
const FACET_RUN: usize = 32;

/// Points a side each face of a loft is sampled at for its facet sag.
const FACET_GRID: usize = 6;

/// What building a subtree measured that the report carries: the worst fit
/// deviation, and the thinnest and thickest wall of any walled loft.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measured {
    pub deviation_mm: Option<f64>,
    pub loft_wall_mm: Option<[f64; 2]>,
    pub facet_sag_mm: Option<f64>,
    /// The thinnest and thickest any `thicken` measured, square to its surface.
    pub thickened_mm: Option<[f64; 2]>,
    /// The least and greatest distance any `offsetSurface` moved its surface.
    pub offset_mm: Option<[f64; 2]>,
    /// The widest any filled patch's boundary strays from the edges it fills.
    pub patch_gap_mm: Option<f64>,
    /// The largest step in normal curvature where any `smooth()` blend meets
    /// the faces it joins, per mm; 0 is curvature continuous.
    pub curvature_jump_per_mm: Option<f64>,
}

fn widen(range: &mut Option<[f64; 2]>, other: Option<[f64; 2]>) {
    if let Some([lo, hi]) = other {
        *range = Some(range.map_or([lo, hi], |[a, b]| [a.min(lo), b.max(hi)]));
    }
}

impl Measured {
    fn merge(&mut self, other: &Measured) {
        widen(&mut self.thickened_mm, other.thickened_mm);
        widen(&mut self.offset_mm, other.offset_mm);
        if let Some(d) = other.patch_gap_mm {
            self.patch_gap_mm = Some(self.patch_gap_mm.map_or(d, |worst| worst.max(d)));
        }
        if let Some(d) = other.deviation_mm {
            self.deviation_mm = Some(self.deviation_mm.map_or(d, |worst| worst.max(d)));
        }
        if let Some([lo, hi]) = other.loft_wall_mm {
            self.loft_wall_mm = Some(self.loft_wall_mm.map_or([lo, hi], |[a, b]| [a.min(lo), b.max(hi)]));
        }
        if let Some(sag) = other.facet_sag_mm {
            self.facet_sag_mm = Some(self.facet_sag_mm.map_or(sag, |worst| worst.max(sag)));
        }
        if let Some(jump) = other.curvature_jump_per_mm {
            self.curvature_jump_per_mm = Some(self.curvature_jump_per_mm.map_or(jump, |worst| worst.max(jump)));
        }
    }
}

thread_local! {
    /// What has been measured so far, one frame per subtree being measured:
    /// the outermost is the request's, the rest are cache entries in the
    /// making.
    static MEASURED: std::cell::RefCell<Vec<Measured>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn record(measured: Measured) {
    MEASURED.with(|frames| {
        for frame in frames.borrow_mut().iter_mut() {
            frame.merge(&measured);
        }
    });
}

fn record_fit(deviation_mm: f64) {
    record(Measured { deviation_mm: Some(deviation_mm), ..Measured::default() });
}

fn push_measured_frame() {
    MEASURED.with(|frames| frames.borrow_mut().push(Measured::default()));
}

fn pop_measured_frame() -> Measured {
    MEASURED.with(|frames| frames.borrow_mut().pop().unwrap_or_default())
}

/// Run `build` and return, beside its result, what it measured on the way —
/// the worst deviation of any curve fitted and the range of any loft wall.
/// A subtree the cache reused reports what was measured when it was built.
pub fn measuring_fits<T>(build: impl FnOnce() -> T) -> (T, Measured) {
    push_measured_frame();
    let out = build();
    (out, pop_measured_frame())
}

/// Bounding box of a shape, from its tessellation.
///
/// Meshing to measure is not free: on a fine smooth surface it is millions of
/// triangles, where `Shape::bounds_optimal` reads the exact geometry instead
/// (the loft's bulge check). Tessellation only ever sits *inside* a curved surface, so the box can
/// be very slightly small — irrelevant at 0.01 mm deflection against the
/// tolerances it is compared with.
fn bbox(shape: &Shape) -> (DVec3, DVec3) {
    let mesh = shape.mesh();
    let mut lo = DVec3::splat(f64::INFINITY);
    let mut hi = DVec3::splat(f64::NEG_INFINITY);
    for v in &mesh.vertices {
        lo = lo.min(*v);
        hi = hi.max(*v);
    }
    (lo, hi)
}

/// Check that a solid offset actually moved the whole shape.
///
/// `offset_surface` is exact on a primitive and quietly *wrong* on a boolean:
/// offsetting the union of a plate and a post returns only the post, with no
/// error and a perfectly valid solid to show for it. A wrong answer that looks
/// right is worse than a refusal, and the refusal has to be automatic — an
/// allow-list of "shapes known to work" would be a guess that rots, while this
/// is a fact about the result in hand.
///
/// Offsetting by `d` moves every extreme of the bounding box out by exactly `d`,
/// whatever the shape, so a dropped body shows up immediately. Returns how far
/// off the result is, in mm.
fn offset_slip(before: (DVec3, DVec3), after: (DVec3, DVec3), d: f64) -> f64 {
    let expected_min = before.0 - DVec3::splat(d);
    let expected_max = before.1 + DVec3::splat(d);
    (after.0 - expected_min)
        .abs()
        .max((after.1 - expected_max).abs())
        .max_element()
}

/// Check that an edge treatment did not enlarge the part.
///
/// Same argument as [`offset_slip`], applied to fillets and chamfers: OCCT will
/// return a shape rather than an error for a radius the material cannot take,
/// and the shape is wrong. Measured — `box(10,10,10).edges(">Z").fillet(8)`
/// came back 14.95 x 14.10 x 10.54 mm. (At radius 5 the same call reports
/// not-done, caught and refused with a measured radius; radius 8 is the
/// silent case.)
///
/// A fillet removes material at a convex edge and adds it inside a concavity.
/// Neither moves a bounding-box extreme outward, whatever the shape or the
/// selection, so containment is a fact about the result rather than a guess
/// about the input. The check is one-sided: shrinking is the normal outcome.
///
/// Returns how far outside the original box the result reaches, in mm.
fn growth_slip(before: (DVec3, DVec3), after: (DVec3, DVec3)) -> f64 {
    let below = before.0 - after.0; // the low corner moved down
    let above = after.1 - before.1; // the high corner moved up
    below.max(above).max_element().max(0.0)
}

/// Five times the mesher's deflection: loose enough not to trip on
/// tessellation, far tighter than any real geometry error.
const SLIP_TOLERANCE_MM: f64 = 0.05;

/// The widest a `smooth()` blend's normal may lean from its face's along a
/// rail before the blend is refused as not tangent. The kernel's blends
/// measure under 0.001° on cylinders; the three-edge corner it cannot make
/// measures 2.8°.
const SMOOTH_TANGENT_TOLERANCE_DEG: f64 = 0.05;

/// The largest step in normal curvature a `smooth()` blend may have along a
/// rail, as a fraction of the 1/R a fillet steps by. The built sections
/// measure 1e-13/mm and below; this is where a reflection line would start
/// to show a kink.
const SMOOTH_CURVATURE_TOLERANCE: f64 = 0.01;

/// Where three or more of the edges a `smooth()` selects meet, as a sentence
/// naming the first such corner, or `None` when every vertex has at most two.
/// A closed edge, a hole's rim, has no corner and does not count.
fn smoothed_corner(edges: &[Edge]) -> Option<String> {
    let mut incident: BTreeMap<[i64; 3], (usize, DVec3)> = BTreeMap::new();
    for edge in edges {
        let (start, end) = (edge.start_point(), edge.end_point());
        if (end - start).length_squared() <= 1e-16 {
            continue;
        }
        for point in [start, end] {
            incident.entry(vertex_key(point)).or_insert((0, point)).0 += 1;
        }
    }
    let corners: Vec<(usize, DVec3)> = incident.into_values().filter(|(n, _)| *n >= 3).collect();
    let (ways, at) = corners.iter().max_by_key(|(n, _)| *n)?;
    Some(format!(
        "{ways} of them meet at ({:.2}, {:.2}, {:.2}){}",
        at.x,
        at.y,
        at.z,
        match corners.len() {
            1 => String::new(),
            n => format!(", one of {n} such corners"),
        }
    ))
}

/// How far a helical sweep's fitted spine may stray from the exact helix, and
/// how many points along it that is measured at.
const HELIX_TOLERANCE_MM: f64 = 1e-4;
const HELIX_SAMPLES: i32 = 4000;

/// Follow a chain of translations down to the node underneath.
///
/// Lets an operation ask "what shape is this really, and where" without caring
/// how many `.at()` calls the script stacked up on the way. Only translations
/// are peeled: any other transform changes what the underlying shape *is*.
fn peel_translations(doc: &Doc, mut id: NodeId, mut offset: DVec3) -> Result<(NodeId, DVec3)> {
    while let Op::Translate { child, by } = &doc.node(id)?.op {
        offset += v(*by);
        id = *child;
    }
    Ok((id, offset))
}

/// What to call an operation when explaining why it was refused.
fn op_name(op: &Op) -> &'static str {
    match op {
        Op::Cuboid { .. } => "box",
        Op::Sphere { .. } => "sphere",
        Op::Revolve { .. } => "revolve",
        Op::Torus { .. } => "torus",
        Op::Extrude { .. } => "extrude",
        Op::Loft { .. } => "loft",
        Op::Sweep { .. } => "sweep",
        Op::Thread { .. } => "thread",
        Op::Mirror { .. } => "mirror",
        Op::Cylinder { .. } => "cylinder",
        Op::Union { .. } => "union",
        Op::Difference { .. } => "difference",
        Op::Intersection { .. } => "intersection",
        Op::Translate { .. } => "translation",
        Op::Rotate { .. } => "rotation",
        Op::Scale { .. } => "scale",
        Op::Offset { .. } => "offset",
        Op::Shell { .. } => "shell",
        Op::BridgeHoles { .. } => "bridge holes",
        Op::TeardropHoles { .. } => "teardrop holes",
        Op::SplitAt { .. } => "split",
        Op::Piece { .. } => "piece",
        Op::Fillet { .. } => "fillet",
        Op::Chamfer { .. } => "chamfer",
        Op::Bodies { .. } => "bodies",
        Op::SurfaceExtrude { .. } => "surface extrude",
        Op::SurfaceRevolve { .. } => "surface revolve",
        Op::SurfaceLoft { .. } => "surface loft",
        Op::SurfaceSweep { .. } => "surface sweep",
        Op::Patch { .. } => "patch",
        Op::Stitch { .. } => "stitch",
        Op::Trim { .. } => "trim",
        Op::Thicken { .. } => "thicken",
        Op::OffsetSurface { .. } => "surface offset",
    }
}

/// [`op_name`] with its article, for a sentence: "an extrude", "a union".
fn op_phrase(op: &Op) -> String {
    let name = op_name(op);
    let article = if name.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
    format!("{article} {name}")
}

/// A kernel edge plus the geometry the selector language can reason about.
///
/// This is intentionally computed from the real edge, not from the viewport
/// mesh: selectors must keep meaning the same when tessellation tolerance or
/// display resolution changes.
pub(crate) struct SelectableEdge {
    /// The kernel edges this edge is made of, more than one where a hidden
    /// seam or split cut one curve; see [`logical_edges`].
    pub(crate) edges: Vec<Edge>,
    /// Each kernel edge's own key, as lineage records them.
    piece_keys: Vec<Vec<[i64; 3]>>,
    /// Where the edge starts and ends, one point for a closed curve.
    pub(crate) ends: [DVec3; 2],
    pub(crate) centre: DVec3,
    pub(crate) direction: Option<DVec3>,
    pub(crate) curve: EdgeCurveKind,
    pub(crate) circle: Option<CircleInfo>,
    pub(crate) adjacent_faces: Vec<AdjacentFaceInfo>,
    /// Along the curve's own parameter direction at its first point; a face
    /// that traverses the edge backwards negates it.
    start_tangent: DVec3,
    /// Along the sampled curve, in mm.
    pub(crate) length: f64,
    /// How the two faces meet here, once the adjacent faces are known.
    pub(crate) dihedral: Option<Dihedral>,
    /// The turn between the two outward normals, in degrees: 0 is flat, 90 a
    /// box edge, whichever way it turns.
    pub(crate) angle_deg: f64,
    /// A direction-independent key. OCCT's explorer can visit the same edge
    /// through both adjacent faces; a fillet builder must receive it once.
    key: Vec<[i64; 3]>,
    /// Bordered by one face only: the edge of a surface.
    free: bool,
}

/// A B-rep vertex represented by its exact incident edges.
///
/// The wrapped OCCT API accepts 3D fillet/chamfer contours by edge, not by
/// vertex. A vertex target therefore keeps its authored corner identity through
/// selection, then expands to this set immediately before the exact operation.
struct SelectableVertex {
    point: DVec3,
    incident: Vec<Edge>,
}

/// A semantic treatment target resolved against one pre-treatment B-rep.
///
/// Vertex targets expand to exact incident edges for OCCT, while retaining the
/// selected corner positions for the editor's source-to-viewport preview.
struct ResolvedEdgeTarget {
    edges: Vec<Edge>,
    vertices: Vec<DVec3>,
    /// What a reply reports beside the treatment.
    report: TreatmentEdges,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub(crate) enum EdgeCurveKind {
    Line,
    Circle,
    Other,
}

/// The geometry we need to distinguish an inner circular loop from an outside
/// circular edge. The circle is fitted only from samples of the B-rep curve.
#[derive(Clone, Copy)]
pub(crate) struct CircleInfo {
    pub(crate) centre: DVec3,
    pub(crate) normal: DVec3,
    pub(crate) radius: f64,
    pub(crate) closed: bool,
}

#[derive(Clone)]
pub(crate) struct AdjacentFaceInfo {
    pub(crate) normal: DVec3,
    /// A point on both the edge and this face, at which `normal` was measured.
    pub(crate) at: DVec3,
    /// The edge's direction of travel in this face's wire, at `at`. With the
    /// outward normal it says which side of the edge the face lies on:
    /// `normal × along` points into the face.
    pub(crate) along: DVec3,
    /// Which face this is, by its boundary: see [`face_key`].
    face_key: FaceKey,
    /// And by its place in the shape's own face order.
    pub(crate) face: usize,
}

/// A face named by the sorted keys of its edges. Faces are matched across
/// operations by geometry, like edges, so a tracked face still finds itself
/// after a transform has copied it; two faces of one valid solid never share
/// a whole boundary.
pub(crate) type FaceKey = Vec<Vec<[i64; 3]>>;

pub(crate) fn face_key(face: &Face) -> FaceKey {
    let mut keys: Vec<Vec<[i64; 3]>> = face
        .edges()
        .filter_map(|edge| describe_edge(edge).map(|described| described.key))
        .collect();
    keys.sort();
    keys.dedup();
    keys
}

/// Two faces within a degree of each other are one surface as far as a
/// rolling ball is concerned.
const SMOOTH_COS: f64 = 0.999_847_7;

impl SelectableEdge {
    /// Read the dihedral angle off the two adjacent faces. The material lies
    /// on the inside of both outward normals; stepping into the first face
    /// and asking whether that lands behind the second face's plane tells an
    /// outside corner from an inside one.
    fn classify(&mut self) {
        let [a, b] = match self.adjacent_faces.as_slice() {
            [a, b] => [a, b],
            _ => return,
        };
        let cos = a.normal.dot(b.normal).clamp(-1.0, 1.0);
        self.angle_deg = cos.acos().to_degrees();
        self.dihedral = Some(if cos >= SMOOTH_COS {
            Dihedral::Smooth
        } else if a.normal.cross(a.along).dot(b.normal) < 0.0 {
            Dihedral::Convex
        } else {
            Dihedral::Concave
        });
    }
}

/// A few edges, shortest first, the way a person would point at them: where,
/// how long, straight or not, and what kind of corner. For the messages that
/// used to say only how many.
fn list_edges(edges: &[SelectableEdge], limit: usize) -> String {
    let mut sorted: Vec<&SelectableEdge> = edges.iter().collect();
    sorted.sort_by(|a, b| a.length.total_cmp(&b.length));
    let mut out = String::new();
    for edge in sorted.iter().take(limit) {
        let kind = match edge.curve {
            EdgeCurveKind::Line => "line",
            EdgeCurveKind::Circle => "arc",
            EdgeCurveKind::Other => "curve",
        };
        let corner = match edge.dihedral {
            Some(Dihedral::Convex) => format!("convex {:.0}°", edge.angle_deg),
            Some(Dihedral::Concave) => format!("concave {:.0}°", edge.angle_deg),
            Some(Dihedral::Smooth) => "smooth, tangent-continuous".to_owned(),
            None if edge.free => "a free edge, bordered by one face".to_owned(),
            None => "corner not measured".to_owned(),
        };
        out.push_str(&format!(
            "\n  {:.2} mm {kind} at ({:.2}, {:.2}, {:.2}), {corner}",
            edge.length, edge.centre.x, edge.centre.y, edge.centre.z
        ));
    }
    if edges.len() > limit {
        out.push_str(&format!("\n  … and {} more", edges.len() - limit));
    }
    out
}

/// The same listing for edges already handed to a builder, described against
/// the shape they came from. Only computed on a failure.
fn selection_listing(shape: &Shape, edges: &[Edge]) -> String {
    let keys: HashSet<Vec<[i64; 3]>> = edges
        .iter()
        .filter_map(|edge| describe_edge(edge.clone()).map(|described| described.key))
        .collect();
    match selectable_edges(shape) {
        Ok(edges) => {
            let described: Vec<SelectableEdge> = edges
                .into_iter()
                .filter(|edge| edge.piece_keys.iter().any(|key| keys.contains(key)))
                .collect();
            format!(" The edges, shortest first:{}", list_edges(&described, 6))
        }
        Err(e) => format!(" The edges could not be listed: {e}"),
    }
}

fn axis_vector(axis: Axis) -> DVec3 {
    match axis {
        Axis::X => DVec3::X,
        Axis::Y => DVec3::Y,
        Axis::Z => DVec3::Z,
    }
}

fn axis_direction_vector(direction: AxisDirection) -> DVec3 {
    match direction {
        AxisDirection::PosX => DVec3::X,
        AxisDirection::NegX => DVec3::NEG_X,
        AxisDirection::PosY => DVec3::Y,
        AxisDirection::NegY => DVec3::NEG_Y,
        AxisDirection::PosZ => DVec3::Z,
        AxisDirection::NegZ => DVec3::NEG_Z,
    }
}

fn component(v: DVec3, axis: Axis) -> f64 {
    match axis {
        Axis::X => v.x,
        Axis::Y => v.y,
        Axis::Z => v.z,
    }
}

fn describe_edge(edge: Edge) -> Option<SelectableEdge> {
    let points: Vec<DVec3> = edge.approximation_segments().collect();
    describe_samples(&points, vec![edge])
}

fn describe_samples(points: &[DVec3], edges: Vec<Edge>) -> Option<SelectableEdge> {
    let (start, end) = (*points.first()?, *points.last()?);
    let key = edge_key(points);
    let circle = is_circular(points);
    let length: f64 = points.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let start_tangent = points
        .windows(2)
        .map(|w| w[1] - w[0])
        .find(|step| step.length_squared() > 1e-16)
        .map_or(DVec3::X, |step| step.normalize());
    let chord = end - start;
    if chord.length_squared() < 1e-16 {
        // A closed curve such as a circular rim has no one direction, but can
        // still be selected by its centre with >X, <Y, and so on.
        return Some(SelectableEdge {
            piece_keys: vec![key.clone()],
            edges,
            ends: [start, end],
            centre: circle.as_ref().map_or_else(
                || points.iter().copied().sum::<DVec3>() / points.len() as f64,
                |c| c.centre,
            ),
            direction: None,
            curve: if circle.is_some() {
                EdgeCurveKind::Circle
            } else {
                EdgeCurveKind::Other
            },
            circle,
            adjacent_faces: Vec::new(),
            start_tangent,
            length,
            dihedral: None,
            angle_deg: 0.0,
            key,
            free: false,
        });
    }

    // Approximation emits two points for a line. Keep the slightly more
    // defensive collinearity check so a future change in that sampler cannot
    // accidentally call an arc "parallel to X".
    let direction = chord.normalize();
    let line_tolerance = chord.length() * 1e-6;
    let straight = points
        .iter()
        .all(|p| ((*p - start).cross(chord)).length() <= line_tolerance);

    Some(SelectableEdge {
        piece_keys: vec![key.clone()],
        edges,
        ends: [start, end],
        centre: points.iter().copied().sum::<DVec3>() / points.len() as f64,
        direction: straight.then_some(direction),
        curve: if straight {
            EdgeCurveKind::Line
        } else if circle.is_some() {
            EdgeCurveKind::Circle
        } else {
            EdgeCurveKind::Other
        },
        circle,
        adjacent_faces: Vec::new(),
        start_tangent,
        length,
        dihedral: None,
        angle_deg: 0.0,
        key,
        free: false,
    })
}

/// Recognise circles and circular arcs from samples of the B-rep curve.
///
/// The wrapper does not expose OCCT's curve enum. Fitting against the kernel's
/// own tangential-deflection samples still distinguishes the cases that matter
/// to selection (hole rims and round fillets) without consulting display mesh
/// triangles. A non-circular spline has to satisfy one plane and one radius at
/// every sample to be admitted.
fn is_circular(points: &[DVec3]) -> Option<CircleInfo> {
    if points.len() < 4 {
        return None;
    }
    let a = points[0];
    let b = points[points.len() / 3];
    let c = points[(points.len() * 2) / 3];
    let u = b - a;
    let v = c - a;
    let normal = u.cross(v);
    let denominator = 2.0 * normal.length_squared();
    if denominator < 1e-18 {
        return None;
    }
    let centre = a
        + (v.cross(normal) * u.length_squared() + normal.cross(u) * v.length_squared())
            / denominator;
    let radius = (a - centre).length();
    if radius < 1e-8 {
        return None;
    }
    let unit_normal = normal.normalize();
    let tolerance = (radius * 1e-4).max(1e-5);
    points
        .iter()
        .all(|point| {
            ((*point - centre).length() - radius).abs() <= tolerance
                && ((*point - a).dot(unit_normal)).abs() <= tolerance
        })
        .then_some(CircleInfo {
            centre,
            normal: unit_normal,
            radius,
            closed: (points[0] - points[points.len() - 1]).length() <= tolerance,
        })
}

fn edge_key(points: &[DVec3]) -> Vec<[i64; 3]> {
    let forward: Vec<[i64; 3]> = points
        .iter()
        .map(|p| {
            [
                (p.x * 1000.0).round() as i64,
                (p.y * 1000.0).round() as i64,
                (p.z * 1000.0).round() as i64,
            ]
        })
        .collect();
    let backward: Vec<[i64; 3]> = forward.iter().rev().copied().collect();
    forward.min(backward)
}

/// Resolve an authored selector against the *current* exact shape.
///
/// Terms use the whole incoming edge set as their reference. Thus `>Z and >Y`
/// means "at the global top and global positive-Y extreme", independent of the
/// spelling order, rather than a fragile sequence of filters. A selection that
/// becomes empty after an edit refuses with the selector in the error; it never
/// falls back to an edge index.
pub(crate) fn selectable_edges(shape: &Shape) -> Result<Vec<SelectableEdge>> {
    Ok(edges_shown_and_split(shape, false)?.0)
}

/// [`selectable_edges`], and with `splits` the kernel edges it leaves out
/// between two faces: a curvature-continuous blend meets a flat with no
/// change of bend, so no one counts an edge there, and whoever reads which
/// faces a blend joins still has to cross it.
pub(crate) fn edges_shown_and_split(shape: &Shape, splits: bool) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    edges_shown_and_split_of(shape, splits, &logical_edges(shape)?)
}

/// [`edges_shown_and_split`] with the shape's [`logical_edges`] already in hand.
pub(crate) fn edges_shown_and_split_of(
    shape: &Shape,
    splits: bool,
    logical: &[LogicalEdge],
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    edges_with_faces(shape, splits, faces_by_edge(shape), logical)
}

/// Every kernel edge's faces, by the edge's key: one record for each face
/// whose boundary holds the edge.
fn faces_by_edge(shape: &Shape) -> HashMap<Vec<[i64; 3]>, Vec<AdjacentFaceInfo>> {
    let mut adjacent_faces: HashMap<Vec<[i64; 3]>, Vec<AdjacentFaceInfo>> = HashMap::new();
    for (index, face) in shape.faces().enumerate() {
        let key = face_key(&face);
        let mut normals = face.normals();
        for edge in face.edges() {
            // `normal_at_center` is not defined for every curved OCCT face.
            // This point is on both the face and its edge, so it is also the
            // right normal for an edge-to-face relationship.
            let at = edge.start_point();
            let normal = normals.at(at);
            if normal.length_squared() < 1e-16 {
                continue;
            }
            let reversed = edge.is_reversed();
            let Some(edge) = describe_edge(edge) else {
                continue;
            };
            adjacent_faces
                .entry(edge.key)
                .or_default()
                .push(AdjacentFaceInfo {
                    normal: normal.normalize(),
                    at,
                    along: if reversed { -edge.start_tangent } else { edge.start_tangent },
                    face_key: key.clone(),
                    face: index,
                });
        }
    }
    adjacent_faces
}

/// The rest of [`edges_shown_and_split`], split from the face walk above it.
fn edges_with_faces(
    shape: &Shape,
    splits: bool,
    adjacent_faces: HashMap<Vec<[i64; 3]>, Vec<AdjacentFaceInfo>>,
    logical: &[LogicalEdge],
) -> Result<(Vec<SelectableEdge>, Vec<SelectableEdge>)> {
    let free: HashSet<Vec<[i64; 3]>> = shape
        .free_edges()
        .map(|edges| edges.edges().filter_map(|e| describe_edge(e).map(|d| d.key)).collect())
        .unwrap_or_default();
    let shown: Vec<SelectableEdge> = logical
        .iter()
        .filter_map(|logical| {
            let mut pieces: Vec<SelectableEdge> = logical
                .pieces
                .iter()
                .filter_map(|edge| describe_edge(edge.clone()))
                .map(|mut piece| {
                    piece.free = free.contains(&piece.key);
                    piece.adjacent_faces = adjacent_faces.get(&piece.key).cloned().unwrap_or_default();
                    piece.classify();
                    piece
                })
                .collect();
            if pieces.len() == 1 {
                return pieces.pop();
            }
            let mut joined = describe_samples(logical.points.as_ref()?, logical.pieces.clone())?;
            joined.piece_keys = pieces.iter().map(|piece| piece.key.clone()).collect();
            joined.free = pieces.iter().all(|piece| piece.free);
            for face in pieces.iter().flat_map(|piece| &piece.adjacent_faces) {
                if !joined.adjacent_faces.iter().any(|seen| seen.face_key == face.face_key) {
                    joined.adjacent_faces.push(face.clone());
                }
            }
            let first = &pieces[0];
            if pieces.iter().all(|piece| piece.dihedral == first.dihedral) {
                joined.dihedral = first.dihedral;
                joined.angle_deg = first.angle_deg;
            }
            Some(joined)
        })
        .collect();
    if !splits {
        return Ok((shown, Vec::new()));
    }
    let counted: HashSet<&Vec<[i64; 3]>> = shown.iter().flat_map(|edge| &edge.piece_keys).collect();
    let split = kernel_edges(shape)
        .into_iter()
        .filter_map(describe_edge)
        .filter(|edge| !counted.contains(&edge.key))
        .filter_map(|mut edge| {
            edge.adjacent_faces = adjacent_faces.get(&edge.key).cloned()?;
            edge.classify();
            matches!(edge.adjacent_faces.as_slice(), [a, b] if a.face != b.face).then_some(edge)
        })
        .collect();
    Ok((shown, split))
}

/// One edge of the part as [`Shape::logical_edges`] groups them: its kernel
/// pieces, and for more than one, their samples joined end to end.
pub struct LogicalEdge {
    pub pieces: Vec<Edge>,
    pub(crate) points: Option<Vec<DVec3>>,
    /// Its two faces stay within a degree of one tangent plane, as a fillet meets what it was rolled on.
    pub tangent: bool,
}

/// The edges a person counts, for selection and for the viewer alike: no
/// seam, no split between faces of one surface, and one edge where only such
/// a line cut a curve in two — the rim of a bead a sphere's seam runs into.
/// See docs/GOTCHAS.md, "A seam cut the rim of a bead in two". Two faces are
/// one surface where they meet as closely as a `smooth()` is held to, so a
/// blend the build accepted as curvature-continuous has no edge of its own;
/// see docs/GOTCHAS.md, "A smooth blend drew half of its boundaries".
pub fn logical_edges(shape: &Shape) -> Result<Vec<LogicalEdge>> {
    let groups = shape
        .logical_edges(SMOOTH_COS.acos(), SMOOTH_TANGENT_TOLERANCE_DEG.to_radians(), SMOOTH_CURVATURE_TOLERANCE)
        .map_err(|e| anyhow::anyhow!("the kernel could not group the part's edges: {e}; please report the script"))?;
    groups
        .into_iter()
        .map(|opencascade::surfacing::EdgeGroup { pieces, tangent }| {
            if pieces.len() == 1 {
                return Ok(LogicalEdge { pieces, points: None, tangent });
            }
            let runs: Vec<Vec<DVec3>> = pieces.iter().map(|edge| edge.approximation_segments().collect()).collect();
            let points = joined_end_to_end(runs).ok_or_else(|| {
                anyhow::anyhow!(
                    "the kernel grouped {} edges into one that do not meet end to end; please report the script",
                    pieces.len()
                )
            })?;
            Ok(LogicalEdge { pieces, points: Some(points), tangent })
        })
        .collect()
}

/// Sampled runs chained into one polyline, each turned to follow the last.
pub(crate) fn joined_end_to_end(mut runs: Vec<Vec<DVec3>>) -> Option<Vec<DVec3>> {
    const MEET: f64 = 1e-4;
    let meets = |a: DVec3, b: DVec3| a.distance(b) <= MEET;
    runs.retain(|run| run.len() >= 2);
    let mut chain = runs.pop()?;
    while !runs.is_empty() {
        let (start, end) = (chain[0], *chain.last()?);
        let next = runs.iter().position(|run| {
            meets(run[0], end) || meets(*run.last().unwrap(), end) || meets(run[0], start) || meets(*run.last().unwrap(), start)
        })?;
        let mut run = runs.swap_remove(next);
        if meets(run[0], end) || meets(*run.last()?, end) {
            if !meets(run[0], end) {
                run.reverse();
            }
            chain.extend(run.into_iter().skip(1));
        } else {
            if !meets(*run.last()?, start) {
                run.reverse();
            }
            run.pop();
            run.extend(chain);
            chain = run;
        }
    }
    Some(chain)
}

/// Every kernel edge once, seams included: what a tag records and lineage
/// follows, below the edges selection counts.
fn kernel_edges(shape: &Shape) -> Vec<Edge> {
    let mut seen = HashSet::new();
    shape
        .edges()
        .filter(|edge| describe_edge(edge.clone()).is_some_and(|described| seen.insert(described.key)))
        .collect()
}

/// `items` with every repeat of an earlier one dropped, by sub-shape identity
/// (`IsSame`: the same `TShape` at the same location, orientation aside).
fn unique_by_identity<T>(items: Vec<T>, identity: impl Fn(&T) -> Identity<'_>) -> Vec<T> {
    let keep: Vec<bool> = {
        let mut seen = HashSet::new();
        items.iter().map(|item| seen.insert(identity(item))).collect()
    };
    items.into_iter().zip(keep).filter_map(|(item, keep)| keep.then_some(item)).collect()
}

fn unique_faces(faces: Vec<Face>) -> Vec<Face> {
    unique_by_identity(faces, Face::identity)
}

fn unique_edges(edges: Vec<Edge>) -> Vec<Edge> {
    unique_by_identity(edges, Edge::identity)
}

/// Group the endpoints of the current logical edges into selectable vertices.
///
/// The wrapper exposes reliable endpoint coordinates but not a vertex explorer.
/// These coordinates are exact B-rep values; the micro-millimetre key only
/// reconciles tiny representation noise between incident edge endpoints. Closed
/// curve seams do not make a geometric corner, so they are not a vertex target.
fn selectable_vertices(shape: &Shape) -> Result<Vec<SelectableVertex>> {
    let mut vertices = BTreeMap::<[i64; 3], SelectableVertex>::new();
    for selectable in selectable_edges(shape)? {
        let [start, end] = selectable.ends;
        if (end - start).length_squared() <= 1e-16 {
            continue;
        }
        vertices
            .entry(vertex_key(start))
            .or_insert_with(|| SelectableVertex {
                point: start,
                incident: Vec::new(),
            })
            .incident
            .extend(selectable.edges.iter().cloned());
        vertices
            .entry(vertex_key(end))
            .or_insert_with(|| SelectableVertex {
                point: end,
                incident: Vec::new(),
            })
            .incident
            .extend(selectable.edges);
    }
    Ok(vertices.into_values().collect())
}

fn vertex_key(point: DVec3) -> [i64; 3] {
    [
        (point.x * 1_000_000.0).round() as i64,
        (point.y * 1_000_000.0).round() as i64,
        (point.z * 1_000_000.0).round() as i64,
    ]
}

/// One maker of a face and every op applied to it since, topmost first,
/// sharing its tail with the chain it grew from.
struct Link {
    node: NodeId,
    below: Option<Chain>,
}

type Chain = Rc<Link>;

impl Link {
    /// The node at the foot of the chain: the one that made what it carries.
    fn maker(&self) -> NodeId {
        let mut link = self;
        while let Some(below) = &link.below {
            link = below;
        }
        link.node
    }
}

/// `chain` taken up through `nodes` in turn. A chain that already ends at a
/// node was made or sealed there, and is not taken through it twice. `above`
/// keeps chains that shared a tail sharing what is built on it.
fn chain_through(chain: &Chain, nodes: &[NodeId], above: &mut HashMap<(*const Link, NodeId), Chain>) -> Chain {
    nodes.iter().fold(chain.clone(), |chain, &node| {
        if chain.node == node {
            return chain;
        }
        above
            .entry((Rc::as_ptr(&chain), node))
            .or_insert_with(|| Rc::new(Link { node, below: Some(chain.clone()) }))
            .clone()
    })
}

/// Which graph nodes made each face of a shape: per face, one chain for each
/// maker, from the node that made the face up through every op since.
///
/// One record for the whole shape, carried through each operation by that
/// operation's own history, so an op costs its faces once. A name's lineage
/// costs them once per tag, which is why this is not a tag on every node
/// (docs/GOTCHAS.md, "Which node made a face is not a tag per node").
///
/// [`build_node_afresh`] seals the record at every node; sealed, it lists the
/// shape's faces in their own numbering, each with a chain ending at that node.
#[derive(Clone, Default)]
struct FaceMakers {
    faces: Rc<Vec<(Face, Vec<Chain>)>>,
}

impl FaceMakers {
    /// The chains of `records` on what `became` says each of their faces
    /// turned into. A face several turned into carries every chain of theirs.
    fn through<'a>(records: impl IntoIterator<Item = &'a Self>, mut became: impl FnMut(&Face) -> Vec<Face>) -> Self {
        let mut images: Vec<(Face, Vec<Chain>)> = Vec::new();
        for record in records {
            for (face, chains) in record.faces.iter() {
                images.extend(became(face).into_iter().map(|image| (image, chains.clone())));
            }
        }
        let first: Vec<usize> = {
            let mut seen: HashMap<Identity, usize> = HashMap::new();
            images.iter().enumerate().map(|(i, (face, _))| *seen.entry(face.identity()).or_insert(i)).collect()
        };
        let mut merged: Vec<Option<(Face, Vec<Chain>)>> = images.into_iter().map(Some).collect();
        for (i, &first) in first.iter().enumerate() {
            if first == i {
                continue;
            }
            let Some((_, chains)) = merged[i].take() else { continue };
            let Some((_, kept)) = &mut merged[first] else { continue };
            for chain in chains {
                if !kept.iter().any(|k| Rc::ptr_eq(k, &chain)) {
                    kept.push(chain);
                }
            }
        }
        Self { faces: Rc::new(merged.into_iter().flatten().collect()) }
    }

    /// A sealed record moved with its shape: a rigid motion, a scale or a
    /// mirror copies every face, in the order it found them.
    fn moved_onto(&self, moved: &Shape) -> Self {
        let faces = unique_faces(moved.faces().collect());
        if faces.len() != self.faces.len() {
            return Self::default();
        }
        Self { faces: Rc::new(faces.into_iter().zip(self.faces.iter()).map(|(face, (_, chains))| (face, chains.clone())).collect()) }
    }

    /// Every face of `shape`, in its own numbering: with the chains this
    /// record carries for it, or made by `node` where it carries none.
    fn completed_by(&self, node: NodeId, shape: &Shape) -> Self {
        let carried: HashMap<Identity, &Vec<Chain>> = self.faces.iter().map(|(face, chains)| (face.identity(), chains)).collect();
        let made = Rc::new(Link { node, below: None });
        let faces = unique_faces(shape.faces().collect())
            .into_iter()
            .map(|face| {
                let chains = carried.get(&face.identity()).map_or_else(|| vec![made.clone()], |chains| (*chains).clone());
                (face, chains)
            })
            .collect();
        Self { faces: Rc::new(faces) }
    }

    /// Every chain taken up through `nodes` in turn, by [`chain_through`].
    fn extended(&self, nodes: &[NodeId]) -> Self {
        let mut above = HashMap::new();
        let faces = self
            .faces
            .iter()
            .map(|(face, chains)| (face.clone(), chains.iter().map(|chain| chain_through(chain, nodes, &mut above)).collect()))
            .collect();
        Self { faces: Rc::new(faces) }
    }

    /// This record once `node` has built `shape`.
    fn sealed(&self, node: NodeId, shape: &Shape) -> Self {
        self.completed_by(node, shape).extended(&[node])
    }

    /// A cached subtree's record in the ids of the document that hit it, or
    /// `None` where a chain leaves the subtree.
    fn renumbered(&self, renumbering: &mut Renumbering) -> Option<Self> {
        let faces = self
            .faces
            .iter()
            .map(|(face, chains)| {
                let chains = chains.iter().map(|chain| Some(renumbering.chain(chain)?.0)).collect::<Option<_>>()?;
                Some((face.clone(), chains))
            })
            .collect::<Option<_>>()?;
        Some(Self { faces: Rc::new(faces) })
    }

    /// Per face, each maker's chain from the node that made it to the last
    /// that sealed it, each distinct chain once.
    fn chains(&self) -> Vec<Vec<Vec<u32>>> {
        self.faces
            .iter()
            .map(|(_, chains)| {
                let mut distinct: Vec<Vec<u32>> = Vec::new();
                for chain in chains {
                    let mut nodes: Vec<u32> =
                        std::iter::successors(Some(chain), |link| link.below.as_ref()).map(|link| link.node as u32).collect();
                    nodes.reverse();
                    if !distinct.contains(&nodes) {
                        distinct.push(nodes);
                    }
                }
                distinct
            })
            .collect()
    }
}

/// Named edges that have survived the exact operations evaluated so far.
///
/// These are live OCCT sub-shapes, not sampled viewport IDs. A Boolean tells us
/// which input edges it modified or deleted, so this relation can be updated
/// without guessing at a result-array order.
#[derive(Default, Clone)]
struct EdgeLineage {
    by_source: BTreeMap<String, Vec<Edge>>,
    /// The faces each tag names: every face of the tagged node's result,
    /// followed through what came after. This is what a tag *means* in the
    /// exact backend, and what an `on:` or `between:` query reads.
    faces_by_source: BTreeMap<String, Vec<Face>>,
    /// The solid each tag named when it was written, moved with every
    /// transform since and never cut: what a later cut is measured against
    /// to say which features it took material from (`cut_collisions`). A
    /// cutter's solid is a void and is not carried.
    solids_by_source: BTreeMap<String, Shape>,
    /// Which nodes made each face, whether or not anything is tagged.
    makers: FaceMakers,
}

impl EdgeLineage {
    fn primitive(shape: &Shape, tag: Option<&str>) -> Self {
        let mut lineage = Self::default();
        if let Some(tag) = tag {
            lineage.by_source.insert(
                tag.to_owned(),
                kernel_edges(shape),
            );
            lineage
                .faces_by_source
                .insert(tag.to_owned(), shape.faces().collect());
            lineage.solids_by_source.insert(tag.to_owned(), shape.clone());
        }
        lineage
    }

    #[cfg(test)]
    fn through_boolean(self, other: Self, result: &BooleanShape, tag: Option<&str>) -> Self {
        self.through_boolean_all(vec![other], result, tag, true)
    }

    /// [`Self::through_boolean`] for a boolean with several tools. The tools'
    /// solids are carried only for a fuse (`keep_solids`): a cutter's solid
    /// is the void it left, not a feature a later cut can take material from.
    fn through_boolean_all(self, others: Vec<Self>, result: &BooleanShape, tag: Option<&str>, keep_solids: bool) -> Self {
        let mut solids_by_source = self.solids_by_source;
        if keep_solids {
            for other in &others {
                for (source, solid) in &other.solids_by_source {
                    solids_by_source.entry(source.clone()).or_insert_with(|| solid.clone());
                }
            }
        }
        if let Some(tag) = tag {
            solids_by_source.insert(tag.to_owned(), result.shape.clone());
        }
        let makers = FaceMakers::through(std::iter::once(&self.makers).chain(others.iter().map(|o| &o.makers)), |face| {
            evolved_face(face, result)
        });
        let (other_edges, other_faces): (Vec<_>, Vec<_>) =
            others.into_iter().map(|o| (o.by_source, o.faces_by_source)).unzip();
        let mut by_source = BTreeMap::new();
        for (source, edges) in self.by_source.into_iter().chain(other_edges.into_iter().flatten()) {
            let evolved = evolve_edges(edges, result);
            if !evolved.is_empty() {
                by_source
                    .entry(source)
                    .or_insert_with(Vec::new)
                    .extend(evolved);
            }
        }
        if let Some(tag) = tag {
            by_source
                .entry(tag.to_owned())
                .or_insert_with(Vec::new)
                .extend(result.new_edges().cloned());
        }
        let mut faces_by_source = BTreeMap::new();
        for (source, faces) in self.faces_by_source.into_iter().chain(other_faces.into_iter().flatten()) {
            let evolved: Vec<Face> = faces.iter().flat_map(|face| evolved_face(face, result)).collect();
            if !evolved.is_empty() {
                faces_by_source
                    .entry(source)
                    .or_insert_with(Vec::new)
                    .extend(evolved);
            }
        }
        if let Some(tag) = tag {
            faces_by_source
                .entry(tag.to_owned())
                .or_insert_with(Vec::new)
                .extend(result.shape.faces());
        }
        Self {
            by_source,
            faces_by_source,
            solids_by_source,
            makers,
        }
        .unique()
    }

    /// Carry every name through a fillet or chamfer. Faces and edges the
    /// treatment trimmed follow its history; the faces it made from an edge
    /// take the names of the faces that edge lay between, so a blend along
    /// the seam of `arm` and `hub` is part of both; and the treatment's own
    /// tag names everything it left, its new edges included.
    fn through_treatment(self, treatment: &mut Treatment, result: &Shape, tag: Option<&str>) -> Self {
        let mut solids_by_source = self.solids_by_source;
        if let Some(tag) = tag {
            solids_by_source.insert(tag.to_owned(), result.clone());
        }
        // Who owned each treated edge, read off the input faces before they
        // change: an edge belongs to a feature when one of its faces does.
        let owners_of_edge: HashMap<Vec<[i64; 3]>, Vec<String>> = {
            let mut owners: HashMap<Vec<[i64; 3]>, Vec<String>> = HashMap::new();
            for (source, faces) in &self.faces_by_source {
                for face in faces {
                    for key in face_key(face) {
                        let names = owners.entry(key).or_default();
                        if !names.iter().any(|name| name == source) {
                            names.push(source.clone());
                        }
                    }
                }
            }
            owners
        };

        let mut by_source: BTreeMap<String, Vec<Edge>> = BTreeMap::new();
        for (source, edges) in self.by_source {
            let evolved: Vec<Edge> = edges
                .into_iter()
                .flat_map(|edge| {
                    let modified = treatment.modified_edge(&edge);
                    if modified.is_empty() && !treatment.is_deleted_edge(&edge) {
                        vec![edge]
                    } else {
                        modified
                    }
                })
                .collect();
            if !evolved.is_empty() {
                by_source.insert(source, evolved);
            }
        }
        let mut became = |face: &Face| {
            let modified = treatment.modified_face(face);
            if modified.is_empty() && !treatment.is_deleted_face(face) {
                vec![face.clone()]
            } else {
                modified
            }
        };
        // The faces it generated are in no record, so whoever seals this made them.
        let makers = FaceMakers::through([&self.makers], &mut became);
        let mut faces_by_source: BTreeMap<String, Vec<Face>> = BTreeMap::new();
        for (source, faces) in self.faces_by_source {
            let evolved: Vec<Face> = faces.iter().flat_map(&mut became).collect();
            if !evolved.is_empty() {
                faces_by_source.insert(source, evolved);
            }
        }
        for (edge, made) in &treatment.generated {
            let Some(key) = describe_edge(edge.clone()).map(|described| described.key) else {
                continue;
            };
            let Some(owners) = owners_of_edge.get(&key) else {
                continue;
            };
            for shape in made {
                if shape.shape_type() != opencascade::primitives::ShapeType::Face {
                    continue;
                }
                for owner in owners {
                    faces_by_source
                        .entry(owner.clone())
                        .or_default()
                        .push(Face::from_shape(shape));
                }
            }
        }
        if let Some(tag) = tag {
            faces_by_source
                .entry(tag.to_owned())
                .or_default()
                .extend(result.faces());
            by_source.entry(tag.to_owned()).or_default().extend(
                treatment
                    .generated
                    .iter()
                    .flat_map(|(_, made)| made.iter().flat_map(|shape| shape.edges())),
            );
        }
        Self {
            by_source,
            faces_by_source,
            solids_by_source,
            makers,
        }
        .unique()
    }

    /// Carry every name through the same-domain merge after a boolean.
    fn through_unify(self, unification: &Unification) -> Self {
        let solids_by_source = self.solids_by_source;
        let mut by_source: BTreeMap<String, Vec<Edge>> = BTreeMap::new();
        for (source, edges) in self.by_source {
            let evolved: Vec<Edge> = edges
                .into_iter()
                .flat_map(|edge| {
                    let modified = unification.modified_edge(&edge);
                    if modified.is_empty() && !unification.is_deleted_edge(&edge) {
                        vec![edge]
                    } else {
                        modified
                    }
                })
                .collect();
            if !evolved.is_empty() {
                by_source.insert(source, evolved);
            }
        }
        let became = |face: &Face| {
            let modified = unification.modified_face(face);
            if modified.is_empty() && !unification.is_deleted_face(face) {
                vec![face.clone()]
            } else {
                modified
            }
        };
        let makers = FaceMakers::through([&self.makers], became);
        let mut faces_by_source: BTreeMap<String, Vec<Face>> = BTreeMap::new();
        for (source, faces) in self.faces_by_source {
            let evolved: Vec<Face> = faces.iter().flat_map(became).collect();
            if !evolved.is_empty() {
                faces_by_source.insert(source, evolved);
            }
        }
        Self {
            by_source,
            faces_by_source,
            solids_by_source,
            makers,
        }
        .unique()
    }

    /// Carry every name through a rigid motion or a uniform scale: move each
    /// tracked sub-shape the same way, then trade the moved copy for the
    /// result's own face or edge with the same geometry. The trade matters:
    /// a later boolean answers `Modified` only for the very sub-shapes it was
    /// given, and a copy, however exactly placed, is not one of them — which
    /// is how a mirrored cup lost its name at the union that followed.
    fn through_transform(self, result: &Shape, transform: impl Fn(Shape) -> Shape) -> Self {
        let makers = self.makers.moved_onto(result);
        let own_faces: HashMap<FaceKey, Face> = result
            .faces()
            .map(|face| (face_key(&face), face))
            .collect();
        let own_edges: HashMap<Vec<[i64; 3]>, Edge> = kernel_edges(result)
            .into_iter()
            .filter_map(|edge| describe_edge(edge.clone()).map(|described| (described.key, edge)))
            .collect();
        Self {
            by_source: self
                .by_source
                .into_iter()
                .filter_map(|(source, edges)| {
                    let rebound: Vec<Edge> = edges
                        .into_iter()
                        .filter_map(|edge| {
                            let moved = Edge::from_shape(&transform(Shape::from(edge)));
                            describe_edge(moved)
                                .and_then(|described| own_edges.get(&described.key))
                                .cloned()
                        })
                        .collect();
                    (!rebound.is_empty()).then_some((source, rebound))
                })
                .collect(),
            faces_by_source: self
                .faces_by_source
                .into_iter()
                .filter_map(|(source, faces)| {
                    let rebound: Vec<Face> = faces
                        .into_iter()
                        .filter_map(|face| {
                            let moved = Face::from_shape(&transform(Shape::from(face)));
                            own_faces.get(&face_key(&moved)).cloned()
                        })
                        .collect();
                    (!rebound.is_empty()).then_some((source, rebound))
                })
                .collect(),
            solids_by_source: self
                .solids_by_source
                .into_iter()
                .map(|(source, solid)| (source, transform(solid)))
                .collect(),
            makers,
        }
        .unique()
    }

    /// Each name's faces once and edges once, in the order first seen.
    ///
    /// A history answers for the sub-shape it is asked about, and two
    /// entries can be asked about one face: a boolean's `Modified` returns
    /// both pieces of a face it split on the same domain, and the unify pass
    /// after it merges those pieces back into one face. Kept as a list, that
    /// one face was two entries, then four, then 2^k after k boolean layers,
    /// each a history call — the saucer that found it never finished
    /// (docs/GOTCHAS.md, "A tag's face list doubled at every boolean layer").
    fn unique(mut self) -> Self {
        for faces in self.faces_by_source.values_mut() {
            *faces = unique_faces(std::mem::take(faces));
        }
        for edges in self.by_source.values_mut() {
            *edges = unique_edges(std::mem::take(edges));
        }
        self
    }

    /// Which tags each live face carries, keyed the way an adjacent-face
    /// record is.
    fn face_tags(&self) -> HashMap<FaceKey, Vec<String>> {
        let mut tags: HashMap<FaceKey, Vec<String>> = HashMap::new();
        for (source, faces) in &self.faces_by_source {
            for face in faces {
                let names = tags.entry(face_key(face)).or_default();
                if !names.iter().any(|name| name == source) {
                    names.push(source.clone());
                }
            }
        }
        tags
    }

    fn keys(&self, source: &str) -> Result<HashSet<Vec<[i64; 3]>>> {
        let edges = self.by_source.get(source).ok_or_else(|| {
            anyhow::anyhow!(
                "generatedBy {source:?} has no live tracked edges. It may name no Boolean-created edge, \
                 or a later operation without history changed that feature"
            )
        })?;
        Ok(Self::live_keys(edges))
    }

    /// Tags whose live edge set is *exactly* `selected`.
    ///
    /// Equality, not containment. A tag covering these edges and more would
    /// make `{ generatedBy: tag }` select a larger set, so offering it as a
    /// replacement for the current selector would quietly change the part —
    /// the same reason the rest of this backend refuses rather than
    /// approximates. An editor uses this to offer a provenance selector that
    /// survives a dimension change, and only when it means the same thing.
    fn equivalent_sources(&self, selected: &[Edge]) -> Vec<String> {
        let wanted = Self::live_keys(selected);
        if wanted.is_empty() {
            return Vec::new();
        }
        self.by_source
            .iter()
            .filter(|(_, edges)| Self::live_keys(edges) == wanted)
            .map(|(source, _)| source.clone())
            .collect()
    }

    fn live_keys(edges: &[Edge]) -> HashSet<Vec<[i64; 3]>> {
        edges
            .iter()
            .filter_map(|edge| describe_edge(edge.clone()).map(|edge| edge.key))
            .collect()
    }
}

/// Merge the coplanar faces a boolean leaves behind.
///
/// A fuse or a cut imprints every contact curve onto the faces it touches, so a
/// wall flush with the plate it stands on splits that plate's face along the
/// wall's outline and both halves keep the shared boundary. Those imprint edges
/// are real topology — they reach STEP, CAM and every selector — while
/// describing a surface that is flat across them. `UnifySameDomain` welds the
/// faces back together, and the arcs of a rim that a face split had chopped up
/// with them: the bracket loses 16 edges, the timing pulley 280.
///
/// Called *after* `blend_seam`, never before. A blend fillets the edge
/// handles the boolean reported as new, and unifying first invalidates them.
/// How far a built thread's volume may read from its closed form, relative.
/// Every ISO coarse size M2 to M20, 1 to 20 turns, both hands, read within
/// 3e-6; a boolean that dropped a piece reads 16% or more.
const THREAD_VOLUME_TOLERANCE: f64 = 2e-5;

/// An ISO basic-profile thread from `from` to `to`, centred on the Z axis.
///
/// The construction and why it is this one are in docs/GOTCHAS.md, "Threads":
/// the tooth is swept along a helix of one edge per turn, the core cylinder
/// spans exactly the swept height, and the ends are squared by cutting two
/// boxes. A core shorter than the sweep, or a common with a cylinder in place
/// of the boxes, returns valid closed solids of the wrong volume.
///
/// A countersink is part of the core, so the tooth is fused once: two cones
/// fused onto the threaded core gave a cutter that measured right and cut a
/// box whose surface did not close. A chamfer is a ring cut last.
fn build_thread(form: &ThreadForm, from: f64, to: f64, bottom: ThreadEnd, top: ThreadEnd) -> Result<Shape> {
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
fn flared_core(form: &ThreadForm, (from, to): (f64, f64), (z0, z1): (f64, f64), bottom: ThreadEnd, top: ThreadEnd) -> Vec<DVec3> {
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
fn turned_about_z(outline: &[DVec3]) -> Result<Shape> {
    let edges: Vec<Edge> = (0..outline.len())
        .map(|i| Edge::segment(outline[i], outline[(i + 1) % outline.len()]))
        .collect();
    let turned = Wire::from_edges(&edges).to_face().revolve(DVec3::ZERO, DVec3::Z, None);
    facing_outward(Shape::from(turned), &|| "the cone at the thread's end".to_string())
}

fn unified(mut shape: Shape) -> Shape {
    shape.clean();
    shape
}

/// `unified`, with every name followed through the merge. The faces a fuse
/// leaves coplanar are merged here, after the boolean whose history the
/// lineage already read, and a tag on one of them used to end at this line.
fn unified_tracked(shape: Shape, lineage: EdgeLineage) -> (Shape, EdgeLineage) {
    let unification = shape.into_unified();
    let lineage = lineage.through_unify(&unification);
    (unification.shape, lineage)
}

/// Run OpenCASCADE's healing pass over a blend result, under
/// `PARCAD_HEAL=<max_tolerance_mm>`.
///
/// A diagnostic, not a feature. Healing is allowed to move geometry, so whether
/// it is acceptable here is a question about the measured volume afterwards, not
/// about whether the validity check goes green.
fn heal_probe(shape: &mut Shape, what: &str) {
    let Ok(raw) = std::env::var("PARCAD_HEAL") else {
        return;
    };
    let Ok(max_tol) = raw.parse::<f64>() else {
        return;
    };
    breadcrumb(&format!("healing {what} with max tolerance {max_tol} mm"));
    *shape = shape.healed(1.0e-7, max_tol);
    validity_probe(&format!("{what} after healing"), shape);
}

/// Ask OpenCASCADE to validate a shape, as a breadcrumb, under
/// `PARCAD_CHECK_VALIDITY=1` (`=exact` for the slow per-point checks).
///
/// A diagnostic, not a gate: it exists to answer whether a blend that reports
/// `IsDone() == true` and then will not mesh is handing back a B-rep OpenCASCADE
/// itself considers invalid, or a valid one its mesher cannot cope with. Those
/// are different bugs in different parts of the kernel.
fn validity_probe(what: &str, shape: &Shape) {
    let Ok(mode) = std::env::var("PARCAD_CHECK_VALIDITY") else {
        return;
    };
    if mode == "0" {
        return;
    }
    match shape.check_validity(mode == "exact") {
        Ok(()) => breadcrumb(&format!("valid: {what}")),
        Err(report) => {
            let faults: Vec<&str> = report.lines().collect();
            breadcrumb(&format!("INVALID: {what} — {} faults", faults.len()));
            for line in faults.iter().take(40) {
                breadcrumb(&format!("  {line}"));
            }
        }
    }
}

/// Where a built shape runs into itself, as a clause for a refusal, or `None`
/// when no face, edge or corner of it meets another except through one they
/// share. `BRepCheck_Analyzer` judges each face against its own boundary and
/// passes a solid whose faces cross; `BOPAlgo_CheckerSI` intersects them as a
/// boolean would (docs/VALIDITY_CHECKS.md). With `since`, only what changed
/// from that shape is asked — the faces an operation made or trimmed, against
/// the faces near them. A check that cannot finish is a refusal too: nothing
/// else can vouch for the shape.
fn self_crossing(shape: &Shape, since: Option<&Shape>) -> Option<String> {
    let started = std::time::Instant::now();
    let found = match since {
        None => shape.self_interference(0.0, 1),
        Some(before) => shape.self_interference_since(before, 0.0, 1),
    };
    breadcrumb(&format!(
        "self-intersection check{} in {:.1} ms: {}",
        if since.is_some() { " of changed faces" } else { "" },
        started.elapsed().as_secs_f64() * 1000.0,
        found.as_ref().map_or("clear".to_string(), |f| format!("{} pair(s)", f.pairs))
    ));
    let found = found?;
    let place = found
        .meetings
        .first()
        .and_then(|m| m.at)
        .map(|p| format!(" near ({:.3}, {:.3}, {:.3})", p.x, p.y, p.z))
        .unwrap_or_default();
    Some(if found.pairs == 0 {
        format!("the kernel's self-intersection check could not finish on it{place}, so nothing shows its surface is sound")
    } else {
        let kinds = found
            .meetings
            .first()
            .map(|m| {
                let article = |kind: &str| if kind.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" };
                if m.kinds.1 == "itself" {
                    format!("{} {} crosses itself", article(&m.kinds.0), m.kinds.0)
                } else {
                    format!("{} {} meets {} {}", article(&m.kinds.0), m.kinds.0, article(&m.kinds.1), m.kinds.1)
                }
            })
            .unwrap_or_else(|| "two of its faces meet".to_string());
        format!(
            "its surface runs into itself{place} ({kinds}{}), so it bounds no single solid; the kernel's self-intersection check caught it, which OpenCASCADE's validity check need not, and its volume, mesh and export are all wrong",
            if found.pairs > 1 { format!("; {} such places", found.pairs) } else { String::new() }
        )
    })
}

/// `shape` with every solid in it facing outward, or a refusal naming `what`.
///
/// The sign of the volume alone is not a test of this: a walled smooth loft
/// came back inside out and passed it with every other gate. A solid is held
/// to a point outside it classifying outside, its outer shell enclosing a
/// positive volume and its voids negative ones; one that fails is rebuilt with
/// its shells turned, measured again, and refused if it still fails.
fn facing_outward(shape: Shape, what: &dyn Fn() -> String) -> Result<Shape> {
    let faults = shape.orientation_faults();
    if faults.is_empty() {
        return Ok(shape);
    }
    breadcrumb(&format!("{} came back inside out: {}; turning it", what(), faults.join("; ")));
    let turned = shape.turned_outward();
    let left = turned.orientation_faults();
    if left.is_empty() {
        return Ok(turned);
    }
    bail!(
        "{} came back inside out, and could not be turned right side out: {}. A later boolean would \
         read it as everything but the part, and every measurement of it is wrong. Please report the script",
        what(),
        left.join("; ")
    );
}

/// Refuse a finished body that does not face outward, whatever made it; the
/// operations known to turn solids are corrected where they run, by
/// [`facing_outward`]. The worker's evaluation reads the same fact off the
/// mesh it makes anyway (`serve::measure`); probes and fit checks, which make
/// none, ask here.
pub fn check_finished(shape: &Shape, who: &str) -> Result<()> {
    let faults = shape.orientation_faults();
    if faults.is_empty() {
        return Ok(());
    }
    bail!(
        "the finished {who} is inside out: {}. OpenCASCADE's validity check passes such a solid, but \
         every measurement of it is of everything but the part, so it is refused. No operation is \
         known to leave a solid this way unchecked; please report the script",
        faults.join("; ")
    );
}

/// Post-conditions on a blend, checked where the operation still has a name.
///
/// `{ blend }` reaches the same builder as `.fillet()` and inherited none of its
/// post-conditions, so it returned what the treatment path had refused since the
/// 14.95 mm box. Both checks are needed and neither subsumes the other: on the
/// defect that motivated them (the tangent pinch, since fixed in the vendored
/// kernel and held down by `tangent-blend` and `tangent-blend-retainer`),
/// containment caught the 20 mm form, which breached the bounding box by
/// 0.23 mm, and only `BRepCheck_Analyzer` caught the retainer form, where the
/// same defect stayed inside it.
///
/// The analyzer costs ~3 ms against a 167 ms retainer build, which is why it is
/// a gate here rather than the opt-in `validity_probe` it grew out of.
fn check_blend(
    what: &str,
    radius: f64,
    before: (DVec3, DVec3),
    shape: &Shape,
) -> Result<()> {
    let slip = growth_slip(before, bbox(shape));
    if slip > SLIP_TOLERANCE_MM {
        bail!(
            "{what} blends by {radius} mm, and the kernel returned a shape reaching \
             {slip:.2} mm outside the solid it started from. A blend fills the concavity \
             a union leaves and rounds the convexity a cut leaves; neither can push the \
             part outward, so this result is wrong rather than merely surprising. Reduce \
             the radius, or union without a blend and treat the seam edges you want"
        );
    }

    if let Err(report) = shape.check_validity(false) {
        let faults: Vec<&str> = report.lines().collect();
        let shown: Vec<&str> = faults.iter().take(6).copied().collect();
        let more = faults.len().saturating_sub(shown.len());
        bail!(
            "{what} blends by {radius} mm, and OpenCASCADE reported the result done while \
             its own checker rejects it — {} fault(s):\n  {}{}\nThis is the kernel \
             returning a surface that will not close, so the solid cannot be printed, \
             exported or measured. The known trigger of this class — a blend ending \
             against a face its boss is exactly tangent to — is fixed by a vendored \
             kernel patch and builds today, so this failure is one the corpus has not \
             met. A small clearance between the touching faces is worth trying; the \
             dependable way out is to build the round as geometry — union a torus, or \
             cut with the complement of one — which is exact, not an approximation. \
             Please also report the script. See docs/GOTCHAS.md",
            faults.len(),
            shown.join("\n  "),
            if more > 0 {
                format!("\n  ... and {more} more")
            } else {
                String::new()
            },
        );
    }
    Ok(())
}

/// One treatment attempt, held to the standard a suggestion must meet: it
/// builds, it stays inside the solid it started from, OpenCASCADE's own
/// checker accepts the result, and no face it made runs into another. Non-mutating, so a caller can probe several
/// sizes against one input; the `Err` is the kernel's own words.
fn attempt_treatment(
    base: &Shape,
    edges: &[Edge],
    size: f64,
    kind: Treat,
    before: (DVec3, DVec3),
) -> Result<Shape, String> {
    let mut candidate = base.clone();
    let treatment = match kind {
        Treat::Chamfer => candidate.chamfer_edges_with_history(size, edges)?,
        Treat::Fillet(continuity) => candidate.fillet_edges_with_history(size, edges, continuity)?,
        Treat::Unequal(sides, legs) => {
            let mut treatment = candidate.chamfer_edges_unequal_with_history(size, legs.at(size), &sides.pairs())?;
            if let Some(fault) = legs.fault(size, &sides.measured(&mut treatment, &candidate)) {
                return Err(fault);
            }
            treatment
        }
    };
    let slip = growth_slip(before, bbox(&candidate));
    if slip > SLIP_TOLERANCE_MM {
        return Err(format!(
            "the result reaches {slip:.2} mm outside the solid it started from"
        ));
    }
    candidate
        .check_validity(false)
        .map_err(|report| format!("the checker rejects it: {} fault(s)", report.lines().count()))?;
    if let Some(crossing) = self_crossing(&candidate, Some(&treatment.input())) {
        return Err(crossing);
    }
    Ok(candidate)
}

/// What a bounded search below a failed treatment size measured.
struct ProbedRepair {
    /// The largest size that actually built and passed [`attempt_treatment`]'s
    /// checks. Never interpolated: this exact value was constructed.
    built: Option<f64>,
    /// The smallest size measured to fail — the failed request, or a probe.
    ceiling: f64,
    /// How far down the probes reached.
    floor: f64,
    tried: usize,
}

/// Bisect below a failed fillet or chamfer size for the largest one that
/// builds, so the refusal can name a value instead of leaving the caller to
/// rediscover it by whole evaluations. Runs only on the failure path, which
/// has already cost more than these probes will; five probes bound it, and the
/// worker's deadline still covers a probe that spins. The breadcrumb carries
/// the original failure so a probe that dies keeps it named.
/// Which edge treatment a probe rebuilds: the one that failed.
#[derive(Clone, Copy)]
enum Treat<'a> {
    Fillet(BlendContinuity),
    Chamfer,
    /// A chamfer with unequal legs, on the sides its distance was resolved to.
    Unequal(&'a ChamferSides, UnequalLegs),
}

fn probe_below(
    base: &Shape,
    edges: &[Edge],
    failed: f64,
    kind: Treat,
    before: (DVec3, DVec3),
    stage: &str,
) -> ProbedRepair {
    let mut lo = 0.0f64;
    let mut hi = failed;
    let mut floor = failed;
    let mut tried = 0;
    for _ in 0..5 {
        // Two decimals, so the number reported is exactly the number probed.
        let size = ((lo + hi) * 50.0).round() / 100.0;
        if size <= lo || size >= hi {
            break;
        }
        breadcrumb(&format!("{stage}: {failed} mm failed; probing {size} mm"));
        tried += 1;
        floor = floor.min(size);
        match attempt_treatment(base, edges, size, kind, before) {
            Ok(_) => lo = size,
            Err(why) => {
                breadcrumb(&format!("{stage}: {size} mm refused: {why}"));
                hi = size;
            }
        }
    }
    ProbedRepair {
        built: (lo > 0.0).then_some(lo),
        ceiling: hi,
        floor,
        tried,
    }
}

/// The measured sentence of a treatment refusal.
///
/// Explicit about which direction each number is wrong in, the way
/// `measure_wall_thickness`'s caveat is: a suggested value was rebuilt and
/// checked, the untried interval is named as untried, and when nothing built
/// the dead end is named rather than left to be rediscovered.
fn repair_sentence(probe: &ProbedRepair, place: &str, noun: &str, write: &str) -> String {
    match probe.built {
        Some(built) => format!(
            " Largest {noun} measured to build on {place}: {built} mm — rebuilt and \
             checked, not an estimate; {write}. Between {built} and {} mm is untried.",
            probe.ceiling
        ),
        None if probe.tried > 0 => format!(
            " No {noun} built on {place}: {} probed below it, down to {} mm, and every \
             one failed, so a smaller {noun} is measured not to be the fix.",
            probe.tried, probe.floor
        ),
        None => String::new(),
    }
}

/// A measured observation about a seam that would not blend, when there is one.
///
/// Tangent contact is read from the kernel's own refusal: ChFi3d answers a seam
/// with no corner to roll along — two solids meeting exactly face-on — with
/// "no suitable edges". A multi-way junction is read from the seam itself: a
/// vertex where three or more seam edges converge is several members meeting
/// at one point, whose corner the rolling-ball treatment often cannot solve.
fn seam_observation(reason: &str, seam: &[Edge]) -> String {
    if reason.contains("no suitable edges") {
        return " The solids meet face-on along this seam, which leaves no corner for a \
                 fillet to roll along — overlap them by a few millimetres instead of \
                 letting them touch exactly, or drop the blend and treat selected edges. \
                 See docs/GOTCHAS.md."
            .into();
    }
    let mut incident: BTreeMap<[i64; 3], (usize, DVec3)> = BTreeMap::new();
    let mut seen = HashSet::new();
    for edge in seam {
        let Some(described) = describe_edge(edge.clone()) else {
            continue;
        };
        if !seen.insert(described.key) {
            continue;
        }
        let (start, end) = (edge.start_point(), edge.end_point());
        if (end - start).length_squared() <= 1e-16 {
            continue;
        }
        for point in [start, end] {
            incident.entry(vertex_key(point)).or_insert((0, point)).0 += 1;
        }
    }
    match incident.into_values().filter(|(n, _)| *n >= 3).max_by_key(|(n, _)| *n) {
        Some((ways, at)) => format!(
            " The seam branches {ways} ways at ({:.1}, {:.1}, {:.1}) — several members \
             converge there, a corner a blend often cannot solve at any radius; burying \
             the junction deeper inside one member is the usual way out.",
            at.x, at.y, at.z
        ),
        None => String::new(),
    }
}

/// Which boolean made the seam. A cut's seam is two loops whenever the tool
/// goes through — every through-hole has a rim on each face — so only a
/// union's second loop is evidence of a member sticking out where it should
/// not.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SeamOf {
    Union,
    Cut,
}

/// The seam's closed loops, each as the bounding box of its sampled points.
///
/// Edges are joined into loops by shared endpoints; a closed edge such as a
/// full circle is a loop of its own. The explorer can hand the same edge over
/// twice, and the endpoint join folds the copy into its loop.
fn seam_loops(seam: &[Edge]) -> Vec<(DVec3, DVec3)> {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut parent: Vec<usize> = (0..seam.len()).collect();
    let mut boxes: Vec<Option<(DVec3, DVec3)>> = vec![None; seam.len()];
    let mut at_vertex: BTreeMap<[i64; 3], usize> = BTreeMap::new();
    for (i, edge) in seam.iter().enumerate() {
        let points: Vec<DVec3> = edge.approximation_segments().collect();
        let (Some(first), Some(last)) = (points.first().copied(), points.last().copied()) else {
            continue;
        };
        let lo = points.iter().fold(first, |a, p| a.min(*p));
        let hi = points.iter().fold(first, |a, p| a.max(*p));
        boxes[i] = Some((lo, hi));
        for point in [first, last] {
            match at_vertex.get(&vertex_key(point)) {
                Some(&j) => {
                    let (a, b) = (root(&mut parent, i), root(&mut parent, j));
                    parent[a] = b;
                }
                None => {
                    at_vertex.insert(vertex_key(point), i);
                }
            }
        }
    }
    let mut loops: BTreeMap<usize, (DVec3, DVec3)> = BTreeMap::new();
    for i in 0..seam.len() {
        let Some((lo, hi)) = boxes[i] else { continue };
        let r = root(&mut parent, i);
        let entry = loops.entry(r).or_insert((lo, hi));
        entry.0 = entry.0.min(lo);
        entry.1 = entry.1.max(hi);
    }
    loops.into_values().collect()
}

/// A union whose seam has two loops on parallel faces at different heights
/// has one member running through the other and out of its far side. The
/// blend must then round the stub outside as well, and a fillet cannot reach
/// past a stub's end — which is what caps the radius, whatever the seam that
/// was meant looks like. See docs/GOTCHAS.md, "A boss that pokes out of the
/// far face".
///
/// Two loops on one face — a tube's inner and outer rim, or two bosses in one
/// repeated tool — share their flat axis *and* their position on it, and say
/// nothing here. A seam on a curved face is not flat and says nothing either.
fn through_observation(seam: &[Edge]) -> String {
    const FLAT: f64 = 1e-3;
    let loops = seam_loops(seam);
    if loops.len() < 2 {
        return String::new();
    }
    let flat_axis = |lo: DVec3, hi: DVec3| (0..3).find(|&k| hi[k] - lo[k] < FLAT);
    let mut apart: Option<(DVec3, DVec3)> = None;
    'pairs: for (i, &(alo, ahi)) in loops.iter().enumerate() {
        for &(blo, bhi) in loops.iter().skip(i + 1) {
            let (Some(ka), Some(kb)) = (flat_axis(alo, ahi), flat_axis(blo, bhi)) else { continue };
            if ka == kb && (alo[ka] - blo[kb]).abs() > FLAT {
                apart = Some(((alo + ahi) * 0.5, (blo + bhi) * 0.5));
                break 'pairs;
            }
        }
    }
    let Some((a, b)) = apart else {
        return String::new();
    };
    format!(
        " The seam is {} separate loops, on parallel faces around ({:.1}, {:.1}, {:.1}) and \
         ({:.1}, {:.1}, {:.1}): one solid runs right through the other and out of its far face, \
         so the blend also has to round the stub left outside, and a fillet cannot reach past a \
         stub's end — that, not the seam you meant, is what caps the radius. A boss meant to end \
         inside the other solid should be placed so it does. See docs/GOTCHAS.md.",
        loops.len(),
        a.x, a.y, a.z, b.x, b.y, b.z
    )
}

/// Fillet the seam a boolean created, or refuse with a measured way out.
/// Fillet the seam a boolean just made, carrying every name through the
/// fillet the way an authored treatment does. Names used to stop here: a
/// blended union dropped its lineage, so `plate` and `wall` had no faces
/// left on the bracket and every tag extent on it read as unlocated.
fn blend_seam(
    joined: &Shape,
    seam: &[Edge],
    lineage: EdgeLineage,
    radius: f64,
    what: &str,
    stage: &str,
    seam_of: SeamOf,
) -> Result<(Shape, EdgeLineage)> {
    validity_probe(&format!("{stage} before blend"), joined);
    let before = bbox(joined);
    let mut built = joined.clone();
    let mut treatment = match built.fillet_edges_with_history(radius, seam, BlendContinuity::Tangent) {
        Ok(treatment) => treatment,
        Err(reason) => bail!(
            "{what} blends by {radius} mm, and OpenCASCADE could not build the \
             fillet ({reason}).{observed}{through}{measured}",
            observed = seam_observation(&reason, seam),
            through = if seam_of == SeamOf::Union {
                through_observation(seam)
            } else {
                String::new()
            },
            measured = repair_sentence(
                &probe_below(joined, seam, radius, Treat::Fillet(BlendContinuity::Tangent), before, stage),
                "this seam",
                "radius",
                "write that as the blend",
            ),
        ),
    };
    validity_probe(&format!("{stage} after blend {radius}"), &built);
    heal_probe(&mut built, stage);
    if let Err(refusal) = check_blend(what, radius, before, &built) {
        bail!(
            "{refusal}\n{}",
            repair_sentence(
                &probe_below(joined, seam, radius, Treat::Fillet(BlendContinuity::Tangent), before, stage),
                "this seam",
                "radius",
                "write that as the blend",
            )
            .trim_start()
        );
    }
    if let Some(crossing) = self_crossing(&built, Some(&treatment.input())) {
        bail!(
            "{what} blends by {radius} mm, and {crossing}. The round is wider than the room it has: a neighbouring face, wall or other round is closer to the seam than the radius. Reduce the radius, move the solids apart, or build the round as geometry.{}",
            repair_sentence(
                &probe_below(joined, seam, radius, Treat::Fillet(BlendContinuity::Tangent), before, stage),
                "this seam",
                "radius",
                "write that as the blend",
            )
        );
    }
    let lineage = lineage.through_treatment(&mut treatment, &built, None);
    Ok((built, lineage))
}

/// What a boolean made of one input face: its pieces, itself where the
/// boolean left it alone, nothing where it removed it.
fn evolved_face(face: &Face, result: &BooleanShape) -> Vec<Face> {
    let modified = result.modified_face(face);
    if modified.is_empty() && !result.is_deleted_face(face) {
        vec![face.clone()]
    } else {
        modified
    }
}

fn evolve_edges(edges: Vec<Edge>, result: &BooleanShape) -> Vec<Edge> {
    edges
        .into_iter()
        .flat_map(|edge| {
            let modified = result.modified(&edge);
            if modified.is_empty() && !result.is_deleted(&edge) {
                vec![edge]
            } else {
                modified
            }
        })
        .collect()
}

fn extrema(edges: &[SelectableEdge]) -> ([f64; 3], [f64; 3]) {
    extrema_of(edges.iter())
}

fn extrema_of<'a>(edges: impl Iterator<Item = &'a SelectableEdge>) -> ([f64; 3], [f64; 3]) {
    let mut maxima = [f64::NEG_INFINITY; 3];
    let mut minima = [f64::INFINITY; 3];
    for edge in edges {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            let component = component(edge.centre, axis);
            maxima[axis.component()] = maxima[axis.component()].max(component);
            minima[axis.component()] = minima[axis.component()].min(component);
        }
    }
    (minima, maxima)
}

fn vertex_extrema(vertices: &[SelectableVertex]) -> ([f64; 3], [f64; 3]) {
    let mut maxima = [f64::NEG_INFINITY; 3];
    let mut minima = [f64::INFINITY; 3];
    for vertex in vertices {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            let component = component(vertex.point, axis);
            maxima[axis.component()] = maxima[axis.component()].max(component);
            minima[axis.component()] = minima[axis.component()].min(component);
        }
    }
    (minima, maxima)
}

const EXTREME_TOLERANCE_MM: f64 = 1e-5;
const PARALLEL_TOLERANCE: f64 = 1.0 - 1e-6;

fn matches_extrema(
    edge: &SelectableEdge,
    query: &EdgeExtrema,
    minima: [f64; 3],
    maxima: [f64; 3],
) -> bool {
    [query.x, query.y, query.z]
        .into_iter()
        .enumerate()
        .all(|(component_index, extreme)| match extreme {
            None => true,
            Some(Extreme::Min) => {
                (edge.centre[component_index] - minima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
            Some(Extreme::Max) => {
                (edge.centre[component_index] - maxima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
        })
}

fn matches_vertex_extrema(
    vertex: &SelectableVertex,
    query: &EdgeExtrema,
    minima: [f64; 3],
    maxima: [f64; 3],
) -> bool {
    [query.x, query.y, query.z]
        .into_iter()
        .enumerate()
        .all(|(component_index, extreme)| match extreme {
            None => true,
            Some(Extreme::Min) => {
                (vertex.point[component_index] - minima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
            Some(Extreme::Max) => {
                (vertex.point[component_index] - maxima[component_index]).abs()
                    <= EXTREME_TOLERANCE_MM
            }
        })
}

/// An inner circular boundary has a neighbouring wall face whose outward
/// normal points back toward the circle centre. An outside cylindrical boss has
/// the opposite relation. This is the material-side fact that distinguishes a
/// hole rim from any other circle beside the same top face.
fn is_hole_rim(edge: &SelectableEdge) -> bool {
    let Some(circle) = edge.circle else {
        return false;
    };
    if !circle.closed {
        return false;
    }

    edge.adjacent_faces.iter().any(|face| {
        let radial = face.at - circle.centre;
        let in_plane = radial - circle.normal * radial.dot(circle.normal);
        in_plane.length_squared() > 1e-16
            && face.normal.dot(in_plane.normalize()) <= -PARALLEL_TOLERANCE
    })
}

/// A closed circular edge whose wall faces its centre: one end of a round
/// hole, or a step in one.
pub(crate) struct HoleRim {
    pub(crate) centre: DVec3,
    pub(crate) axis: DVec3,
    pub(crate) radius: f64,
}

/// Every hole rim of `shape`: the edges `role: "hole"` selects.
pub(crate) fn hole_rims(shape: &Shape) -> Result<Vec<HoleRim>> {
    Ok(selectable_edges(shape)?
        .iter()
        .filter(|edge| is_hole_rim(edge))
        .filter_map(|edge| edge.circle.as_ref())
        .map(|circle| HoleRim { centre: circle.centre, axis: circle.normal, radius: circle.radius })
        .collect())
}

fn select_edges(
    shape: &Shape,
    selector: &EdgeSelector,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableEdge>> {
    let edges = selectable_edges(shape)?;
    if edges.is_empty() {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable edges");
    }

    let (minima, maxima) = extrema(&edges);
    let any_free = edges.iter().any(|e| e.free);

    let selected: Vec<SelectableEdge> = match selector {
        EdgeSelector::Directional(source) => {
            let terms = parse_edge_selector(source).map_err(|e| {
                anyhow::anyhow!("node {id} ({label}) has invalid edge selector {source:?}: {e}")
            })?;
            edges
                .into_iter()
                .filter(|edge| {
                    terms.iter().all(|term| match *term {
                        EdgeSelectorTerm::Parallel(axis) => {
                            edge.direction.is_some_and(|direction| {
                                direction.dot(axis_vector(axis)).abs() >= PARALLEL_TOLERANCE
                            })
                        }
                        EdgeSelectorTerm::Max(axis) => {
                            (component(edge.centre, axis) - maxima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                        EdgeSelectorTerm::Min(axis) => {
                            (component(edge.centre, axis) - minima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                    })
                })
                .collect()
        }
        EdgeSelector::Query(query) => {
            if query.is_empty() {
                bail!(
                    "node {id} ({label}) has an empty edge query; specify generatedBy, curve, adjacentTo, at, dihedral, parallel, longerThan, on, between, or not"
                );
            }
            query.validate().map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
            let generated_by = query
                .generated_by
                .as_deref()
                .map(|source| lineage.keys(source))
                .transpose()?;
            let not_generated_by = query
                .not
                .as_ref()
                .and_then(|not| not.generated_by.as_deref())
                .map(|source| lineage.keys(source))
                .transpose()?;
            let named = query.named_features();
            let face_tags = if named.is_empty() {
                None
            } else {
                for name in &named {
                    if !lineage.faces_by_source.contains_key(*name) {
                        let known: Vec<&str> =
                            lineage.faces_by_source.keys().map(String::as_str).collect();
                        bail!(
                            "node {id} ({label}) selector names the feature {name:?}, which has no \
                             live faces here. A tag names the faces of the node it is on; they \
                             survive booleans, fillets, chamfers and rigid motions, and a name \
                             carried into an offset, a shell or an intersection is lost there, \
                             though that node's own tag still names its result. Features with \
                             faces at this point: {}",
                            if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                        );
                    }
                }
                Some(lineage.face_tags())
            };
            select_query(
                edges,
                query,
                minima,
                maxima,
                generated_by.as_ref(),
                not_generated_by.as_ref(),
                face_tags.as_ref(),
            )
        }
    };

    if selected.is_empty() {
        if matches!(selector, EdgeSelector::Query(q) if q.role == Some(EdgeRole::Boundary)) {
            bail!(
                "node {id} ({label}) selects free edges with {{ role: \"boundary\" }}, and none matched{}. A free edge is the edge of a surface, bordered by one face; a closed solid has none",
                if any_free { " the rest of the query" } else { ": this shape has no free edge" }
            );
        }
        bail!(
            "node {id} ({label}) selector {selector} matched no edges. \
             Inspect the current B-rep edges and refine the selector, for example \
             >Z and >Y and |X or {{ curve: \"circle\", role: \"hole\", \
             adjacentTo: {{ faceNormal: \"+z\" }} }}"
        );
    }
    Ok(selected)
}

fn select_query(
    edges: Vec<SelectableEdge>,
    query: &EdgeQuery,
    minima: [f64; 3],
    maxima: [f64; 3],
    generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    not_generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    face_tags: Option<&HashMap<FaceKey, Vec<String>>>,
) -> Vec<SelectableEdge> {
    let kept = matches_query(&edges, query, minima, maxima, generated_by, not_generated_by, face_tags);
    edges.into_iter().zip(kept).filter(|(_, keep)| *keep).map(|(edge, _)| edge).collect()
}

/// Which of these edges the query matches, by position.
///
/// The borrowing half of [`select_query`]: a `not` is the same query machinery
/// run over the same edges, and an edge is not cloneable, so the answer is a
/// mask rather than a list.
fn matches_query(
    edges: &[SelectableEdge],
    query: &EdgeQuery,
    minima: [f64; 3],
    maxima: [f64; 3],
    generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    not_generated_by: Option<&HashSet<Vec<[i64; 3]>>>,
    face_tags: Option<&HashMap<FaceKey, Vec<String>>>,
) -> Vec<bool> {
    let tags_of = |face: &AdjacentFaceInfo| -> &[String] {
        face_tags
            .and_then(|tags| tags.get(&face.face_key))
            .map_or(&[], Vec::as_slice)
    };
    // Everything but the extrema first: with `on`, the extremes are the
    // feature's own, so they are measured over what survives the other terms.
    let scoped = query.on.is_some();
    let mut kept: Vec<bool> = edges
        .iter()
        .map(|edge| {
            let on_matches = query.on.as_ref().is_none_or(|names| {
                edge.adjacent_faces.iter().any(|face| {
                    tags_of(face)
                        .iter()
                        .any(|tag| names.iter().any(|name| name == tag))
                })
            });
            let between_matches = query.between.as_ref().is_none_or(|[a, b]| {
                let has = |face: &AdjacentFaceInfo, name: &str| {
                    tags_of(face).iter().any(|tag| tag == name)
                };
                edge.adjacent_faces.iter().enumerate().any(|(i, first)| {
                    edge.adjacent_faces
                        .iter()
                        .enumerate()
                        .any(|(j, second)| i != j && has(first, a) && has(second, b))
                })
            });
            on_matches && between_matches
        })
        .collect();
    // Subtracted before the extrema are taken, so `at` picks among what
    // survives: `{ at: { z: "max" }, not: { parallel: "z" } }` is the highest
    // of the edges that are left, not the highest edge if it happens to
    // survive. One level deep, so this recursion is never deeper than one.
    if let Some(not) = &query.not {
        let removed = matches_query(edges, not, minima, maxima, not_generated_by, None, face_tags);
        for (keep, remove) in kept.iter_mut().zip(removed) {
            *keep &= !remove;
        }
    }
    let (minima, maxima) = if scoped {
        let surviving: Vec<&SelectableEdge> =
            edges.iter().zip(&kept).filter(|(_, keep)| **keep).map(|(edge, _)| edge).collect();
        extrema_of(surviving.into_iter())
    } else {
        (minima, maxima)
    };
    for (edge, keep) in edges.iter().zip(kept.iter_mut()).filter(|(_, keep)| **keep) {
        let curve_matches = match query.curve {
            None => true,
            Some(CurveKind::Line) => edge.curve == EdgeCurveKind::Line,
            Some(CurveKind::Circle) => edge.curve == EdgeCurveKind::Circle,
            Some(CurveKind::Spline) => edge.curve == EdgeCurveKind::Other,
        };
        let role_matches = match query.role {
            None => true,
            Some(EdgeRole::Hole) => is_hole_rim(edge),
            Some(EdgeRole::Boundary) => edge.free,
        };
        let adjacent_matches = query.adjacent_to.is_none_or(|adjacent| {
            let wanted = axis_direction_vector(adjacent.face_normal);
            edge.adjacent_faces
                .iter()
                .any(|face| face.normal.dot(wanted) >= PARALLEL_TOLERANCE)
        });
        let extrema_matches = query
            .at
            .as_ref()
            .is_none_or(|at| matches_extrema(edge, at, minima, maxima));
        let provenance_matches = generated_by
            .is_none_or(|keys| edge.piece_keys.iter().all(|key| keys.contains(key)));
        let dihedral_matches = query
            .dihedral
            .is_none_or(|wanted| edge.dihedral == Some(wanted));
        let parallel_matches = query.parallel.is_none_or(|axis| {
            edge.direction.is_some_and(|direction| {
                direction.dot(axis_vector(axis)).abs() >= PARALLEL_TOLERANCE
            })
        });
        let length_matches = query.longer_than.is_none_or(|least| edge.length >= least);
        *keep = curve_matches
            && role_matches
            && adjacent_matches
            && extrema_matches
            && provenance_matches
            && dihedral_matches
            && parallel_matches
            && length_matches;
    }
    kept
}

fn check_edge_expectation(
    expectation: EdgeExpectation,
    matched: &[SelectableEdge],
    left_out: usize,
    selector: &EdgeSelector,
    id: NodeId,
    label: &str,
) -> Result<()> {
    let actual = matched.len();
    if let Some(failure) = expectation.failure(actual, "edge") {
        let left = if left_out > 0 {
            format!(
                " ({left_out} tangent-continuous edge(s) left out: a treatment skips them \
                 unless asked with dihedral: \"smooth\")"
            )
        } else {
            String::new()
        };
        bail!(
            "node {id} ({label}) selector {selector} {failure}{left}. \
             The model's topology changed; inspect the current edges and update the selector or expectation. \
             The edges matched, shortest first:{}",
            list_edges(matched, 12),
        );
    }
    Ok(())
}

fn select_vertices(
    shape: &Shape,
    selector: &VertexSelector,
    id: NodeId,
    label: &str,
) -> Result<Vec<SelectableVertex>> {
    let vertices = selectable_vertices(shape)?;
    if vertices.is_empty() {
        bail!("node {id} ({label}) cannot select {selector}: the shape has no usable corner vertices");
    }
    let (minima, maxima) = vertex_extrema(&vertices);
    let selected: Vec<SelectableVertex> = match selector {
        VertexSelector::Directional(source) => {
            let terms = parse_vertex_selector(source).map_err(|e| {
                anyhow::anyhow!("node {id} ({label}) has invalid vertex selector {source:?}: {e}")
            })?;
            vertices
                .into_iter()
                .filter(|vertex| {
                    terms.iter().all(|term| match *term {
                        EdgeSelectorTerm::Max(axis) => {
                            (component(vertex.point, axis) - maxima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                        EdgeSelectorTerm::Min(axis) => {
                            (component(vertex.point, axis) - minima[axis.component()]).abs()
                                <= EXTREME_TOLERANCE_MM
                        }
                        EdgeSelectorTerm::Parallel(_) => false,
                    })
                })
                .collect()
        }
        VertexSelector::Query(VertexQuery { at }) => {
            let Some(at) = at else {
                bail!("node {id} ({label}) has an empty vertex query; specify at");
            };
            if at.is_empty() {
                bail!("node {id} ({label}) has an empty vertex query; specify at");
            }
            vertices
                .into_iter()
                .filter(|vertex| matches_vertex_extrema(vertex, at, minima, maxima))
                .collect()
        }
    };
    if selected.is_empty() {
        bail!(
            "node {id} ({label}) vertex selector {selector} matched no corner vertices. \
             Inspect the current B-rep vertices and refine the selector, for example >X and >Y and >Z"
        );
    }
    Ok(selected)
}

fn check_vertex_expectation(
    expectation: EdgeExpectation,
    actual: usize,
    selector: &VertexSelector,
    id: NodeId,
    label: &str,
) -> Result<()> {
    if let Some(failure) = expectation.failure(actual, "vertex") {
        bail!(
            "node {id} ({label}) vertex selector {selector} {failure}. \
             The model's topology changed; inspect the current vertices and update the selector or expectation",
        );
    }
    Ok(())
}

fn select_edge_target(
    shape: &Shape,
    target: &EdgeTarget,
    lineage: &EdgeLineage,
    id: NodeId,
    label: &str,
) -> Result<ResolvedEdgeTarget> {
    match target {
        EdgeTarget::Edges { selector, expect } => {
            let selected = select_edges(shape, selector, lineage, id, label)?;
            // A tangent-continuous edge is the boundary an earlier fillet
            // left: the faces already meet without a corner, and a rolling
            // ball has nothing to build on there. It
            // was the commonest way a cosmetic pass failed, with a message
            // that named only a count. Left out unless asked for by name.
            let asked_smooth = matches!(
                selector,
                EdgeSelector::Query(query) if query.dihedral == Some(Dihedral::Smooth)
            );
            let (kept, smooth): (Vec<SelectableEdge>, Vec<SelectableEdge>) = selected
                .into_iter()
                .partition(|edge| asked_smooth || edge.dihedral != Some(Dihedral::Smooth));
            if kept.is_empty() {
                bail!(
                    "node {id} ({label}) selector {selector} matched {} edge(s), and every \
                     one is tangent-continuous — the boundary an earlier fillet leaves, \
                     where the faces already meet without a corner — so there is nothing \
                     to round or chamfer. Select the sharp edges \
                     instead, or ask for these with dihedral: \"smooth\". The edges, \
                     shortest first:{}",
                    smooth.len(),
                    list_edges(&smooth, 6),
                );
            }
            if let Some(expectation) = expect {
                check_edge_expectation(*expectation, &kept, smooth.len(), selector, id, label)?;
            }
            let corners = |dihedral| kept.iter().filter(|edge| edge.dihedral == Some(dihedral)).count();
            let report = TreatmentEdges {
                node: id,
                edges: kept.len(),
                convex: corners(Dihedral::Convex),
                concave: corners(Dihedral::Concave),
                before_cuts: Vec::new(),
            };
            Ok(ResolvedEdgeTarget {
                edges: kept.into_iter().flat_map(|edge| edge.edges).collect(),
                vertices: Vec::new(),
                report,
            })
        }
        EdgeTarget::Vertices { vertices, expect } => {
            let selected = select_vertices(shape, vertices, id, label)?;
            if let Some(expectation) = expect {
                check_vertex_expectation(*expectation, selected.len(), vertices, id, label)?;
            }
            // What `.vertices(…).expect({ count })` counts, so the count can be pasted into it.
            let corners = selected.len();
            let mut seen = HashSet::new();
            let vertices = selected.iter().map(|vertex| vertex.point).collect();
            let edges: Vec<Edge> = selected
                .into_iter()
                .flat_map(|vertex| vertex.incident)
                .filter(|edge| {
                    describe_edge(edge.clone())
                        .is_some_and(|described| seen.insert(described.key))
                })
                .collect();
            // Each incident edge's kind, off the logical edge it is a piece of, so a corner
            // where a seam meets an outside edge carries `mixed_corners` as an edge selection does.
            let logical = selectable_edges(shape)?;
            let mut kinds: HashMap<Vec<[i64; 3]>, Option<Dihedral>> = HashMap::new();
            for edge in &edges {
                let Some(piece) = describe_edge(edge.clone()) else { continue };
                if let Some(whole) = logical.iter().find(|whole| whole.piece_keys.contains(&piece.key)) {
                    kinds.insert(whole.key.clone(), whole.dihedral);
                }
            }
            let kind = |wanted| kinds.values().filter(|kind| **kind == Some(wanted)).count();
            let report = TreatmentEdges {
                node: id,
                edges: corners,
                convex: kind(Dihedral::Convex),
                concave: kind(Dihedral::Concave),
                before_cuts: Vec::new(),
            };
            Ok(ResolvedEdgeTarget { edges, vertices, report })
        }
    }
}

/// Resolve the pre-treatment B-rep edges for one fillet or chamfer.
///
/// This intentionally rebuilds only the treatment's child. Once a fillet or
/// chamfer has run, its input edges may have been replaced, so asking the final
/// shape for `edge@…` would be a topology guess rather than an exact preview.
pub struct TargetGeometry {
    pub edges: Vec<EdgeCurve>,
    pub vertices: Vec<TargetVertex>,
    /// One instance's counts, as `.expect` and the reply's `edges` count them:
    /// `edges` above holds a curve per kernel piece, for every instance.
    pub edge_count: usize,
    pub vertex_count: usize,
    /// Tags that currently select exactly this edge set. See
    /// [`EdgeLineage::equivalent_sources`].
    pub provenance: Vec<String>,
}

pub fn inspect_edge_target(doc: &Doc, id: NodeId) -> Result<TargetGeometry> {
    doc.topo_order()?;
    let node = doc.node(id)?;
    let label = node.tag.as_deref().unwrap_or("untagged");
    let (child, target) = match &node.op {
        Op::Fillet { child, target, .. } | Op::Chamfer { child, target, .. } => (child, target),
        _ => bail!("node {id} ({label}) is not a selected-edge treatment"),
    };

    let solid = build_node(doc, *child, DVec3::ZERO)?;
    let selected = select_edge_target(&solid.shape, target, &solid.lineage, id, label)?;
    let transforms = target_transforms(doc, id)?;
    let several_instances = transforms.len() > 1;
    let mut edges = Vec::new();
    let mut vertices = Vec::new();
    for (instance, transform) in transforms.into_iter().enumerate() {
        for (index, edge) in selected.edges.iter().enumerate() {
            let points = edge
                .approximation_segments()
                .map(|point| transform.point(point))
                .collect();
            let Some(mut curve) = edge_curve(points) else {
                continue;
            };
            curve.id = if several_instances {
                format!("target@{id}.{instance}.{index}")
            } else {
                format!("target@{id}.{index}")
            };
            edges.push(curve);
        }
        for (index, point) in selected.vertices.iter().enumerate() {
            vertices.push(TargetVertex {
                id: if several_instances {
                    format!("target-vertex@{id}.{instance}.{index}")
                } else {
                    format!("target-vertex@{id}.{index}")
                },
                point: transform.point(*point),
            });
        }
    }
    Ok(TargetGeometry {
        edges,
        vertices,
        edge_count: selected.report.edges,
        vertex_count: selected.vertices.len(),
        provenance: solid.lineage.equivalent_sources(&selected.edges),
    })
}

/// A model-space transform accumulated from the graph root down to a node.
///
/// The treatment itself resolves its edges in its own local coordinates. The
/// preview has to apply its parent transforms afterward so a rounded part that
/// is placed or reused appears exactly where the viewport shows it.
#[derive(Clone, Copy)]
struct TargetTransform {
    linear: DMat3,
    translation: DVec3,
}

impl TargetTransform {
    const IDENTITY: Self = Self {
        linear: DMat3::IDENTITY,
        translation: DVec3::ZERO,
    };

    fn after_translation(self, by: DVec3) -> Self {
        Self {
            linear: self.linear,
            translation: self.translation + self.linear * by,
        }
    }

    fn after_linear(self, linear: DMat3) -> Self {
        Self {
            linear: self.linear * linear,
            translation: self.translation,
        }
    }

    fn point(self, point: DVec3) -> [f32; 3] {
        let point = self.linear * point + self.translation;
        [point.x as f32, point.y as f32, point.z as f32]
    }
}

/// Every final-model placement of a graph node.
///
/// A DAG node can be reused under several parents, so this is deliberately a
/// list rather than one parent walk. Geometric operations that preserve the
/// node's coordinate system simply recurse; only transforms alter the matrix.
fn target_transforms(doc: &Doc, target: NodeId) -> Result<Vec<TargetTransform>> {
    fn visit(
        doc: &Doc,
        current: NodeId,
        target: NodeId,
        transform: TargetTransform,
        out: &mut Vec<TargetTransform>,
    ) -> Result<()> {
        if current == target {
            out.push(transform);
            return Ok(());
        }

        match &doc.node(current)?.op {
            Op::Translate { child, by } => visit(
                doc,
                *child,
                target,
                transform.after_translation(v(*by)),
                out,
            ),
            Op::Rotate {
                child,
                axis,
                degrees,
            } => {
                let axis = v(*axis);
                if axis.length_squared() < 1e-18 {
                    bail!("node {current} rotates about a zero-length axis");
                }
                visit(
                    doc,
                    *child,
                    target,
                    transform.after_linear(DMat3::from_axis_angle(
                        axis.normalize(),
                        degrees.to_radians(),
                    )),
                    out,
                )
            }
            Op::Scale { child, by } => visit(
                doc,
                *child,
                target,
                transform.after_linear(DMat3::from_diagonal(v(*by))),
                out,
            ),
            _ => {
                for child in doc.children_of(current)? {
                    visit(doc, child, target, transform, out)?;
                }
                Ok(())
            }
        }
    }

    let mut transforms = Vec::new();
    visit(
        doc,
        doc.root,
        target,
        TargetTransform::IDENTITY,
        &mut transforms,
    )?;
    if transforms.is_empty() {
        bail!("node {target} is not reachable from the document root");
    }
    Ok(transforms)
}

/// Build the finished solid.
pub fn build(doc: &Doc) -> Result<Shape> {
    // Reject cycles and dangling references before touching the kernel, where
    // the same mistakes would be far less survivable.
    doc.topo_order()?;
    let shape = build_node(doc, doc.root, DVec3::ZERO)?.shape;
    validity_probe("final shape", &shape);
    check_finished(&shape, "part")?;
    Ok(shape)
}

/// Lay `reference` against `doc` and measure how they sit: the volume they
/// share, and when they share none, the least distance between them.
pub fn check_fit(doc: &Doc, reference: &Doc) -> Result<crate::protocol::FitReport> {
    doc.topo_order()?;
    reference.topo_order()?;
    breadcrumb("building the part");
    let part = build_node(doc, doc.root, DVec3::ZERO)?.shape;
    check_finished(&part, "part")?;
    breadcrumb("building the reference");
    let other = in_document(reference, || build_node(reference, reference.root, DVec3::ZERO))?.shape;
    for (who, shape) in [("the part", &part), ("the reference", &other)] {
        if kind_of(shape)? != Kind::Solid {
            bail!(
                "{who} is a surface, and a fit is measured between solids: there is no volume to interfere. Thicken it first — .thicken(t) — to check how the made part fits"
            );
        }
    }
    check_finished(&other, "reference")?;
    // The boxes first, on the 0.01 mm mesh they have always been read off, and the fit measured after as it always was.
    let (p0, p1) = bbox(&part);
    let (r0, r1) = bbox(&other);
    let mut fit = fit_between(&part, &other)?;
    fit.part_bounds = [p0.to_array(), p1.to_array()];
    fit.reference_bounds = [r0.to_array(), r1.to_array()];
    Ok(fit)
}

/// How two exact solids sit against each other. The measurement behind
/// [`check_fit`], and behind the pairwise report of a part in several bodies.
pub fn fit_between(part: &Shape, other: &Shape) -> Result<crate::protocol::FitReport> {
    Ok(fit_measured(part, other, false, false)?.0)
}

/// [`fit_between`] for two shapes [`clear_by_at_least`] has put apart: the
/// same report, without the boolean that would find nothing shared.
pub fn fit_apart(part: &Shape, other: &Shape) -> Result<crate::protocol::FitReport> {
    Ok(fit_measured(part, other, true, false)?.0)
}

/// [`fit_between`], and where the two interfere as a round body sunk into a
/// round hole, that seat, read off the solid the fit already intersected.
pub fn fit_seated(part: &Shape, other: &Shape) -> Result<(crate::protocol::FitReport, Option<crate::press_fit::Seat>)> {
    fit_measured(part, other, false, true)
}

/// What a bound on a body's distance from another reads of it: a box that
/// holds each of its faces, and what proves it holds none of the other.
#[derive(Clone)]
pub struct Outline {
    whole: Option<(DVec3, DVec3)>,
    /// Empty when a face has no extent, which bounds nothing.
    faces: Vec<(DVec3, DVec3)>,
    holds: Holds,
}

#[derive(Clone)]
enum Holds {
    /// A surface, which shares no volume: only its distance is measured.
    Nothing,
    /// One solid, by a point on each of its shells.
    Shells(Vec<DVec3>),
    /// Several solids, or a shell with no vertex: nothing here proves what it holds.
    Unproven,
}

impl Outline {
    pub fn of(shape: &Shape) -> Result<Self> {
        let faces: Option<Vec<_>> = shape.faces().map(|face| Shape::from(face).bounds_enclosing()).collect();
        let holds = match kind_of(shape)? {
            Kind::Surface => Holds::Nothing,
            _ if shape.single_solid().is_none() => Holds::Unproven,
            _ => shape.shell_points().into_iter().collect::<Option<Vec<_>>>().map_or(Holds::Unproven, Holds::Shells),
        };
        Ok(Self { whole: shape.bounds_enclosing(), faces: faces.unwrap_or_default(), holds })
    }
}

/// The least the two can be apart, mm, from their outlines: the gap between
/// the nearest two face boxes, once neither is shown to hold the other. Zero
/// where that is not shown, or where they could touch.
///
/// Two solids whose faces are apart share volume only if one holds a shell
/// of the other, and a shell clear of a boundary is wholly on one side of
/// it, so one point of each shell, classified, settles it.
pub fn clear_by_at_least(first: (&Shape, &Outline), second: (&Shape, &Outline)) -> f64 {
    let ((a, of_a), (b, of_b)) = (first, second);
    let gap = of_a
        .faces
        .iter()
        .flat_map(|f| of_b.faces.iter().map(move |g| box_gap(*f, *g)))
        .fold(f64::INFINITY, f64::min);
    if !gap.is_finite() || gap <= MISS_GAP_MM + ENCLOSING_SLACK_MM {
        return 0.0;
    }
    let all_outside = |points: &[DVec3], shape: &Shape, outline: &Outline| {
        points.iter().all(|p| {
            let within = outline.whole.is_some_and(|(lo, hi)| p.cmpge(lo).all() && p.cmple(hi).all());
            !within || shape.classify_point(*p, CLASSIFY_TOLERANCE_MM) == PointState::Outside
        })
    };
    match (&of_a.holds, &of_b.holds) {
        (Holds::Nothing, _) | (_, Holds::Nothing) => gap,
        _ if boxes_apart(of_a.whole, of_b.whole, 0.0) => gap,
        (Holds::Shells(in_a), Holds::Shells(in_b)) if all_outside(in_a, b, of_b) && all_outside(in_b, a, of_a) => gap,
        _ => 0.0,
    }
}

/// `Precision::Confusion()`: a shell point is further than any bound that
/// settles a pair from the boundary it is classified against.
const CLASSIFY_TOLERANCE_MM: f64 = 1e-7;

/// The least distance between a point of one box and a point of the other.
pub(crate) fn box_gap((a0, a1): (DVec3, DVec3), (b0, b1): (DVec3, DVec3)) -> f64 {
    (b0 - a1).max(a0 - b1).max(DVec3::ZERO).length()
}

fn fit_measured(part: &Shape, other: &Shape, apart: bool, seated: bool) -> Result<(crate::protocol::FitReport, Option<crate::press_fit::Seat>)> {
    let surfaces = [kind_of(part)?, kind_of(other)?];
    if surfaces.contains(&Kind::Surface) {
        // A surface has no volume to share: it is clear of the other body,
        // touches it, or passes through it, which splitting it shows.
        breadcrumb("measuring a surface against a body");
        let Some((distance, on_part, on_other)) = part.least_distance_to(other) else {
            bail!("the kernel could not measure the distance between the two bodies");
        };
        let verdict = if distance > 1e-6 {
            "clear"
        } else {
            let (surface, tool) = if surfaces[0] == Kind::Surface { (part, other) } else { (other, part) };
            let before = surface.faces().count();
            match surface.split_by(tool) {
                Ok((split, _)) if split.faces().count() > before => "crossing",
                _ => "touching",
            }
        };
        let report = crate::protocol::FitReport {
            verdict: verdict.to_owned(),
            interference_mm3: 0.0,
            clearance_mm: Some(distance),
            closest_mm: Some([on_part.to_array(), on_other.to_array()]),
            depth_mm: None,
            deepest_mm: None,
            contact_mm2: None,
            contact_patches: None,
            contact_center_mm: None,
            gap_mm: None,
            gap_at_mm: None,
            part_bounds: [[0.0; 3]; 2],
            reference_bounds: [[0.0; 3]; 2],
        };
        return Ok((report, None));
    }

    // Two solids whose boxes are apart share no volume, and the boolean that
    // would say so was 1.9 s of a 24-body part's 300 pairs.
    let common = if apart || Reach::of(part).apart_from(&Reach::of(other)) {
        None
    } else {
        breadcrumb("intersecting the two");
        let mut common = AdHocShape(part.clone());
        common.intersect(other);
        Some(common.0)
    };
    let interference = match &common {
        Some(common) if common.faces().count() > 0 => common.signed_volume().abs(),
        _ => 0.0,
    };

    let (verdict, clearance, closest) = if interference > 1e-6 {
        ("interfering", None, None)
    } else {
        breadcrumb("measuring the clearance");
        match part.least_distance_to(other) {
            Some((distance, on_part, on_other)) => (
                if distance <= 1e-6 { "touching" } else { "clear" },
                Some(distance),
                Some([on_part.to_array(), on_other.to_array()]),
            ),
            None => bail!(
                "the two solids do not overlap, and the kernel could not measure the \
                 distance between them"
            ),
        }
    };
    // A verdict is half an answer: a volume read as a depth calls a 2 µm graze
    // retention, and `touching` is returned alike for a seated face and a
    // corner. See docs/COIN_HOLDER_REVIEW.md §2.3.
    let (depth_mm, deepest_mm) = match verdict {
        "interfering" => {
            breadcrumb("measuring how deep the overlap goes");
            match common.as_ref().and_then(crate::perceive::deepest_inside) {
                Some((depth, at)) => (Some(depth), Some(at.to_array())),
                None => (None, None),
            }
        }
        _ => (None, None),
    };
    let (contact, gap) = match verdict {
        "touching" => {
            breadcrumb("measuring where the two touch");
            let contact = crate::perceive::contact_between(part, other);
            breadcrumb("measuring the gap beside the contact");
            (Some(contact), crate::perceive::gap_beside_contact(part, other))
        }
        _ => (None, None),
    };
    let seat = match (&common, verdict) {
        (Some(common), "interfering") if seated => {
            breadcrumb("reading a press fit off the overlap");
            crate::press_fit::seat(part, other, common)
        }
        _ => None,
    };
    let report = crate::protocol::FitReport {
        verdict: verdict.to_owned(),
        interference_mm3: interference,
        clearance_mm: clearance,
        closest_mm: closest,
        depth_mm,
        deepest_mm,
        contact_mm2: contact.map(|(area, _, _)| area),
        contact_patches: contact.map(|(_, patches, _)| patches),
        contact_center_mm: contact.map(|(_, _, centre)| centre.to_array()),
        gap_mm: gap.map(|(mm, _, _)| mm),
        gap_at_mm: gap.map(|(_, on_part, on_other)| [on_part.to_array(), on_other.to_array()]),
        part_bounds: [[0.0; 3]; 2],
        reference_bounds: [[0.0; 3]; 2],
    };
    Ok((report, seat))
}

/// A finished part: the shape the worker meshes and exports, and when the
/// script returned several bodies, each of them on its own as well.
pub struct BuiltPart {
    /// The whole part — one solid, or a compound of every body.
    pub shape: Shape,
    /// Ephemeral ownership of treatment-generated edges, keyed by exact curve.
    ///
    /// The keys describe curves in this one evaluation. They let the desktop
    /// focus an authored fillet or chamfer after a viewport click; they are
    /// never accepted as graph input, and disappear when the model is rebuilt.
    pub treatment_owners: BTreeMap<Vec<[i64; 3]>, NodeId>,
    /// What each treatment's selector resolved to, by node.
    pub treatment_edges: BTreeMap<NodeId, TreatmentEdges>,
    /// Each named body, in the order the script named them. Empty for a
    /// one-solid part, whose body is `shape`.
    pub bodies: Vec<BuiltBody>,
    /// What every tag names on each body's finished surface, one entry per
    /// body in `bodies`' order, or exactly one for a one-solid part. This is
    /// the lineage handed out: the faces the kernel's own history says a tag
    /// still owns, which is what a region map, a tag extent and a ray
    /// crossing's `surface_of` are read from.
    pub names: Vec<NamedFaces>,
    /// Each body's build key, in `names`' order: what its subtree is, which
    /// is what the worker keeps a body's measurement under. `None` when no
    /// build cache is installed.
    pub keys: Vec<Option<String>>,
    /// Every cut that took material from a named feature besides its
    /// target, each naming its body for a part in several.
    pub collisions: Vec<Collision>,
}

/// One named body of a [`BuiltPart`], built on its own.
pub struct BuiltBody {
    pub name: String,
    pub shape: Shape,
    /// See `parcad_core::graph::NamedBody::reference`: measured against the
    /// part and drawn, never part of `BuiltPart::shape`.
    pub reference: bool,
}

/// Every tag's live faces on one finished body, in the order the tags were
/// authored (node order), each name once. A tag with no faces left is
/// present with an empty list, so "unlocated" is a fact the reader can state.
pub struct NamedFaces {
    /// Which nodes made each face, in the body's own face numbering: one
    /// chain per maker, from the node that made the face up through every op
    /// since to the body's root.
    pub made_by: Vec<Vec<Vec<u32>>>,
    pub tags: Vec<(String, Vec<Face>)>,
    /// For each tag, the tags that outrank it on a face both carry: the
    /// names written on a move, turn, scale or mirror whose input it is
    /// inside. Such a transform produced a copy, and the copy's own name is
    /// the one nearest the node that produced its faces.
    pub outranked_by: HashMap<String, HashSet<String>>,
    /// Every screw thread by its node: its tooth's depth, mm.
    pub thread_depths: HashMap<u32, f64>,
    /// Every scale by its node: its factor, NaN for one that is not uniform.
    pub scales: HashMap<u32, f64>,
}

impl NamedFaces {
    fn of(doc: &Doc, lineage: &EdgeLineage) -> Self {
        let mut seen = HashSet::new();
        let tags = doc
            .tags()
            .into_iter()
            .filter(|(_, name)| seen.insert(name.to_string()))
            .map(|(_, name)| {
                (
                    name.to_owned(),
                    lineage
                        .faces_by_source
                        .get(name)
                        .cloned()
                        .unwrap_or_default(),
                )
            })
            .collect();
        let mut thread_depths = HashMap::new();
        let mut scales = HashMap::new();
        for (id, node) in (0u32..).zip(&doc.nodes) {
            match &node.op {
                Op::Thread { diameter, pitch, shift, hand, .. } => {
                    let form = ThreadForm { diameter: *diameter, pitch: *pitch, shift: *shift, hand: *hand };
                    thread_depths.insert(id, form.depth());
                }
                Op::Scale { by, .. } => {
                    let uniform = by.x.abs() == by.y.abs() && by.y.abs() == by.z.abs();
                    scales.insert(id, if uniform { by.x.abs() } else { f64::NAN });
                }
                _ => {}
            }
        }
        Self {
            made_by: lineage.makers.chains(),
            tags,
            outranked_by: copy_names(doc),
            thread_depths,
            scales,
        }
    }
}

/// Which tags a tagged transform outranks: every tag inside its input. Only
/// a tag on the transform itself counts, so `cylinder(..).tag("bore").at(..)`
/// inside a tagged body stays `bore` — the placement names nothing.
fn copy_names(doc: &Doc) -> HashMap<String, HashSet<String>> {
    let mut outranked_by: HashMap<String, HashSet<String>> = HashMap::new();
    for (id, node) in doc.nodes.iter().enumerate() {
        let Some(copy) = node.tag.as_deref() else {
            continue;
        };
        let (Op::Translate { child, .. }
        | Op::Rotate { child, .. }
        | Op::Scale { child, .. }
        | Op::Mirror { child, .. }) = &node.op
        else {
            continue;
        };
        let mut stack = vec![*child];
        let mut seen = HashSet::new();
        while let Some(inner) = stack.pop() {
            if inner == id || !seen.insert(inner) {
                continue;
            }
            if let Some(name) = doc.nodes.get(inner).and_then(|n| n.tag.as_deref()) {
                if name != copy {
                    outranked_by.entry(name.to_owned()).or_default().insert(copy.to_owned());
                }
            }
            stack.extend(doc.children_of(inner).unwrap_or_default());
        }
    }
    outranked_by
}

/// Build the finished part, keeping each named body apart from the compound
/// that carries them all.
pub fn build_part(doc: &Doc) -> Result<BuiltPart> {
    doc.topo_order()?;
    let Some(named) = doc.bodies() else {
        let built = build_node(doc, doc.root, DVec3::ZERO)?;
        validity_probe("final shape", &built.shape);
        return Ok(BuiltPart {
            names: vec![NamedFaces::of(doc, &built.lineage)],
            keys: vec![build_key(doc, doc.root)],
            shape: built.shape,
            treatment_owners: built.features.edge_owners(),
            treatment_edges: built.features.treatment_edges(),
            bodies: Vec::new(),
            collisions: built.collisions,
        });
    };
    let built = build_bodies(doc, named, DVec3::ZERO)?;
    let mut features = TreatmentFeatures::default();
    let mut bodies: Vec<BuiltBody> = Vec::with_capacity(built.len());
    let mut names = Vec::with_capacity(built.len());
    let mut collisions = Vec::new();
    for ((name, body), named) in built.into_iter().zip(named) {
        validity_probe(&format!("body {name}"), &body.shape);
        features.extend(body.features);
        names.push(NamedFaces::of(doc, &body.lineage));
        collisions.extend(body.collisions.into_iter().map(|mut c| {
            c.body = Some(name.clone());
            c
        }));
        bodies.push(BuiltBody { name, shape: body.shape, reference: named.reference });
    }
    Ok(BuiltPart {
        // The part is its own bodies: a reference is beside it, not in it.
        shape: compound_of(bodies.iter().filter(|b| !b.reference).map(|b| &b.shape)),
        treatment_owners: features.edge_owners(),
        treatment_edges: features.treatment_edges(),
        bodies,
        names,
        keys: named.iter().map(|body| build_key(doc, body.child)).collect(),
        collisions,
    })
}

pub fn build_with_treatment_edges(doc: &Doc) -> Result<(Shape, BTreeMap<Vec<[i64; 3]>, NodeId>)> {
    let part = build_part(doc)?;
    Ok((part.shape, part.treatment_owners))
}

/// Each body of an [`Op::Bodies`] root built on its own. Bodies share
/// nothing at build time: a tag in one is not a name the other can select by,
/// and an extremum in one is measured without the other in the frame.
fn build_bodies(
    doc: &Doc,
    bodies: &[parcad_core::graph::NamedBody],
    offset: DVec3,
) -> Result<Vec<(String, BuiltShape)>> {
    bodies
        .iter()
        .map(|body| {
            breadcrumb(&format!("body {} (node {})", body.name, body.child));
            Ok((body.name.clone(), build_node(doc, body.child, offset)?))
        })
        .collect()
}

/// One shape holding every body, so the whole part can be meshed, measured
/// against a reference and written to STEP as a single object — OCCT's STEP
/// writer turns a compound into one file with a solid per body.
fn compound_of<'a>(shapes: impl IntoIterator<Item = &'a Shape>) -> Shape {
    opencascade::primitives::Compound::from_shapes(shapes).into()
}

#[derive(Clone)]
struct BuiltShape {
    shape: Shape,
    lineage: EdgeLineage,
    features: TreatmentFeatures,
    /// Every cut under this node that took material from a feature besides
    /// its target, in this node's frame; see [`cut_collisions`].
    collisions: Vec<Collision>,
}

impl BuiltShape {
    fn untracked(shape: Shape) -> Self {
        Self {
            shape,
            lineage: EdgeLineage::default(),
            features: TreatmentFeatures::default(),
            collisions: Vec::new(),
        }
    }

    fn primitive(shape: Shape, tag: Option<&str>) -> Self {
        let lineage = EdgeLineage::primitive(&shape, tag);
        Self {
            shape,
            lineage,
            features: TreatmentFeatures::default(),
            collisions: Vec::new(),
        }
    }

    /// Give this node's result its own tag, on top of whatever names it
    /// carried in. A tag lands on the outermost node of a chain —
    /// `box(...).at(...).tag("low")` tags the translation — so a transform
    /// that only passed its child through lost every name authored that way.
    fn named(mut self, tag: Option<&str>) -> Self {
        if let Some(tag) = tag {
            self.lineage.by_source.entry(tag.to_owned()).or_default().extend(
                kernel_edges(&self.shape),
            );
            self.lineage
                .faces_by_source
                .entry(tag.to_owned())
                .or_default()
                .extend(self.shape.faces());
            self.lineage.solids_by_source.insert(tag.to_owned(), self.shape.clone());
            self.lineage = std::mem::take(&mut self.lineage).unique();
        }
        self
    }
}

impl BuiltShape {
    /// A cutter a print trick made for a hole, named by the hole's tags, so
    /// what it cuts is still that hole's.
    fn tool(shape: Shape, tags: &[String]) -> Self {
        let mut built = Self::primitive(shape, None);
        for tag in tags {
            built = built.named(Some(tag));
        }
        built
    }
}

/// Every face's tags, in the shape's own face order and nearest first;
/// empty when nothing is tagged.
fn face_tags_in_order(doc: &Doc, built: &BuiltShape) -> Vec<Vec<String>> {
    if built.lineage.faces_by_source.is_empty() {
        return Vec::new();
    }
    crate::perceive::face_tags(&built.shape, &NamedFaces::of(doc, &built.lineage))
}

/// Refuses a print trick's `on` naming a tag no face carries, listing those that do.
fn refuse_unknown_trick_tags(id: NodeId, label: &str, call: &str, on: &[String], solid: &BuiltShape) -> Result<()> {
    for tag in on {
        if tag.is_empty() {
            bail!("node {id} ({label}) {call} names a tag with no name; on names the tags on the holes' cutters");
        }
        if !solid.lineage.faces_by_source.contains_key(tag) {
            let known: Vec<&str> = solid.lineage.faces_by_source.keys().map(String::as_str).collect();
            bail!(
                "node {id} ({label}) {call} names {}, and no face here carries that tag. A tag names the faces of \
                 the node it is on; they survive booleans, fillets, chamfers and rigid motions, not an offset, a shell \
                 or an intersection. Tags with faces at this point: {}. Tag the hole's cutter where it is made: \
                 holeFor(\"M4\", 14, {{ through: true }}).tag({})",
                js_string(tag),
                if known.is_empty() { "none".to_owned() } else { known.join(", ") },
                js_string(tag)
            );
        }
    }
    Ok(())
}

/// A collision's places moved with the shape they are in.
fn moved_collisions(collisions: Vec<Collision>, transform: &dyn Fn(DVec3) -> DVec3) -> Vec<Collision> {
    collisions
        .into_iter()
        .map(|mut c| {
            let at = DVec3::from_array(c.at);
            let half = DVec3::from_array(c.extent_mm) * 0.5;
            let mut lo = DVec3::splat(f64::INFINITY);
            let mut hi = DVec3::splat(f64::NEG_INFINITY);
            for corner in 0..8 {
                let sign = DVec3::new(
                    if corner & 1 == 0 { -1.0 } else { 1.0 },
                    if corner & 2 == 0 { -1.0 } else { 1.0 },
                    if corner & 4 == 0 { -1.0 } else { 1.0 },
                );
                let moved = transform(at + half * sign);
                lo = lo.min(moved);
                hi = hi.max(moved);
            }
            c.at = ((lo + hi) * 0.5).to_array();
            c.extent_mm = (hi - lo).to_array();
            c
        })
        .collect()
}

/// A tag's node ids, and every node under each: which tags lie inside
/// which, so a name on a whole body does not repeat what its features say.
fn tag_subtrees(doc: &Doc) -> HashMap<String, HashSet<NodeId>> {
    let mut subtrees: HashMap<String, HashSet<NodeId>> = HashMap::new();
    for (id, tag) in doc.tags() {
        let under = subtrees.entry(tag.to_owned()).or_default();
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            if under.insert(n) {
                stack.extend(doc.children_of(n).unwrap_or_default());
            }
        }
    }
    subtrees
}

/// What a cut is called in a collision: its tool's tag, or the first tag
/// under the tool through its placements — `hole.tag("grille").at(..)` tags
/// the cylinder and cuts by the translation — then the cut's own tag, then
/// the tool's shape and node.
fn cut_name(doc: &Doc, cut: NodeId, tool: NodeId) -> String {
    let mut id = tool;
    loop {
        let Some(node) = doc.nodes.get(id) else { break };
        if let Some(tag) = &node.tag {
            return tag.clone();
        }
        match &node.op {
            Op::Translate { child, .. } | Op::Rotate { child, .. } | Op::Scale { child, .. } | Op::Mirror { child, .. } => {
                id = *child;
            }
            _ => break,
        }
    }
    if let Some(tag) = doc.nodes.get(cut).and_then(|n| n.tag.clone()) {
        return tag;
    }
    format!(
        "{} cut at node {tool}",
        doc.nodes.get(id).map(|n| op_phrase(&n.op)).unwrap_or_else(|| "a".to_owned())
    )
}

/// What each tool of a cut took from the named features of its base, beyond
/// the one it was for: the material the tool removed — the base's solid
/// intersected with the tool's — intersected again with the solid each
/// tagged node of the base built. Exact, on the B-rep, and any volume counts.
/// The feature that lost the most is the target; the rest are collisions. A
/// tag whose node encloses another hit tag's node is left out: `body`
/// contains `boss`, and "grille cuts body" says nothing "grille cuts boss"
/// does not. Skipped when fewer than two features' boxes meet the tool's.
fn cut_collisions(
    doc: &Doc,
    id: NodeId,
    tools: &[NodeId],
    material: &Shape,
    features: &BTreeMap<String, Shape>,
    cut_tools: &[CombinedTool],
) -> Vec<Collision> {
    const ANY_MM3: f64 = 1e-6;
    if features.len() < 2 {
        return Vec::new();
    }
    let boxes: Vec<(&String, &Shape, Reach)> =
        features.iter().map(|(tag, solid)| (tag, solid, Reach::of(solid))).collect();
    let subtrees = tag_subtrees(doc);
    let mut out = Vec::new();
    for (&t, tool) in tools.iter().zip(cut_tools) {
        let near: Vec<&(&String, &Shape, Reach)> =
            boxes.iter().filter(|(_, _, reach)| !reach.clear_of(&tool.reach)).collect();
        if near.len() < 2 {
            continue;
        }
        breadcrumb(&format!("node {id}: measuring what the cut by node {t} took from each feature"));
        let mut removed = AdHocShape(material.clone());
        removed.intersect(&tool.shape);
        if removed.0.signed_volume().abs() < ANY_MM3 {
            continue;
        }
        let mut hits: Vec<(&str, f64, (DVec3, DVec3))> = Vec::new();
        for (tag, solid, _) in near {
            let mut piece = AdHocShape(removed.0.clone());
            piece.intersect(solid);
            let volume = piece.0.signed_volume().abs();
            if volume < ANY_MM3 {
                continue;
            }
            let Some(bounds) = piece.0.bounds_optimal() else { continue };
            hits.push((tag.as_str(), volume, bounds));
        }
        // Innermost tags only.
        let names: Vec<&str> = hits.iter().map(|(tag, _, _)| *tag).collect();
        hits.retain(|(tag, _, _)| {
            let Some(under) = subtrees.get(*tag) else { return true };
            !names.iter().any(|other| {
                other != tag
                    && doc
                        .tags()
                        .iter()
                        .any(|(id, name)| name == other && under.contains(id) && !subtrees.get(*other).is_some_and(|u| u.contains(id) && u.len() >= under.len()))
            })
        });
        if hits.len() < 2 {
            continue;
        }
        let target = hits
            .iter()
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(tag, _, _)| tag.to_string())
            .expect("two or more hits");
        let cut = cut_name(doc, id, t);
        for (tag, volume, (lo, hi)) in hits {
            if tag == target {
                continue;
            }
            out.push(Collision {
                cut: cut.clone(),
                target: target.clone(),
                feature: tag.to_owned(),
                removed_mm3: volume,
                at: ((lo + hi) * 0.5).to_array(),
                extent_mm: (hi - lo).to_array(),
                body: None,
            });
        }
    }
    out
}

/// Exact result shapes generated by selected-edge treatments.
///
/// They are kept as shapes, rather than edge indexes, so an outer transform or
/// a later Boolean can either carry an unchanged edge through exactly or make
/// it disappear from the final lookup. No geometric nearest-edge guess is made.
///
/// Each record carries a chain from its treatment up through every node built
/// since, as a face's makers do: a node shared in the document a cached
/// subtree was built in can be two in the one that hits it, and only the
/// chain says which of them a record came up through.
#[derive(Default, Clone)]
struct TreatmentFeatures {
    generated: Vec<(Chain, Shape)>,
    /// What each treatment's selector resolved to: the count a reply
    /// reports beside the treatment, so `.expect({ count })` has a number to
    /// be written from, and the corners it spans.
    resolved: Vec<(Chain, TreatmentEdges)>,
}

impl TreatmentFeatures {
    fn extend(&mut self, other: Self) {
        self.generated.extend(other.generated);
        self.resolved.extend(other.resolved);
    }

    fn treatment_edges(&self) -> BTreeMap<NodeId, TreatmentEdges> {
        self.resolved.iter().map(|(_, resolved)| (resolved.node, resolved.clone())).collect()
    }

    /// Every record taken up through `nodes` in turn, by [`chain_through`].
    fn extended(self, nodes: &[NodeId]) -> Self {
        let mut above = HashMap::new();
        Self {
            generated: self.generated.into_iter().map(|(chain, shape)| (chain_through(&chain, nodes, &mut above), shape)).collect(),
            resolved: self.resolved.into_iter().map(|(chain, report)| (chain_through(&chain, nodes, &mut above), report)).collect(),
        }
    }

    /// A cached subtree's records in the ids of the document that hit it, or
    /// `None` where a chain or a cut a treatment was built before leaves the
    /// subtree.
    fn renumbered(&self, renumbering: &mut Renumbering) -> Option<Self> {
        let generated = self
            .generated
            .iter()
            .map(|(chain, shape)| Some((renumbering.chain(chain)?.0, shape.clone())))
            .collect::<Option<_>>()?;
        let resolved = self
            .resolved
            .iter()
            .map(|(chain, report)| {
                let (chain, at) = renumbering.chain(chain)?;
                // `before_cuts` is inner cut first, and the outermost is the treatment's child.
                let mut cut = at;
                let mut before_cuts = report
                    .before_cuts
                    .iter()
                    .rev()
                    .map(|&old| {
                        cut = renumbering.child(cut, old)?;
                        Some(renumbering.to[cut])
                    })
                    .collect::<Option<Vec<_>>>()?;
                before_cuts.reverse();
                Some((chain, TreatmentEdges { node: renumbering.to[at], before_cuts, ..report.clone() }))
            })
            .collect::<Option<_>>()?;
        Some(Self { generated, resolved })
    }

    fn add_resolved(&mut self, report: TreatmentEdges) {
        self.resolved.push((Rc::new(Link { node: report.node, below: None }), report));
    }

    fn add_generated(&mut self, node: NodeId, shapes: Vec<Shape>) {
        let made = Rc::new(Link { node, below: None });
        self.generated.extend(shapes.into_iter().map(|shape| (made.clone(), shape)));
    }

    fn rotated(self, origin: DVec3, axis: DVec3, radians: f64) -> Self {
        Self {
            generated: self
                .generated
                .into_iter()
                .map(|(chain, shape)| (chain, shape.rotated(origin, axis, radians)))
                .collect(),
            resolved: self.resolved,
        }
    }

    fn scaled_uniform(self, origin: DVec3, factor: f64) -> Self {
        Self {
            generated: self
                .generated
                .into_iter()
                .map(|(chain, shape)| (chain, shape.scaled_uniform(origin, factor)))
                .collect(),
            resolved: self.resolved,
        }
    }

    fn translated(self, by: DVec3) -> Self {
        Self {
            generated: self
                .generated
                .into_iter()
                .map(|(chain, shape)| (chain, shape.translated(by)))
                .collect(),
            resolved: self.resolved,
        }
    }

    fn edge_owners(&self) -> BTreeMap<Vec<[i64; 3]>, NodeId> {
        let mut owners = BTreeMap::new();
        for (chain, shape) in &self.generated {
            let node = chain.maker();
            for edge in shape.edges() {
                let points: Vec<DVec3> = edge.approximation_segments().collect();
                if points.len() >= 2 {
                    // Later feature entries intentionally win: if a second
                    // treatment consumes a first treatment's boundary, the
                    // visible replacement belongs to the later source call.
                    owners.insert(edge_key(&points), node);
                }
            }
        }
        owners
    }
}

/// Built subtrees kept from one build to the next, so an edit rebuilds what
/// it changed and the operations above it, and nothing beside it.
///
/// Keyed by what a subtree *is* — every op and tag in it, with child indices
/// replaced by the children's own keys so an inserted line elsewhere in the
/// script does not renumber it out of the cache — and by the translation
/// pushed down into it. A hit is a clone of the handles; OpenCASCADE never
/// mutates an operand, so a shape built once serves every later boolean, and
/// its lineage's faces and edges are the same sub-shapes a history will be
/// asked about. Entries the last few documents did not use are dropped
/// ([`BuildCache::keep`]), which bounds the cache at that many parts' worth of
/// what differs between them; asking again about one document drops nothing.
pub struct BuildCache {
    entries: HashMap<CacheKey, CacheEntry>,
    /// One per document, counted as the requests move from one to another.
    generation: u64,
    /// The document last built, by a digest of it.
    document: Option<u64>,
    /// How many documents back an entry may have been used last.
    keep: u64,
    /// What measuring the built bodies found, under the same keys.
    pub(crate) measures: crate::serve::MeasureCache,
}

type CacheKey = (String, [i64; 3]);

struct CacheEntry {
    built: BuiltShape,
    /// The subtree's node ids in pre-order, in the document it was built in.
    /// Every chain in `built` names nodes by these ids, and the key ignores
    /// them, so a hit in a renumbered document maps them across
    /// ([`Renumbering`]).
    ids: Vec<NodeId>,
    /// What building this subtree measured, re-reported on a hit as if it
    /// had been built again.
    measured: Measured,
    /// The generation that last built or reused this node.
    used: u64,
    /// The keys of the nodes built directly under it. A hit on a node is a
    /// use of everything beneath it, or the part below the root would age
    /// out while the root kept hitting and an edit at the root would rebuild
    /// it all.
    deps: Vec<CacheKey>,
}

/// Documents a worker keeps the geometry of while it holds little memory: a
/// part's variants are built one after another, and an edit comes back to each.
const DOCUMENTS_KEPT: u64 = 8;
/// And past [`ROOMY_UNDER_KB`], enough for an edit to find the part before it.
const DOCUMENTS_KEPT_WHEN_LARGE: u64 = 2;
/// What a worker may hold and still keep the longer history, KB: half of what
/// the host retires one at.
const ROOMY_UNDER_KB: u64 = 256 * 1024;

impl Default for BuildCache {
    fn default() -> Self {
        BuildCache { entries: HashMap::new(), generation: 0, document: None, keep: DOCUMENTS_KEPT_WHEN_LARGE, measures: Default::default() }
    }
}

impl BuildCache {
    /// How long a history to keep, from what the process holds now.
    pub fn keep_within(&mut self, held_kb: u64) {
        self.keep = if held_kb < ROOMY_UNDER_KB { DOCUMENTS_KEPT } else { DOCUMENTS_KEPT_WHEN_LARGE };
    }

    /// Turn to `doc`: one document older if it is not the one built last, and
    /// what the last few have not used is gone.
    fn turn_to(&mut self, doc: &Doc) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_vec(doc).unwrap_or_default().hash(&mut hasher);
        let document = Some(hasher.finish());
        if self.document == document {
            return;
        }
        self.document = document;
        self.generation += 1;
        let (generation, keep) = (self.generation, self.keep);
        self.entries.retain(|_, entry| generation - entry.used <= keep);
        self.measures.turn(keep);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The cache, the per-build memo of subtree keys, and a stack of the keys
/// built or reused under the node currently being built.
struct Reuse {
    cache: BuildCache,
    /// The document `memo` is indexed by, borrowed for as long as it is
    /// installed, so no other document can be at this address meanwhile.
    doc: *const Doc,
    memo: Vec<Option<String>>,
    under: Vec<Vec<CacheKey>>,
}

thread_local! {
    static REUSE: std::cell::RefCell<Option<Reuse>> = const { std::cell::RefCell::new(None) };
}

/// Run `build` with `cache` installed for every node it builds, the cache
/// first turned to `doc`: [`BuildCache::turn_to`].
pub fn with_reuse<T>(cache: &mut BuildCache, doc: &Doc, build: impl FnOnce() -> T) -> T {
    cache.turn_to(doc);
    let taken = std::mem::take(cache);
    REUSE.with(|slot| {
        *slot.borrow_mut() = Some(Reuse {
            cache: taken,
            doc,
            memo: vec![None; doc.nodes.len()],
            under: vec![Vec::new()],
        })
    });
    let out = build();
    *cache = REUSE
        .with(|slot| slot.borrow_mut().take())
        .expect("the cache installed above is still there")
        .cache;
    out
}

/// Run `build` with the installed cache serving `doc`, then give it back to
/// the document it served before. Outside this, a node of any document but
/// the one `with_reuse` was given is built without the cache.
fn in_document<T>(doc: &Doc, build: impl FnOnce() -> T) -> T {
    let outer = REUSE.with(|slot| {
        slot.borrow_mut().as_mut().map(|reuse| {
            (
                std::mem::replace(&mut reuse.doc, doc),
                std::mem::replace(&mut reuse.memo, vec![None; doc.nodes.len()]),
            )
        })
    });
    let out = build();
    if let Some((outer_doc, outer_memo)) = outer {
        REUSE.with(|slot| {
            if let Some(reuse) = slot.borrow_mut().as_mut() {
                reuse.doc = outer_doc;
                reuse.memo = outer_memo;
            }
        });
    }
    out
}

/// The key the installed cache holds node `id`'s subtree under, built at the
/// origin; `None` with no cache installed for `doc`.
fn build_key(doc: &Doc, id: NodeId) -> Option<String> {
    REUSE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let reuse = slot.as_mut().filter(|reuse| std::ptr::eq(reuse.doc, doc))?;
        doc.subtree_key(id, &mut reuse.memo).ok()
    })
}

/// Mark a hit node and everything beneath it as used this generation.
fn touch(cache: &mut BuildCache, key: &CacheKey) {
    let generation = cache.generation;
    let mut pending = vec![key.clone()];
    while let Some(key) = pending.pop() {
        let Some(entry) = cache.entries.get_mut(&key) else { continue };
        if entry.used == generation {
            continue;
        }
        entry.used = generation;
        pending.extend(entry.deps.iter().cloned());
    }
}

/// A subtree's node ids in pre-order, a shared node once per use: the same
/// walk `Doc::subtree_key` makes, so two subtrees with one key list their ids in
/// corresponding order.
fn subtree_ids(doc: &Doc, id: NodeId) -> Result<Vec<NodeId>> {
    let mut ids = vec![id];
    for child in doc.children_of(id)? {
        ids.extend(subtree_ids(doc, child)?);
    }
    Ok(ids)
}

/// For each entry of [`subtree_ids`], where in that list its parent is; the
/// root's is itself.
fn subtree_parents(doc: &Doc, id: NodeId) -> Result<Vec<usize>> {
    fn visit(doc: &Doc, id: NodeId, parent: usize, parents: &mut Vec<usize>) -> Result<()> {
        let at = parents.len();
        parents.push(parent);
        for child in doc.children_of(id)? {
            visit(doc, child, at, parents)?;
        }
        Ok(())
    }
    let mut parents = Vec::new();
    visit(doc, id, 0, &mut parents)?;
    Ok(parents)
}

/// A cached subtree's chains in the ids of the document that hit it.
///
/// A node the old document shared between two parents can be two nodes in
/// this one, and a map from old id to new sends both uses to one of them. A
/// chain is walked down from the subtree's root instead, parent to child,
/// because only its path says which copy it came up through.
struct Renumbering<'a> {
    root: NodeId,
    to: &'a [NodeId],
    child_at: HashMap<(usize, NodeId), usize>,
    walked: HashMap<*const Link, Option<(Chain, usize)>>,
}

impl<'a> Renumbering<'a> {
    /// `from` and `to` are the subtree's [`subtree_ids`] then and now, and
    /// `parents` its [`subtree_parents`].
    fn new(from: &[NodeId], to: &'a [NodeId], parents: &[usize]) -> Self {
        let mut child_at = HashMap::new();
        // A parent with one child twice keeps the first: no chain says which use it came up.
        for (at, (&parent, &old)) in parents.iter().zip(from).enumerate().skip(1) {
            child_at.entry((parent, old)).or_insert(at);
        }
        Self { root: from[0], to, child_at, walked: HashMap::new() }
    }

    /// Where in the subtree the child `old` of the entry at `at` is.
    fn child(&self, at: usize, old: NodeId) -> Option<usize> {
        self.child_at.get(&(at, old)).copied()
    }

    /// Where in the subtree each link of `chain` is, root first.
    fn path(&self, chain: &Chain) -> Option<Vec<usize>> {
        if chain.node != self.root {
            return None;
        }
        let mut path = vec![0];
        for link in std::iter::successors(chain.below.as_ref(), |link| link.below.as_ref()) {
            path.push(self.child(*path.last()?, link.node)?);
        }
        Some(path)
    }

    /// `chain`, sealed at the subtree's root, in this document's ids, and
    /// where in the subtree the node at its foot is.
    fn chain(&mut self, chain: &Chain) -> Option<(Chain, usize)> {
        if let Some(walked) = self.walked.get(&Rc::as_ptr(chain)) {
            return walked.clone();
        }
        let walked = self.path(chain).map(|path| {
            let mut below = None;
            for &at in path.iter().rev() {
                below = Some(Rc::new(Link { node: self.to[at], below }));
            }
            (below.expect("the path holds the subtree's root"), path[path.len() - 1])
        });
        self.walked.insert(Rc::as_ptr(chain), walked.clone());
        walked
    }
}

fn offset_key(offset: DVec3) -> [i64; 3] {
    [
        (offset.x * 1e6).round() as i64,
        (offset.y * 1e6).round() as i64,
        (offset.z * 1e6).round() as i64,
    ]
}

/// A sweep's spine as a wire, where it starts, its direction there, and the
/// box its points lie in.
fn sweep_spine_wire(spine: &SweepSpine, path: &[V3], id: NodeId, label: &str) -> Result<(Wire, DVec3, DVec3, (DVec3, DVec3))> {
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
fn profile_axes(tangent: DVec3, helix: bool) -> (DVec3, DVec3) {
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

/// Build one node, or take it from the installed cache when the same subtree
/// at the same offset was built before.
fn build_node(doc: &Doc, id: NodeId, offset: DVec3) -> Result<BuiltShape> {
    let key = REUSE.with(|slot| {
        let mut slot = slot.borrow_mut();
        // The memo is indexed by node id, and an id names a different
        // subtree in every other document.
        let Some(reuse) = slot.as_mut().filter(|reuse| std::ptr::eq(reuse.doc, doc)) else {
            return Ok::<_, anyhow::Error>(None);
        };
        Ok(Some((doc.subtree_key(id, &mut reuse.memo)?, offset_key(offset))))
    })?;
    let Some(key) = key else {
        return build_node_afresh(doc, id, offset);
    };
    let ids = subtree_ids(doc, id)?;
    let hit = REUSE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let reuse = slot.as_mut()?;
        let entry = reuse.cache.entries.get(&key)?;
        let mut built = entry.built.clone();
        if entry.ids != ids {
            let parents = subtree_parents(doc, id).ok()?;
            let mut renumbering = Renumbering::new(&entry.ids, &ids, &parents);
            let renumbered = built.features.renumbered(&mut renumbering).zip(built.lineage.makers.renumbered(&mut renumbering));
            let Some((features, makers)) = renumbered else {
                breadcrumb(&format!("node {id}: a chain in its cached build leaves the subtree, so it is built again"));
                return None;
            };
            built.features = features;
            built.lineage.makers = makers;
        }
        record(entry.measured);
        touch(&mut reuse.cache, &key);
        if let Some(frame) = reuse.under.last_mut() {
            frame.push(key.clone());
        }
        Some(built)
    });
    if let Some(built) = hit {
        breadcrumb(&format!("node {id} reused from the last build"));
        return Ok(built);
    }
    REUSE.with(|slot| {
        if let Some(reuse) = slot.borrow_mut().as_mut() {
            reuse.under.push(Vec::new());
        }
    });
    push_measured_frame();
    let built = build_node_afresh(doc, id, offset);
    let measured = pop_measured_frame();
    REUSE.with(|slot| {
        if let Some(reuse) = slot.borrow_mut().as_mut() {
            let deps = reuse.under.pop().unwrap_or_default();
            if let Ok(built) = &built {
                let generation = reuse.cache.generation;
                reuse.cache.entries.insert(
                    key.clone(),
                    CacheEntry {
                        built: built.clone(),
                        ids,
                        measured,
                        used: generation,
                        deps,
                    },
                );
                if let Some(frame) = reuse.under.last_mut() {
                    frame.push(key);
                }
            }
        }
    });
    built
}

/// How far clear of the material a cutter must lie to have missed it.
const MISS_GAP_MM: f64 = 1e-6;

/// How much further apart than [`MISS_GAP_MM`] two enclosing boxes must be to
/// settle that the tight ones are: `BoxOptimal` grows each face's box by
/// `Precision::Confusion()`, 1e-7 mm.
const ENCLOSING_SLACK_MM: f64 = 1e-5;

fn boxes_apart(a: Option<(DVec3, DVec3)>, b: Option<(DVec3, DVec3)>, gap: f64) -> bool {
    match (a, b) {
        (Some((a0, a1)), Some((b0, b1))) => a1.cmplt(b0 - gap).any() || b1.cmplt(a0 - gap).any(),
        _ => false,
    }
}

/// Where a shape reaches, for asking whether two are clear of each other. The
/// tight box of a spline surface is an optimisation over it — 5 s of a 14 s
/// build went there — so the enclosing box answers when it can and the tight
/// one is computed only for a pair it leaves open, once.
struct Reach {
    shape: Shape,
    enclosing: Option<(DVec3, DVec3)>,
    tight: std::cell::OnceCell<Option<(DVec3, DVec3)>>,
}

impl Reach {
    fn of(shape: &Shape) -> Self {
        Self { shape: shape.clone(), enclosing: shape.bounds_enclosing(), tight: std::cell::OnceCell::new() }
    }

    fn tight(&self) -> Option<(DVec3, DVec3)> {
        *self.tight.get_or_init(|| self.shape.bounds_optimal())
    }

    /// Whether the tight boxes are more than [`MISS_GAP_MM`] apart; a shape
    /// with no extent is clear of nothing.
    fn clear_of(&self, other: &Reach) -> bool {
        self.apart_from(other) || boxes_apart(self.tight(), other.tight(), MISS_GAP_MM)
    }

    /// Whether the enclosing boxes alone put the two apart: no point of one
    /// is within [`MISS_GAP_MM`] of the other.
    fn apart_from(&self, other: &Reach) -> bool {
        boxes_apart(self.enclosing, other.enclosing, MISS_GAP_MM + ENCLOSING_SLACK_MM)
    }
}

/// A union or cut of `base` with every one of `tools`, before unification.
struct Combined {
    shape: Shape,
    lineage: EdgeLineage,
    features: TreatmentFeatures,
    collisions: Vec<Collision>,
    /// Every edge the booleans created that is still on the result.
    seam: Vec<Edge>,
    tools: Vec<CombinedTool>,
    /// Every distinct error and warning the kernel raised along the way.
    alerts: Vec<String>,
}

struct CombinedTool {
    shape: Shape,
    reach: Reach,
    /// No face of this tool is on the result of the boolean it went into.
    vanished: bool,
}

/// Apply every tool, so that nothing about the result depends on the order
/// they were listed in; see docs/GOTCHAS.md, "A multi-tool cut is one cut".
///
/// Tools whose boxes are clear of each other go into one OCCT boolean, which
/// is many times faster than one boolean per tool. Tools that overlap go into
/// successive booleans: OCCT intersects the tools of one boolean with each
/// other too, and forty slots crossing at a centre took 70–140 s that way
/// against 2 s one at a time.
fn boolean_in_layers(base: BuiltShape, tools: Vec<BuiltShape>, cut: bool, tag: Option<&str>) -> Combined {
    let mut tools_out: Vec<CombinedTool> = tools
        .iter()
        .map(|t| CombinedTool { shape: t.shape.clone(), reach: Reach::of(&t.shape), vanished: false })
        .collect();
    let mut layers: Vec<Vec<usize>> = Vec::new();
    for (i, tool) in tools_out.iter().enumerate() {
        let clear_of = |j: &usize| tool.reach.clear_of(&tools_out[*j].reach);
        match layers.iter_mut().find(|layer| layer.iter().all(clear_of)) {
            Some(layer) => layer.push(i),
            None => layers.push(vec![i]),
        }
    }

    let mut shape = base.shape;
    let mut lineage = base.lineage;
    let mut features = base.features;
    let mut collisions = base.collisions;
    let mut seam: Vec<Edge> = Vec::new();
    let mut alerts: Vec<String> = Vec::new();
    let mut tools: Vec<Option<BuiltShape>> = tools.into_iter().map(Some).collect();
    for (k, layer) in layers.into_iter().enumerate() {
        // Merging split faces before the next boolean is what one boolean
        // per tool always did, and it keeps that boolean's face count down.
        if k > 0 {
            let unification = shape.into_unified();
            seam = seam
                .into_iter()
                .flat_map(|edge| {
                    let modified = unification.modified_edge(&edge);
                    if modified.is_empty() && !unification.is_deleted_edge(&edge) {
                        vec![edge]
                    } else {
                        modified
                    }
                })
                .collect();
            lineage = lineage.through_unify(&unification);
            shape = unification.shape;
        }
        let members: Vec<BuiltShape> = layer.iter().filter_map(|&i| tools[i].take()).collect();
        let shapes = members.iter().map(|m| &m.shape);
        let result = if cut {
            BooleanShape::cut_all(&shape, shapes)
        } else {
            BooleanShape::fuse_all(&shape, shapes)
        };
        for (&i, member) in layer.iter().zip(&members) {
            tools_out[i].vanished = member.shape.faces().all(|f| result.is_deleted_face(&f));
        }
        for alert in result.alerts().lines().map(str::trim).filter(|a| !a.is_empty()) {
            if !alerts.iter().any(|a| a == alert) {
                alerts.push(alert.to_owned());
            }
        }
        seam = evolve_edges(seam, &result);
        seam.extend(result.new_edges().cloned());
        seam = unique_edges(seam);
        let mut lineages = Vec::with_capacity(members.len());
        for member in members {
            features.extend(member.features);
            collisions.extend(member.collisions);
            lineages.push(member.lineage);
        }
        lineage = lineage.through_boolean_all(lineages, &result, tag, !cut);
        shape = result.shape;
    }
    Combined {
        shape,
        lineage,
        features,
        collisions,
        seam,
        tools: tools_out,
        alerts,
    }
}

/// Points a side each input face is sampled at to check a union kept it.
const KEPT_GRID: usize = 2;

/// How far outside a union's result a point of an input may read before the
/// input counts as lost: well above the kernel's tolerances, far below a solid.
const KEPT_TOLERANCE_MM: f64 = 1e-3;

/// Refuse a union whose result leaves out an input; see docs/GOTCHAS.md, "A union that drops solids".
fn require_inputs_kept(
    doc: &Doc,
    id: NodeId,
    label: &str,
    children: &[NodeId],
    inputs: &[Shape],
    result: &Shape,
    alerts: &[String],
) -> Result<()> {
    let mut lost: Vec<NodeId> = Vec::new();
    let mut first: Option<DVec3> = None;
    let mut outside = 0;
    let mut sampled = 0;
    // A point of an input that is on a face of the result is within the
    // tolerance of it, whatever a classifier says: only the rest are classified.
    let mut points: Vec<DVec3> = Vec::new();
    let mut ends: Vec<usize> = Vec::with_capacity(inputs.len());
    for input in inputs {
        let (off, grid) = input.face_grid_off(result, KEPT_GRID);
        sampled += grid;
        points.extend(off);
        ends.push(points.len());
    }
    // One classifier for every input: loading the result is most of a small input's cost.
    let states = result.classify_points(&points, KEPT_TOLERANCE_MM);
    let mut from = 0;
    for (&child, &to) in children.iter().zip(&ends) {
        let out: Vec<DVec3> = points[from..to]
            .iter()
            .zip(&states[from..to])
            .filter(|(_, state)| **state == PointState::Outside)
            .map(|(p, _)| *p)
            // Its ray can lie inside the B-spline face a point is on; docs/GOTCHAS.md, "A point on a B-spline wall".
            .filter(|p| result.distance_to_point(*p).is_none_or(|(gap, _)| gap > KEPT_TOLERANCE_MM))
            .collect();
        from = to;
        if let Some(p) = out.first() {
            lost.push(child);
            first.get_or_insert(*p);
            outside += out.len();
        }
    }
    let Some(at) = first else {
        return Ok(());
    };
    const NAMED: usize = 4;
    let named = if lost.len() > NAMED {
        format!("{} and {} more", nodes_phrase(doc, &lost[..NAMED]), lost.len() - NAMED)
    } else {
        nodes_phrase(doc, &lost)
    };
    let said = if alerts.is_empty() {
        "raised no error".to_owned()
    } else {
        format!("reported {}", alerts.join(", "))
    };
    bail!(
        "node {id} ({label}) unions {} inputs, and the result is missing {named}: {outside} of \
         {sampled} points on the inputs' faces lie outside it, the first at \
         [{:.3}, {:.3}, {:.3}], and OpenCASCADE {said}. It drops an input this way \
         where two overlap by a sliver and their surfaces meet at a grazing angle, \
         such as two domes whose flat feet barely overlap. Move those inputs apart \
         until they clear each other, or closer until their surfaces cross steeply",
        children.len(),
        at.x,
        at.y,
        at.z
    );
}

/// "node 3 (bore)", "node 3 (bore) and node 4 (untagged)": each in the form
/// the host's error locator adds a script line to.
fn nodes_phrase(doc: &Doc, ids: &[NodeId]) -> String {
    let one = |id: &NodeId| {
        let label = doc.nodes.get(*id).and_then(|n| n.tag.as_deref()).unwrap_or("untagged");
        format!("node {id} ({label})")
    };
    match ids {
        [] => "no node".to_owned(),
        [only] => one(only),
        [init @ .., last] => format!(
            "{} and {}",
            init.iter().map(one).collect::<Vec<_>>().join(", "),
            one(last)
        ),
    }
}

/// Whether a tool with no face on the result lies clear of `material`: their
/// skins are apart and neither holds a shell of the other, which the distance
/// alone does not say; see docs/GOTCHAS.md, "A shape inside another is zero
/// apart only where the holder is a bare solid".
fn clear_of_material(tool: &Shape, material: &Shape) -> bool {
    // A shell with no vertex is not shown to be outside, and a refusal rests on what is shown.
    let holds = |holder: &Shape, held: &Shape| {
        held.shell_points()
            .into_iter()
            .any(|p| p.is_none_or(|p| holder.classify_point(p, CLASSIFY_TOLERANCE_MM) != PointState::Outside))
    };
    tool.least_distance_to(material).is_some_and(|(gap, _, _)| gap > MISS_GAP_MM)
        && !holds(tool, material)
        && !holds(material, tool)
}

/// Subtract `cutters` (built from `tools`) from `acc`, the body of a
/// `difference` node, with every check a cut is held to. A function rather
/// than the match arm so that a treatment built before its cuts can make them
/// again through it, see [`treat_before_cuts`].
#[allow(clippy::too_many_arguments)]
fn cut_node(
    doc: &Doc,
    id: NodeId,
    label: &str,
    tag: Option<&str>,
    base: NodeId,
    tools: &[NodeId],
    blend: f64,
    acc: BuiltShape,
    cutters: Vec<BuiltShape>,
) -> Result<BuiltShape> {
    surfaces::require_solid(doc, id, label, "cuts", base, &acc)?;
    for (&t, built) in tools.iter().zip(&cutters) {
        surfaces::require_solid(doc, id, label, "cuts with", t, built)?;
    }
    breadcrumb(&format!("subtract nodes {tools:?} from node {id} ({label})"));
    let material = acc.shape.clone();
    let features = acc.lineage.solids_by_source.clone();
    let voids_before = material.internal_void_count();
    let faces_before = material.faces().count();
    let mut cut = boolean_in_layers(acc, cutters, true, tag);
    let whom = nodes_phrase(doc, tools);

    // A cut that touches nothing. The tool made no new edge and
    // took no face, so it lies wholly outside the material — a
    // hole pattern drawn past the edge of the part, a cutter for
    // a feature that has since moved. It used to pass silently
    // and show up, one evaluation later, as a missing hole.
    // With several tools, one can miss while the rest cut: it left
    // no face and lies clear of the material. A tool inside a region
    // another tool removed leaves no face either, but meets the
    // material, so it is not a miss.
    let nothing_at_all = cut.seam.is_empty() && cut.shape.faces().count() == faces_before;
    let missed = tools
        .iter()
        .zip(&cut.tools)
        .find(|(_, tool)| nothing_at_all || (tool.vanished && clear_of_material(&tool.shape, &material)));
    if let Some((t, tool)) = missed {
        let (a0, a1) = bbox(&material);
        let (t0, t1) = bbox(&tool.shape);
        // The boxes of a tool in a bore, or between two pieces, overlap: the gap is what says it missed.
        let apart = match tool.shape.least_distance_to(&material) {
            Some((gap, _, _)) if gap > MISS_GAP_MM => format!(", {gap:.3} mm apart at the nearest"),
            _ => String::new(),
        };
        bail!(
            "node {id} ({label}) subtracts {}, and the cut removed \
             nothing: the tool spans x {:.2}..{:.2}, y {:.2}..{:.2}, \
             z {:.2}..{:.2} and the material x {:.2}..{:.2}, y {:.2}..{:.2}, \
             z {:.2}..{:.2}, and they meet nowhere{apart}. A cutter that misses is \
             usually placed against the wrong feature or drawn for a part \
             that has since changed size; a cut that is meant to do nothing \
             is a tool to leave out",
            nodes_phrase(doc, std::slice::from_ref(t)),
            t0.x, t1.x, t0.y, t1.y, t0.z, t1.z, a0.x, a1.x, a0.y, a1.y, a0.z, a1.z
        );
    }

    // A cut that takes all of the material: refused at its node, where the
    // last stage could only say the part has no faces.
    if cut.shape.faces().count() == 0 {
        let span = |shape: &Shape| {
            let (lo, hi) = bbox(shape);
            format!("x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2}", lo.x, hi.x, lo.y, hi.y, lo.z, hi.z)
        };
        let reach: Vec<String> = cut.tools.iter().map(|tool| span(&tool.shape)).collect();
        bail!(
            "node {id} ({label}) subtracts {whom}, and the cut removed all of the material: \
             the material spans {} and the tool{} {}, so nothing is left. A cutter sized for the \
             whole part, or a base drawn smaller than meant, does this: make the cutter smaller \
             than the part, or place it at the feature it is for",
            span(&material),
            if reach.len() == 1 { "" } else { "s" },
            reach.join("; ")
        );
    }

    // A cut that entombs its tool instead of opening the surface.
    // Topology, not a threshold: an extra closed shell is a cavity
    // whatever its clearance measures, so exact coincidence and a
    // proud cutter stay silent. See docs/GOTCHAS.md, the entry end
    // of the cut rule.
    breadcrumb(&format!("node {id} ({label}): the cut is made; checking it"));
    let voids = cut.shape.internal_void_bounds();
    let sealed = voids.len().saturating_sub(voids_before);
    if sealed > 0 {
        let located = if tools.len() == 1 {
            "The tool broke through no face — it sits entirely inside the material, \
             usually a fraction of a millimetre short of the face it was meant to \
             enter —"
                .to_owned()
        } else {
            let places: Vec<String> = voids
                .iter()
                .map(|&(lo, hi)| {
                    let near = |pick: &dyn Fn(DVec3, DVec3) -> bool| -> Vec<NodeId> {
                        tools
                            .iter()
                            .zip(&cut.tools)
                            .filter(|(_, tool)| tool.reach.tight().is_some_and(|(c0, c1)| pick(c0, c1)))
                            .map(|(t, _)| *t)
                            .collect()
                    };
                    let mut by = near(&|c0, c1| {
                        c0.cmple(lo + MISS_GAP_MM).all() && hi.cmple(c1 + MISS_GAP_MM).all()
                    });
                    if by.is_empty() {
                        by = near(&|c0, c1| {
                            c0.cmplt(hi - MISS_GAP_MM).all() && lo.cmplt(c1 - MISS_GAP_MM).all()
                        });
                    }
                    format!(
                        "x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2}, cut by {}",
                        lo.x, hi.x, lo.y, hi.y, lo.z, hi.z,
                        nodes_phrase(doc, &by)
                    )
                })
                .collect();
            format!(
                "The tools are cut together and the result is what is judged, and no \
                 tool of this cut breaks through to the cavity at {} — it sits \
                 entirely inside the material, usually a fraction of a millimetre short \
                 of the face it was meant to open onto —",
                places.join("; ")
            )
        };
        bail!(
            "node {id} ({label}) subtracts {whom}, and the cut sealed \
             {sealed} closed void(s) inside the part instead of opening its \
             surface. {located} so the result is a solid \
             block with an unreachable cavity: watertight, plausible in \
             every render, and unmanufacturable. Run the cutter proud of \
             the material where it enters and past it where it exits, the \
             way holeFor(thread, depth, {{ through: true }}) overshoots both \
             faces; exactly on a face also cuts clean, but only the exact \
             value does. A cavity is also opened by another tool of the same \
             cut that reaches it, such as a bore, in any order. A sealed \
             cavity that is wanted is what shell() builds. See docs/GOTCHAS.md"
        );
    }

    cut.collisions.extend(cut_collisions(doc, id, tools, &material, &features, &cut.tools));

    breadcrumb(&format!("node {id} ({label}): merging the cut's faces"));
    let (shape, lineage) = if blend > 0.0 {
        breadcrumb(&format!(
            "fillet {blend} mm on edges created by cut at node {id} ({label})"
        ));
        let (shape, lineage) = blend_seam(
            &cut.shape,
            &cut.seam,
            cut.lineage,
            blend,
            &format!("node {id} ({label}) subtracts {whom}"),
            &format!("cut at node {id}"),
            SeamOf::Cut,
        )?;
        unified_tracked(shape, lineage)
    } else {
        unified_tracked(cut.shape, cut.lineage)
    };
    Ok(BuiltShape {
        shape,
        lineage,
        features: cut.features,
        collisions: cut.collisions,
    })
}

/// The second leg of an unequal chamfer, as the kernel takes it.
#[derive(Clone, Copy)]
struct UnequalLegs {
    second: SecondLeg,
    /// The distance `second` was written beside, which a probe scales it from.
    distance: f64,
}

/// How far a measured leg may lie from the one asked for. OpenCASCADE's
/// blend walk is held to 1e-4 mm; two planes come out exact.
const LEG_TOLERANCE_MM: f64 = 1.0e-3;
const LEG_TOLERANCE_DEG: f64 = 0.01;

impl UnequalLegs {
    fn of(legs: &ChamferLegs, distance: f64) -> Self {
        let second = match (legs.other, legs.angle) {
            (Some(other), _) => SecondLeg::Distance(other),
            (None, angle) => SecondLeg::AngleDeg(angle.unwrap_or(45.0)),
        };
        Self { second, distance }
    }

    /// The same bevel, scaled to a first leg of `size`.
    fn at(self, size: f64) -> SecondLeg {
        match self.second {
            SecondLeg::Distance(other) => SecondLeg::Distance(other * size / self.distance),
            angle => angle,
        }
    }

    /// The leg across the edge for a first leg of `size`, where the two
    /// faces turn `turn_deg` from one another: by the law of sines for an
    /// angle, and without bound where a bevel at that angle never meets the
    /// other face.
    fn across(self, size: f64, turn_deg: f64) -> f64 {
        match self.at(size) {
            SecondLeg::Distance(other) => other,
            SecondLeg::AngleDeg(angle) if angle < turn_deg => {
                size * angle.to_radians().sin() / (turn_deg - angle).to_radians().sin()
            }
            SecondLeg::AngleDeg(_) => f64::INFINITY,
        }
    }

    /// What was built at a first leg of `size`, when it is not what was
    /// asked: the first edge whose measured legs differ, in a clause.
    fn fault(self, size: f64, measured: &[MeasuredLegs]) -> Option<String> {
        if measured.iter().all(|legs| legs.on.is_none()) {
            return Some(
                "no edge of the result lies between a bevel and the face its distance was to lie on, so \
                 the legs built cannot be measured"
                    .to_owned(),
            );
        }
        measured.iter().find_map(|legs| {
            let at = format!("({:.2}, {:.2}, {:.2})", legs.at.x, legs.at.y, legs.at.z);
            let off = |got: f64, want: f64| (got - want).abs() > LEG_TOLERANCE_MM;
            match (self.at(size), legs.on, legs.across, legs.angle_deg) {
                (SecondLeg::Distance(other), Some(on), Some(across), _) if off(on, size) || off(across, other) => Some(format!(
                    "the bevel built on the edge at {at} measures {on:.4} mm on that face and {across:.4} mm \
                     across the edge, where {size} and {other} were asked"
                )),
                (SecondLeg::Distance(_), Some(on), None, _) | (SecondLeg::AngleDeg(_), Some(on), _, None) if off(on, size) => Some(format!(
                    "the bevel built on the edge at {at} measures {on:.4} mm on that face, where {size} was asked"
                )),
                (SecondLeg::AngleDeg(angle), Some(on), _, Some(built)) if off(on, size) || (built - angle).abs() > LEG_TOLERANCE_DEG => Some(format!(
                    "the bevel built on the edge at {at} measures {on:.4} mm on that face at {built:.3}° to it, \
                     where {size} mm at {angle}° were asked"
                )),
                _ => None,
            }
        })
    }
}

/// One treated edge's bevel as built: how far from the edge it meets each of
/// the edge's two faces, and the angle it makes with the first.
#[derive(Debug)]
struct MeasuredLegs {
    /// The middle of the edge.
    at: DVec3,
    /// On the face the distance was to lie on; `None` where the bevel shares no edge with it.
    on: Option<f64>,
    across: Option<f64>,
    angle_deg: Option<f64>,
}

/// The selected edges of an unequal chamfer, each with the face its distance
/// lies on and the face across it.
struct ChamferSides {
    sides: Vec<(Edge, Face, Face)>,
}

impl ChamferSides {
    /// Each edge's two faces, told apart by `legs.face`: exactly one of them
    /// must be the face it names, or the chamfer is refused in `what`'s words.
    fn resolve(solid: &BuiltShape, edges: &[Edge], legs: &ChamferLegs, what: &str) -> Result<Self> {
        let tags = match &legs.face {
            ChamferFace::Normal(_) => None,
            ChamferFace::Tagged { on } => {
                if !solid.lineage.faces_by_source.contains_key(on) {
                    let known: Vec<&str> = solid.lineage.faces_by_source.keys().map(String::as_str).collect();
                    bail!(
                        "{what}, and no face here carries the tag {on:?}. A tag names the faces of the node \
                         it is on; they survive booleans, fillets, chamfers and rigid motions, not an offset, \
                         a shell or an intersection. Tags with faces at this point: {}. Name one of them, or \
                         the face by its outward normal: face: \"-z\"",
                        if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                    );
                }
                Some(solid.lineage.face_tags())
            }
        };
        let named = |side: &AdjacentFaceInfo| match &legs.face {
            ChamferFace::Normal(direction) => side.normal.dot(axis_direction_vector(*direction)) >= PARALLEL_TOLERANCE,
            ChamferFace::Tagged { on } => tags
                .as_ref()
                .and_then(|tags| tags.get(&side.face_key))
                .is_some_and(|names| names.iter().any(|name| name == on)),
        };
        // Rounded first, so a normal along an axis reads 0.00 and never -0.00.
        let facing = |side: &AdjacentFaceInfo| {
            let n = ((side.normal * 100.0).round() + DVec3::ZERO) / 100.0;
            format!("({:.2}, {:.2}, {:.2})", n.x, n.y, n.z)
        };
        let face = legs.face.written();
        let by_edge = faces_by_edge(&solid.shape);
        let faces: Vec<Face> = solid.shape.faces().collect();
        let mut sides = Vec::with_capacity(edges.len());
        for edge in edges {
            let middle = edge.middle().0;
            let at = format!("({:.2}, {:.2}, {:.2})", middle.x, middle.y, middle.z);
            let between = describe_edge(edge.clone()).and_then(|described| by_edge.get(&described.key));
            let Some([a, b]) = between.map(Vec::as_slice).filter(|sides| matches!(sides, [a, b] if a.face != b.face)) else {
                bail!("{what}, and the edge at {at} does not lie between two faces, so it has no face for the distance to lie on. Select edges where two faces meet");
            };
            let (on, across) = match (named(a), named(b)) {
                (true, false) => (a, b),
                (false, true) => (b, a),
                (false, false) => match &legs.face {
                    ChamferFace::Normal(_) => bail!(
                        "{what}, and the edge at {at} has no face facing {face}: its two faces face {} and {} there. \
                         `face` names the one of an edge's two faces the distance lies on, so every selected \
                         edge must have it. Select only that face's edges, .edges({{ adjacentTo: {{ faceNormal: {face} }} }}), \
                         or chamfer the other edges in a call of their own",
                        facing(a),
                        facing(b),
                    ),
                    ChamferFace::Tagged { on } => bail!(
                        "{what}, and neither face of the edge at {at} carries the tag {on:?}. `face` names the \
                         one of an edge's two faces the distance lies on, so every selected edge must have it. \
                         Select only that feature's edges, .edges({{ on: {on:?} }}), or name the face by its \
                         outward normal: face: \"-z\""
                    ),
                },
                (true, true) => bail!(
                    "{what}, and both faces of the edge at {at} are face: {face}, so the distance could \
                     lie on either. Name the one it lies on by its outward normal, face: \"-z\", or tag \
                     only the feature that face belongs to"
                ),
            };
            if let Some(angle) = legs.angle {
                let turn = on.normal.dot(across.normal).clamp(-1.0, 1.0).acos().to_degrees();
                if angle >= turn - LEG_TOLERANCE_DEG {
                    bail!(
                        "{what}, and the two faces of the edge at {at} turn {turn:.2}° from one another, so a \
                         bevel at {angle}° to the first never meets the second. Give an angle below {turn:.2}°, \
                         or the second leg as a distance: other: <mm>"
                    );
                }
            }
            sides.push((edge.clone(), faces[on.face].clone(), faces[across.face].clone()));
        }
        Ok(Self { sides })
    }

    fn pairs(&self) -> Vec<(Edge, Face)> {
        self.sides.iter().map(|(edge, on, _)| (edge.clone(), on.clone())).collect()
    }

    /// Both legs of every edge's bevel, read off the result: the least
    /// distance from the edge to the rail the bevel shares with what each of
    /// its two faces became. The least, because past a reflex corner a rail
    /// runs on beyond the end of its edge. The angle is between the two
    /// faces as `result` holds them: a history hands a face back without
    /// the side the solid wears it on.
    fn measured(&self, treatment: &mut Treatment, result: &Shape) -> Vec<MeasuredLegs> {
        let placed: Vec<Face> = result.faces().collect();
        let as_placed: HashMap<Identity, &Face> = placed.iter().map(|face| (face.identity(), face)).collect();
        let outward = |face: &Face, at: DVec3| as_placed.get(&face.identity())?.normal_at(at).try_normalize();
        let keys = |face: &Face| -> HashSet<Vec<[i64; 3]>> {
            face.edges().filter_map(|edge| describe_edge(edge).map(|described| described.key)).collect()
        };
        let bevels: Vec<Vec<Face>> = treatment
            .generated
            .iter()
            .map(|(_, made)| made.iter().flat_map(|shape| shape.faces()).collect())
            .collect();
        self.sides
            .iter()
            .zip(bevels)
            .map(|((edge, on, across), bevels)| {
                let line = Shape::from(edge.clone());
                let bevel_keys: Vec<HashSet<Vec<[i64; 3]>>> = bevels.iter().map(keys).collect();
                let mut leg = |face: &Face| {
                    let mut least: Option<(f64, DVec3, Face, usize)> = None;
                    for image in treatment.modified_face(face) {
                        for rail in image.edges() {
                            let Some(described) = describe_edge(rail.clone()) else { continue };
                            let Some(bevel) = bevel_keys.iter().position(|keys| keys.contains(&described.key)) else { continue };
                            for point in rail.approximation_segments().chain([rail.middle().0]) {
                                let Some((gap, _)) = line.distance_to_point(point) else { continue };
                                if least.as_ref().is_none_or(|(best, ..)| gap < *best) {
                                    least = Some((gap, point, image.clone(), bevel));
                                }
                            }
                        }
                    }
                    least
                };
                let on = leg(on);
                let across = leg(across).map(|(gap, ..)| gap);
                let angle_deg = on.as_ref().and_then(|(_, point, image, bevel)| {
                    let (flat, slope) = (outward(image, *point)?, outward(&bevels[*bevel], *point)?);
                    Some(flat.dot(slope).clamp(-1.0, 1.0).acos().to_degrees())
                });
                MeasuredLegs { at: edge.middle().0, on: on.map(|(gap, ..)| gap), across, angle_deg }
            })
            .collect()
    }
}

/// A fillet or a chamfer, with the words its refusals use.
#[derive(Clone, Copy)]
enum TreatmentKind<'a> {
    Fillet(f64, BlendContinuity),
    /// The distance, and for unequal legs the face it lies on and the second leg.
    Chamfer(f64, Option<&'a ChamferLegs>),
}

impl TreatmentKind<'_> {
    fn size(self) -> f64 {
        match self {
            Self::Fillet(r, _) | Self::Chamfer(r, _) => r,
        }
    }

    /// The size as a refusal quotes it: `1.2 mm`, or with unequal legs the
    /// options that give the second one too.
    fn amount(self) -> String {
        match self {
            Self::Chamfer(distance, Some(legs)) => format!("{distance} mm {}", legs.written()),
            _ => format!("{} mm", self.size()),
        }
    }

    /// The longer leg at an edge whose faces turn `angle_deg` from one another.
    fn longest_leg(self, angle_deg: f64) -> f64 {
        match self {
            Self::Chamfer(distance, Some(legs)) => distance.max(UnequalLegs::of(legs, distance).across(distance, angle_deg)),
            _ => self.size(),
        }
    }

    /// What a refusal that names a size that builds tells the reader to write.
    fn reduce(self) -> String {
        match self {
            Self::Chamfer(_, Some(ChamferLegs { other: Some(_), .. })) => {
                "reduce the chamfer's distance to that, and `other` in the same proportion".to_owned()
            }
            Self::Chamfer(_, Some(_)) => "reduce the chamfer's distance to that".to_owned(),
            _ => format!("reduce the {} to that", self.thing()),
        }
    }

    fn chamfer(self) -> bool {
        matches!(self, Self::Chamfer(..))
    }

    fn thing(self) -> &'static str {
        if self.chamfer() { "chamfer" } else { "fillet" }
    }

    fn verb(self) -> &'static str {
        match self {
            Self::Chamfer(..) => "chamfers",
            Self::Fillet(_, BlendContinuity::Curvature) => "smooths",
            Self::Fillet(_, BlendContinuity::Tangent) => "fillets",
        }
    }

    fn noun(self) -> &'static str {
        if self.chamfer() { "distance" } else { "radius" }
    }

    fn slip_reason(self) -> &'static str {
        if self.chamfer() {
            "A chamfer only cuts material away, so this result is wrong rather than merely \
             surprising. The distance is too large for the material along those edges — reduce \
             it, or select fewer edges."
        } else {
            "A fillet can only remove material at a convex edge or fill a concave one, so this \
             result is wrong rather than merely surprising. The radius is too large for the \
             material along those edges — reduce it, or select fewer edges."
        }
    }

    fn crossing_reason(self) -> &'static str {
        if self.chamfer() {
            "A chamfer this size cuts past the material behind the edge — through a wall or \
             floor thinner than the distance — or into a neighbouring face. Reduce it, or \
             select fewer edges."
        } else {
            "A fillet this size reaches past the material behind the edge — a wall or floor \
             thinner than the radius — or into a neighbouring face or fillet. Reduce it, or \
             select fewer edges."
        }
    }
}

/// Treat `selected` on `solid`, held to the gates every treatment passes: it
/// builds, it stays inside the solid it started from, and no face it made
/// runs into another. The lineage follows the treatment and `tag` names the
/// result.
fn apply_treatment(
    tag: Option<&str>,
    id: NodeId,
    label: &str,
    kind: TreatmentKind<'_>,
    mut solid: BuiltShape,
    selected: &ResolvedEdgeTarget,
) -> Result<BuiltShape> {
    let count = selected.report.edges;
    let size = kind.size();
    let amount = kind.amount();
    let (thing, verb, noun) = (kind.thing(), kind.verb(), kind.noun());
    let before = bbox(&solid.shape);
    let stage = format!("{thing} at node {id}");
    // A cheap handle clone: probes on a failure need the pre-treatment
    // shape, and success replaces `solid.shape` in place.
    let input = solid.shape.clone();
    let unequal = match kind {
        TreatmentKind::Chamfer(distance, Some(legs)) => Some((
            ChamferSides::resolve(&solid, &selected.edges, legs, &format!("node {id} ({label}) {verb} {count} edge(s) by {amount}"))?,
            UnequalLegs::of(legs, distance),
        )),
        _ => None,
    };
    let treat = match (kind, &unequal) {
        (_, Some((sides, legs))) => Treat::Unequal(sides, *legs),
        (TreatmentKind::Fillet(_, continuity), None) => Treat::Fillet(continuity),
        (TreatmentKind::Chamfer(..), None) => Treat::Chamfer,
    };
    let built = match treat {
        Treat::Unequal(sides, legs) => solid.shape.chamfer_edges_unequal_with_history(size, legs.at(size), &sides.pairs()),
        Treat::Chamfer => solid.shape.chamfer_edges_with_history(size, &selected.edges),
        Treat::Fillet(continuity) => solid.shape.fillet_edges_with_history(size, &selected.edges, continuity),
    };
    let mut treatment = match built {
        Ok(treatment) => treatment,
        Err(reason) => bail!(
            "node {id} ({label}) {verb} {count} edge(s) by {amount}, and \
             OpenCASCADE could not build it ({reason}).{measured}{listing}\n\
             inspect_treatment_target with node: {id} lists every edge this {thing} \
             would act on, without rebuilding.",
            measured = repair_sentence(
                &probe_below(&input, &selected.edges, size, treat, before, &stage),
                "these edges",
                noun,
                &format!("{}, or select fewer edges", kind.reduce()),
            ),
            listing = selection_listing(&input, &selected.edges),
        ),
    };

    let slip = growth_slip(before, bbox(&solid.shape));
    if slip > SLIP_TOLERANCE_MM {
        bail!(
            "node {id} ({label}) {verb} {count} edge(s) by {amount}, and the \
             kernel returned a shape reaching {slip:.2} mm outside the solid it \
             started from. {}{measured}",
            kind.slip_reason(),
            measured = repair_sentence(
                &probe_below(&input, &selected.edges, size, treat, before, &stage),
                "these edges",
                noun,
                &kind.reduce(),
            ),
        );
    }
    if let Some(crossing) = self_crossing(&solid.shape, Some(&treatment.input())) {
        bail!(
            "node {id} ({label}) {verb} {count} edge(s) by {amount}, and {crossing}. {}{measured}",
            kind.crossing_reason(),
            measured = repair_sentence(
                &probe_below(&input, &selected.edges, size, treat, before, &stage),
                "these edges",
                noun,
                &kind.reduce(),
            ),
        );
    }
    if let Some((sides, legs)) = &unequal {
        let measured = sides.measured(&mut treatment, &solid.shape);
        breadcrumb(&format!("chamfer node {id} ({label}): legs measured on the result, {measured:?}"));
        if let Some(fault) = legs.fault(size, &measured) {
            bail!(
"node {id} ({label}) {verb} {count} edge(s) by {amount}, and {fault}. The cause known: \
                 OpenCASCADE runs one bevel along a chain of edges that meet without a corner and gives \
                 the whole chain the legs of the first edge it was handed, so an edge whose named face \
                 lies on the other side of the chain comes out swapped. Select edges whose `face` is on \
                 one side of the chain, or chamfer the others in a call of their own."
            );
        }
    }
    if let TreatmentKind::Fillet(radius, BlendContinuity::Curvature) = kind {
        let join = treatment.join_continuity();
        breadcrumb(&format!(
            "smooth node {id} ({label}): {} rail(s), {:.2e}° between normals, curvature step {:.2e}/mm",
            join.rails, join.angle_deg, join.curvature_jump_per_mm
        ));
        if join.rails == 0 {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and the kernel's \
                 history names no edge where a blend meets the face it was rolled on, so \
                 whether it is curvature-continuous cannot be measured. This is a kernel \
                 defect; fillet() these edges, and please report the script."
            );
        }
        if join.angle_deg > SMOOTH_TANGENT_TOLERANCE_DEG {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and the blend \
                 built is not even tangent to the faces it joins: their normals differ by \
                 {:.3}° at worst along its {} rail(s). Reduce the radius, or select fewer edges.",
                join.angle_deg, join.rails
            );
        }
        let allowed = SMOOTH_CURVATURE_TOLERANCE / radius;
        if join.curvature_jump_per_mm > allowed {
            bail!(
                "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and the blend \
                 built is not curvature-continuous: its curvature steps by {:.3e}/mm where \
                 it meets the part, {:.1}% of the 1/R = {:.4}/mm a fillet would step by, \
                 measured along {} rail(s). A smooth() is held to {:.0e}/mm here. Reduce the \
                 radius, or fillet() these edges.",
                join.curvature_jump_per_mm,
                100.0 * join.curvature_jump_per_mm * radius,
                1.0 / radius,
                join.rails,
                allowed
            );
        }
        record(Measured {
            curvature_jump_per_mm: Some(join.curvature_jump_per_mm),
            ..Measured::default()
        });
    }
    let lineage = std::mem::take(&mut solid.lineage).through_treatment(&mut treatment, &solid.shape, tag);
    solid.features.add_generated(
        id,
        treatment
            .generated
            .into_iter()
            .flat_map(|(_, made)| made)
            .collect(),
    );
    Ok(BuiltShape {
        shape: solid.shape,
        lineage,
        features: solid.features,
        collisions: solid.collisions,
    })
}

/// The chain of plain cuts `child` is, outermost first, and the node they
/// started from; `None` when `child` is not a cut. A blended cut stops the
/// chain: its blend runs on the seam the cut makes, which a treatment made
/// before it would change.
fn cuts_under(doc: &Doc, child: NodeId) -> Option<(NodeId, Vec<NodeId>)> {
    let mut chain = Vec::new();
    let mut at = child;
    while let Ok(node) = doc.node(at) {
        match &node.op {
            Op::Difference { base, tools, blend } if !tools.is_empty() && *blend == 0.0 => {
                chain.push(at);
                at = *base;
            }
            _ => break,
        }
    }
    (!chain.is_empty()).then_some((at, chain))
}

/// How far from an edge a treatment of `size` can reach, along the faces
/// that meet there at the turn `angle_deg` between their normals: the
/// rolling ball's centre sits size / sin(φ/2) from the edge for the dihedral
/// φ, and nothing it makes is further than `size` from the centre. A
/// chamfer's face lies inside the same bound.
fn treatment_reach(size: f64, angle_deg: f64) -> f64 {
    let dihedral = (180.0 - angle_deg).clamp(0.5, 180.0).to_radians();
    size * (1.0 + 1.0 / (dihedral / 2.0).sin())
}

/// A treatment whose stripe would run over a hole cut before it, built before
/// that cut, with the cut made again through it: the hole stays through, as
/// it would in any CAD system, where the kernel alone would roll the ball
/// along the hole's rim and roof it, or fail (docs/GOTCHAS.md, "A fillet
/// that runs over a hole"). Taken only when the selector names the same edges
/// on the solid before the cuts as on `selected`, measured piece by piece,
/// and a tool of those cuts comes within the treatment's reach of one of
/// them; otherwise `None`, and the treatment runs where it was written.
#[allow(clippy::too_many_arguments)]
fn treat_before_cuts(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    child: NodeId,
    kind: TreatmentKind<'_>,
    target: &EdgeTarget,
    selected: &ResolvedEdgeTarget,
    offset: DVec3,
) -> Result<Option<BuiltShape>> {
    let EdgeTarget::Edges { selector, .. } = target else {
        return Ok(None);
    };
    let Some((origin, chain)) = cuts_under(doc, child) else {
        return Ok(None);
    };
    let mut base = build_node(doc, origin, offset)?;
    if surfaces::require_solid(doc, id, label, kind.verb(), origin, &base).is_err() {
        return Ok(None);
    }
    let Ok(found) = select_edges(&base.shape, selector, &base.lineage, id, label) else {
        return Ok(None);
    };
    let asked_smooth = matches!(selector, EdgeSelector::Query(query) if query.dihedral == Some(Dihedral::Smooth));
    let found: Vec<SelectableEdge> = found
        .into_iter()
        .filter(|edge| asked_smooth || edge.dihedral != Some(Dihedral::Smooth))
        .collect();
    let pieces: Vec<(&Edge, f64)> = found
        .iter()
        .flat_map(|edge| edge.edges.iter().map(move |piece| (piece, treatment_reach(kind.longest_leg(edge.angle_deg), edge.angle_deg))))
        .collect();
    if pieces.is_empty() {
        return Ok(None);
    }
    // The same edges, before and after the cuts: every selected piece lies on
    // a piece found before them, and every piece found carries one.
    let on = |piece: &Edge, point: DVec3| {
        Shape::from(piece.clone())
            .distance_to_point(point)
            .is_some_and(|(gap, _)| gap <= EDGE_MATCH_MM)
    };
    let covered: Vec<Vec<bool>> = pieces
        .iter()
        .map(|(piece, _)| selected.edges.iter().map(|edge| on(piece, edge.middle().0)).collect())
        .collect();
    let every_selected_on_one = (0..selected.edges.len()).all(|k| covered.iter().any(|row| row[k]));
    let every_found_carries_one = covered.iter().all(|row| row.iter().any(|&hit| hit));
    if !every_selected_on_one || !every_found_carries_one {
        return Ok(None);
    }
    let mut cuts: Vec<(NodeId, Vec<BuiltShape>)> = Vec::new();
    for &cut in chain.iter().rev() {
        let Op::Difference { tools, .. } = &doc.node(cut)?.op else {
            return Ok(None);
        };
        let cutters = tools.iter().map(|&t| build_node(doc, t, offset)).collect::<Result<Vec<_>>>()?;
        cuts.push((cut, cutters));
    }
    let within_reach = cuts.iter().any(|(_, cutters)| {
        cutters.iter().any(|cutter| {
            pieces.iter().any(|(piece, reach)| {
                cutter
                    .shape
                    .least_distance_to(&Shape::from((*piece).clone()))
                    .is_some_and(|(gap, _, _)| gap <= *reach)
            })
        })
    });
    if !within_reach {
        return Ok(None);
    }
    let order: Vec<NodeId> = cuts.iter().map(|(cut, _)| *cut).collect();
    breadcrumb(&format!(
        "{} node {id} ({label}): its stripe runs over the cut at node(s) {order:?}; built before them, and the cuts made again through it",
        kind.thing()
    ));
    // A chain reads in the graph's order, where these cuts lie under the treatment built before them.
    base.lineage.makers = base.lineage.makers.extended(&order);
    base.features = std::mem::take(&mut base.features).extended(&order);
    for (k, (_, cutters)) in cuts.iter_mut().enumerate() {
        for cutter in cutters {
            cutter.lineage.makers = cutter.lineage.makers.extended(&order[k..]);
            cutter.features = std::mem::take(&mut cutter.features).extended(&order[k..]);
        }
    }
    let mut report = selected.report.clone();
    report.before_cuts = order;
    base.features.add_resolved(report);
    let on_origin = ResolvedEdgeTarget {
        edges: pieces.iter().map(|(piece, _)| (*piece).clone()).collect(),
        vertices: Vec::new(),
        report: selected.report.clone(),
    };
    let mut acc = apply_treatment(None, id, label, kind, base, &on_origin)?;
    acc.lineage.makers = acc.lineage.makers.completed_by(id, &acc.shape);
    for (cut, cutters) in cuts {
        let cut_node_ref = doc.node(cut)?;
        let Op::Difference { base: cut_base, tools, blend } = &cut_node_ref.op else {
            unreachable!("cuts_under keeps only cuts");
        };
        let cut_label = cut_node_ref.tag.as_deref().unwrap_or("untagged");
        acc = cut_node(doc, cut, cut_label, cut_node_ref.tag.as_deref(), *cut_base, tools, *blend, acc, cutters)?;
    }
    Ok(Some(acc.named(node.tag.as_deref())))
}

/// How far a treated edge's midpoint may sit from the edge it lay on before
/// the cuts, for the two to count as the same edge.
const EDGE_MATCH_MM: f64 = 1.0e-4;

/// Build one node and seal which nodes made each of its faces: what its
/// children's faces became keeps their chains, now ending here, and a face
/// no history accounts for was made here. Every treatment record's chain
/// ends here too.
fn build_node_afresh(doc: &Doc, id: NodeId, offset: DVec3) -> Result<BuiltShape> {
    let mut built = match moved_from_origin(doc, id, offset) {
        Some(built) => built?,
        None => lower_node(doc, id, offset).map_err(|refusal| named_at(doc, id, refusal))?,
    };
    built.lineage.makers = built.lineage.makers.sealed(id, &built.shape);
    built.features = built.features.extended(&[id]);
    Ok(built)
}

/// A leaf `lower_node` builds at the origin and then moves to `offset`, built
/// through the cache at the origin and moved: the same solid moved the same
/// way, so a letter, a patterned boss or a part an edit moved is built once
/// wherever it stands. `None` where the fresh build is the way: at the origin,
/// for any other op, with no cache serving `doc`, and for a sweep the origin
/// refused, whose refusal names points of its path where it stands.
fn moved_from_origin(doc: &Doc, id: NodeId, offset: DVec3) -> Option<Result<BuiltShape>> {
    if offset == DVec3::ZERO {
        return None;
    }
    let node = doc.node(id).ok()?;
    let sweep = matches!(node.op, Op::Sweep { .. });
    let moved = sweep || matches!(node.op, Op::Revolve { .. } | Op::Torus { .. } | Op::Extrude { .. } | Op::Loft { .. } | Op::Thread { .. });
    if !moved || build_key(doc, id).is_none() {
        return None;
    }
    match build_node(doc, id, DVec3::ZERO) {
        Ok(origin) => Some(Ok(BuiltShape::primitive(origin.shape.translated(offset), node.tag.as_deref()))),
        Err(_) if sweep => None,
        Err(refusal) => Some(Err(refusal)),
    }
}

/// `refusal`, named by `id` when it names no node yet: the host turns a node
/// into the script line that wrote it, and a refusal without one points nowhere.
fn named_at(doc: &Doc, id: NodeId, refusal: anyhow::Error) -> anyhow::Error {
    if format!("{refusal:#}").contains("node ") {
        return refusal;
    }
    let label = doc.node(id).ok().and_then(|node| node.tag.as_deref()).unwrap_or("untagged");
    refusal.context(format!("node {id} ({label})"))
}

/// Lower one node onto the kernel, with `offset` accumulated from enclosing
/// translations.
///
/// Translation is carried down and applied at the primitives rather than moving
/// finished shapes. `set_global_translation` *replaces* a shape's location, so
/// nested translations would silently lose all but the innermost; pushing the
/// offset down side-steps that, and is valid because translation commutes with
/// the booleans. It does *not* commute with rotation or scaling, so those two
/// build their child at the origin and move the result afterwards.
fn lower_node(doc: &Doc, id: NodeId, offset: DVec3) -> Result<BuiltShape> {
    let node = doc.node(id)?;
    let label = node.tag.as_deref().unwrap_or("untagged");

    Ok(match &node.op {
        Op::Cuboid { size } => {
            breadcrumb(&format!("cuboid node {id} ({label})"));
            if [size.x, size.y, size.z].iter().any(|side| !side.is_finite() || *side == 0.0) {
                bail!(
                    "node {id} ({label}) is a box of {} x {} x {} mm, and a size of zero makes no solid: give it three sizes that are not zero",
                    size.x, size.y, size.z
                );
            }
            let h = DVec3::new(size.x / 2.0, size.y / 2.0, size.z / 2.0);
            BuiltShape::primitive(
                AdHocShape::make_box_point_point(offset - h, offset + h).0,
                node.tag.as_deref(),
            )
        }

        Op::Cylinder { r, h } => {
            breadcrumb(&format!("cylinder node {id} ({label})"));
            if !(r.is_finite() && *r > 0.0 && h.is_finite() && *h > 0.0) {
                bail!("node {id} ({label}) is a cylinder of radius {r} mm and height {h} mm, and both must be above zero");
            }
            // OCCT builds a cylinder up from its base; the graph centres it.
            let base = offset - DVec3::new(0.0, 0.0, h / 2.0);
            BuiltShape::primitive(
                AdHocShape::make_cylinder(base, *r, *h).0,
                node.tag.as_deref(),
            )
        }

        Op::Translate { child, by } => {
            build_node(doc, *child, offset + v(*by))?.named(node.tag.as_deref())
        }

        // Reached only as the root, and only from callers that want the
        // whole part as one shape — `check_fit`'s two operands. The worker
        // goes through `build_part`, which keeps each body as well.
        Op::Bodies { bodies } => {
            let built = build_bodies(doc, bodies, offset)?;
            let mut features = TreatmentFeatures::default();
            let mut collisions = Vec::new();
            for (_, body) in &built {
                features.extend(body.features.clone());
                collisions.extend(body.collisions.clone());
            }
            BuiltShape {
                shape: compound_of(
                    built.iter().zip(bodies).filter(|(_, named)| !named.reference).map(|((_, body), _)| &body.shape),
                ),
                lineage: EdgeLineage::default(),
                features,
                collisions,
            }
        }

        Op::Union { children, blend } => {
            let Some((&first, rest)) = children.split_first() else {
                bail!("union at node {id} ({label}) has no children");
            };
            let base = build_node(doc, first, offset)?;
            if rest.is_empty() {
                return Ok(base);
            }
            let others = rest
                .iter()
                .map(|&c| build_node(doc, c, offset))
                .collect::<Result<Vec<_>>>()?;
            for (&c, built) in children.iter().zip(std::iter::once(&base).chain(&others)) {
                surfaces::require_solid(doc, id, label, "unions", c, built)?;
            }
            breadcrumb(&format!("union node {id} ({label}) of nodes {children:?}"));
            let inputs: Vec<Shape> = std::iter::once(&base).chain(&others).map(|b| b.shape.clone()).collect();
            let joined = boolean_in_layers(base, others, false, node.tag.as_deref());
            let (shape, lineage) = if *blend > 0.0 {
                // Checked before the blend, which may take material off a convex seam.
                require_inputs_kept(doc, id, label, children, &inputs, &joined.shape, &joined.alerts)?;
                breadcrumb(&format!(
                    "fillet {blend} mm on edges created by union at node {id} ({label})"
                ));
                // The edges a boolean creates are exactly the seam, which is
                // what `blend` names in the graph.
                let (shape, lineage) = blend_seam(
                    &joined.shape,
                    &joined.seam,
                    joined.lineage,
                    *blend,
                    &format!("node {id} ({label}) unions {}", nodes_phrase(doc, rest)),
                    &format!("union at node {id}"),
                    SeamOf::Union,
                )?;
                unified_tracked(shape, lineage)
            } else {
                let (shape, lineage) = unified_tracked(joined.shape, joined.lineage);
                require_inputs_kept(doc, id, label, children, &inputs, &shape, &joined.alerts)?;
                (shape, lineage)
            };
            BuiltShape {
                shape,
                lineage,
                features: joined.features,
                collisions: joined.collisions,
            }
        }

        Op::Difference { base, tools, blend } => {
            let acc = build_node(doc, *base, offset)?;
            if tools.is_empty() {
                return Ok(acc);
            }
            let cutters = tools
                .iter()
                .map(|&t| build_node(doc, t, offset))
                .collect::<Result<Vec<_>>>()?;
            cut_node(doc, id, label, node.tag.as_deref(), *base, tools, *blend, acc, cutters)?
        }

        Op::Intersection { children, blend } => {
            let mut it = children.iter().copied();
            let first = it.next().ok_or_else(|| {
                anyhow::anyhow!("intersection at node {id} ({label}) has no children")
            })?;
            let mut acc = build_node(doc, first, offset)?;
            surfaces::require_solid(doc, id, label, "intersects", first, &acc)?;

            if *blend > 0.0 {
                bail!(
                    "node {id} ({label}) blends an intersection, which the B-rep \
                     backend does not build yet. Intersect without a blend, then \
                     select the edges where the two meet and fillet() them"
                );
            }
            for c in it {
                let other = build_node(doc, c, offset)?;
                surfaces::require_solid(doc, id, label, "intersects", c, &other)?;
                breadcrumb(&format!("intersect node {id} ({label}) with node {c}"));
                let (a0, a1) = bbox(&acc.shape);
                let (b0, b1) = bbox(&other.shape);
                let met = BooleanShape::common(&acc.shape, &other.shape);
                // Two solids with nothing in common intersect to nothing, and
                // an empty solid is not a part. Said here, with both extents,
                // rather than as "no faces" three stages later: when the
                // question was whether two bodies interfere, this is the
                // answer, and it is zero.
                if met.shape.faces().count() == 0 {
                    bail!(
                        "node {id} ({label}) intersects node {c}, and the two share no \
                         volume: x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2} against \
                         x {:.2}..{:.2}, y {:.2}..{:.2}, z {:.2}..{:.2} meet nowhere, so \
                         their common solid is empty and their interference is 0 mm³. \
                         If this was a fit check, that is its answer and the fit is \
                         clear; a part needs material, so move one of them",
                        a0.x, a1.x, a0.y, a1.y, a0.z, a1.z, b0.x, b1.x, b0.y, b1.y, b0.z, b1.z
                    );
                }
                let mut features = acc.features;
                features.extend(other.features);
                let mut collisions = acc.collisions;
                collisions.extend(other.collisions);
                let mut lineage = acc.lineage.through_boolean_all(vec![other.lineage], &met, None, false);
                // A feature's solid is what it was before this clipped it: nothing for a later cut to be measured against.
                lineage.solids_by_source.clear();
                let (shape, lineage) = unified_tracked(met.shape, lineage);
                acc = BuiltShape {
                    shape,
                    lineage,
                    features,
                    collisions,
                };
            }
            acc.named(node.tag.as_deref())
        }

        Op::Sphere { r } => {
            breadcrumb(&format!("sphere node {id} ({label})"));
            if !(r.is_finite() && *r > 0.0) {
                bail!("node {id} ({label}) is a sphere of radius {r} mm, and a radius must be above zero");
            }
            BuiltShape::primitive(AdHocShape::make_sphere(offset, *r).0, node.tag.as_deref())
        }

        Op::Revolve { profile } => {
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
        }

        Op::Torus {
            major,
            minor,
            sweep,
        } => {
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
        }

        Op::Extrude {
            profile,
            height,
            draft,
        } => {
            breadcrumb(&format!(
                "extrude node {id} ({label}) of a {}-entry outline, {height} mm thick, {draft}° draft",
                profile.len()
            ));
            if !height.is_finite() || *height <= 0.0 {
                bail!("node {id} ({label}) extrudes by {height}, which is not a thickness");
            }
            // The graph owns the rules, including how much draft this outline
            // can carry, so the refusal is decided before the kernel builds.
            let (section, _, top) = Op::draft_inset(profile, *height, *draft)
                .map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?;

            // The outline is drawn at z = -height/2 and swept up, which centres
            // the solid on the origin like every other primitive.
            let base = -height / 2.0;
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
        }

        Op::Loft { sections, smooth, wall } => {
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
                    bail!(
                        "node {id} ({label}) lofts a {} that bulges {bulge:.2} mm outside its sections' own extent. Add an intermediate section where it bulges, or drop `smooth` for ruled walls, which cannot leave the sections' hull",
                        if *smooth { "smooth surface" } else { "wall" },
                    );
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
        }

        Op::Sweep {
            profile,
            circle,
            path,
            bend,
            helix,
            spline,
            taper,
        } => {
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
        }

        Op::Thread {
            diameter,
            pitch,
            from,
            to,
            hand,
            shift,
            bottom,
            top,
        } => {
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
        }

        Op::Mirror { child, normal } => {
            // Reflection does not commute with translation either, so like a
            // rotation the child is built at the origin and moved afterwards.
            let inner = build_node(doc, *child, DVec3::ZERO)?;
            let n = v(*normal);
            if n.length_squared() < 1e-18 {
                bail!("node {id} ({label}) mirrors in a plane with a zero-length normal");
            }
            let n = n.normalize();
            breadcrumb(&format!(
                "mirror node {id} ({label}) in the plane with normal ({}, {}, {})",
                normal.x, normal.y, normal.z
            ));

            let reflect = |shape: Shape| {
                // `gp_Trsf::SetMirror` is bound for an *axis* only, which is a
                // half turn about a line rather than a reflection in a plane.
                // The reflection is that half turn composed with a point
                // inversion: -(2nn^T - I) = I - 2nn^T, the Householder matrix.
                // Both halves are already bound, and both are exact, so no
                // surface changes type.
                shape
                    .scaled_uniform(DVec3::ZERO, -1.0)
                    .rotated(DVec3::ZERO, n, std::f64::consts::PI)
            };

            let place = |shape: Shape| {
                if offset == DVec3::ZERO {
                    shape
                } else {
                    shape.translated(offset)
                }
            };

            let shape = place(reflect(inner.shape));
            let features = TreatmentFeatures {
                generated: inner
                    .features
                    .generated
                    .into_iter()
                    .map(|(chain, shape)| (chain, place(reflect(shape))))
                    .collect(),
                resolved: inner.features.resolved,
            };
            let lineage = inner
                .lineage
                .through_transform(&shape, |shape| place(reflect(shape)));
            let collisions = moved_collisions(inner.collisions, &|p| p - 2.0 * n.dot(p) * n + offset);
            BuiltShape {
                shape,
                lineage,
                features,
                collisions,
            }
            .named(node.tag.as_deref())
        }

        Op::Rotate {
            child,
            axis,
            degrees,
        } => {
            // Rotation does not commute with translation, so the accumulated
            // offset cannot be pushed through it the way it is everywhere else.
            // Build the child at the origin, turn it there, then move it.
            let inner = build_node(doc, *child, DVec3::ZERO)?;
            let dir = v(*axis);
            if dir.length_squared() < 1e-18 {
                bail!("node {id} ({label}) rotates about a zero-length axis");
            }
            breadcrumb(&format!(
                "rotate node {id} ({label}) {degrees}° about ({}, {}, {})",
                axis.x, axis.y, axis.z
            ));
            let turned = inner
                .shape
                .rotated(DVec3::ZERO, dir.normalize(), degrees.to_radians());
            let shape = if offset == DVec3::ZERO {
                turned
            } else {
                turned.translated(offset)
            };
            let features = inner
                .features
                .rotated(DVec3::ZERO, dir.normalize(), degrees.to_radians());
            let features = if offset == DVec3::ZERO {
                features
            } else {
                features.translated(offset)
            };
            let axis_dir = dir.normalize();
            let radians = degrees.to_radians();
            let lineage = inner.lineage.through_transform(&shape, |shape| {
                let turned = shape.rotated(DVec3::ZERO, axis_dir, radians);
                if offset == DVec3::ZERO {
                    turned
                } else {
                    turned.translated(offset)
                }
            });
            let turn = glam::DQuat::from_axis_angle(axis_dir, radians);
            let collisions = moved_collisions(inner.collisions, &|p| turn * p + offset);
            BuiltShape {
                shape,
                lineage,
                features,
                collisions,
            }
            .named(node.tag.as_deref())
        }

        Op::Scale { child, by } => {
            if by.x <= 0.0 || by.y <= 0.0 || by.z <= 0.0 {
                bail!(
                    "node {id} ({label}) scales by ({}, {}, {}), and every factor must be \
                     positive — a negative one is a reflection, which is mirror()",
                    by.x,
                    by.y,
                    by.z
                );
            }
            let uniform = by.x;
            if (by.y - uniform).abs() > 1e-9 || (by.z - uniform).abs() > 1e-9 {
                // `gp_Trsf` is a similarity and cannot stretch one axis; the
                // general transform can, converting every surface to B-splines.
                let factors = v(*by);
                let inner = build_node(doc, *child, DVec3::ZERO)?;
                breadcrumb(&format!("scale node {id} ({label}) by {factors}"));
                let stretch = |shape: Shape| -> Option<Shape> {
                    let scaled = shape.scaled_axes(factors)?;
                    Some(if offset == DVec3::ZERO { scaled } else { scaled.translated(offset) })
                };
                let refused = || {
                    anyhow::anyhow!(
                        "node {id} ({label}) scales by ({}, {}, {}), and OpenCASCADE's general \
                         transform could not convert the {} underneath. Scale the primitives \
                         before combining or treating them",
                        by.x,
                        by.y,
                        by.z,
                        doc.node(*child).map(|n| op_name(&n.op)).unwrap_or("shape")
                    )
                };
                let shape = stretch(inner.shape.clone()).ok_or_else(refused)?;
                // A linear map scales every volume by its determinant, exactly.
                let expected = inner.shape.signed_volume() * factors.x * factors.y * factors.z;
                let measured = shape.signed_volume();
                if (measured - expected).abs() > expected.abs() * 1e-4 + 1e-6 {
                    bail!(
                        "node {id} ({label}) scales by ({}, {}, {}), and the kernel returned \
                         {measured:.3} mm³ where the scale makes {expected:.3} exactly. \
                         Refused rather than shown; scale the primitives before combining \
                         or treating them",
                        by.x,
                        by.y,
                        by.z
                    );
                }
                let features = TreatmentFeatures {
                    generated: inner
                        .features
                        .generated
                        .into_iter()
                        .filter_map(|(chain, part)| Some((chain, stretch(part)?)))
                        .collect(),
                    resolved: inner.features.resolved,
                };
                let lineage = inner
                    .lineage
                    .through_transform(&shape, |part| stretch(part.clone()).unwrap_or(part));
                let collisions = moved_collisions(inner.collisions, &|p| p * factors + offset);
                return Ok(BuiltShape {
                    shape,
                    lineage,
                    features,
                    collisions,
                }
                .named(node.tag.as_deref()));
            }
            let inner = build_node(doc, *child, DVec3::ZERO)?;
            breadcrumb(&format!("scale node {id} ({label}) by {uniform}"));
            let scaled = inner.shape.scaled_uniform(DVec3::ZERO, uniform);
            let shape = if offset == DVec3::ZERO {
                scaled
            } else {
                scaled.translated(offset)
            };
            let features = inner.features.scaled_uniform(DVec3::ZERO, uniform);
            let features = if offset == DVec3::ZERO {
                features
            } else {
                features.translated(offset)
            };
            let lineage = inner.lineage.through_transform(&shape, |shape| {
                let scaled = shape.scaled_uniform(DVec3::ZERO, uniform);
                if offset == DVec3::ZERO {
                    scaled
                } else {
                    scaled.translated(offset)
                }
            });
            let collisions = moved_collisions(inner.collisions, &|p| p * uniform + offset);
            BuiltShape {
                shape,
                lineage,
                features,
                collisions,
            }
            .named(node.tag.as_deref())
        }
        Op::Offset { child, distance } => {
            if *distance <= 0.0 {
                bail!(
                    "node {id} ({label}) offsets inward by {distance} mm; the B-rep \
                     backend only grows so far"
                );
            }

            // Growing a box is done in closed form rather than by asking OCCT
            // to offset it. The Minkowski sum of a cuboid with a ball of radius
            // r is the cuboid grown by r on every side with all twelve edges
            // rounded to r — not an approximation of the offset, the offset
            // itself. Preferred over the kernel's own thick-solid offset for a
            // concrete reason: that one returns a solid whose faces are
            // oriented inside-out, so a *later* offset silently runs the wrong
            // way. Measured — offsetting a 70x45x28 result inward by 2 mm
            // returns 74x49x32, growing where it should shrink. Filleting
            // produces a shape that offsets correctly afterwards, which matters
            // the moment anyone writes `.offset(3).shell(2)`.
            let (inner, inner_offset) = peel_translations(doc, *child, offset)?;
            if let Op::Cuboid { size } = &doc.node(inner)?.op {
                breadcrumb(&format!(
                    "offset node {id} ({label}) by {distance} mm as a rounded box"
                ));
                let h = DVec3::new(
                    size.x / 2.0 + distance,
                    size.y / 2.0 + distance,
                    size.z / 2.0 + distance,
                );
                let mut grown =
                    AdHocShape::make_box_point_point(inner_offset - h, inner_offset + h).0;
                // Every edge, deliberately: on a box that is the whole boundary
                // of the rounded region, not a selection to get wrong.
                grown.fillet(*distance);
                // The fillet builder returns a compound wrapping the solid.
                // Left as a compound, the boolean in a later `shell` or `cut`
                // succeeds and produces nothing at all.
                return Ok(BuiltShape::untracked(grown.single_solid().unwrap_or(grown)).named(node.tag.as_deref()));
            }

            let solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "offsets", *child, &solid)?;
            let before = bbox(&solid.shape);

            breadcrumb(&format!("offset node {id} ({label}) by {distance} mm"));
            // A treated body arrives as a compound around its one solid, and
            // the thick-solid builder wants the solid itself.
            let input = solid.shape.single_solid().unwrap_or_else(|| solid.shape.clone());
            let grown = input.offset_surface(*distance);

            // The thick-solid offset of anything with a fillet on it comes
            // back with its faces oriented inward: right size, right shape,
            // and every later boolean treats it as the whole of space minus
            // the part, so a cut with it removes everything and a union with
            // it keeps nothing. The bounding box cannot see that;
            // `facing_outward` can, and turns it (shape healing does not).
            // Measured on `box(50,30,20).edges("|Z").fillet(5).offset(1)`,
            // which cut nothing out of a box until this was here.
            let Some(closed) = grown.closed_solid() else {
                bail!(
                    "node {id} ({label}) offsets {} by {distance} mm, and the kernel's offset \
                     of it did not close into one solid. That happens where two faces of the part \
                     are closer than twice the offset, a slot or notch the grown faces would \
                     close, and on combined or treated shapes. Offset by less, offset the \
                     primitives before combining them, or draw the grown shape directly",
                    op_phrase(&doc.node(*child)?.op)
                );
            };
            let grown = facing_outward(closed, &|| {
                format!("node {id} ({label})'s offset by {distance} mm")
            })?;

            let slip = offset_slip(before, bbox(&grown), *distance);
            if slip > SLIP_TOLERANCE_MM {
                bail!(
                    "node {id} ({label}) offsets {} by {distance} mm, and the \
                     kernel returned a shape {slip:.2} mm from where it must be. \
                     OCCT's thick-solid offset is exact on a single primitive but \
                     silently discards parts of a boolean result, so this is \
                     refused rather than shown. Offset the primitives before \
                     combining them",
                    op_phrase(&doc.node(*child)?.op)
                );
            }
            if let Some(crossing) = self_crossing(&grown, None) {
                bail!(
                    "node {id} ({label}) offsets {} by {distance} mm, and {crossing}. Where two \
                     faces of the part are closer than twice the offset — a slot or a notch \
                     narrower than that — the grown faces run through each other. Offset by \
                     less, or draw the grown shape directly",
                    op_phrase(&doc.node(*child)?.op)
                );
            }
            BuiltShape {
                shape: grown,
                lineage: EdgeLineage::default(),
                features: solid.features,
                collisions: solid.collisions,
            }
            .named(node.tag.as_deref())
        }

        Op::Shell { child, thickness, corners } => {
            if *thickness <= 0.0 {
                bail!("node {id} ({label}) shells to {thickness} mm, which is not a wall");
            }
            let solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "shells", *child, &solid)?;
            let before = bbox(&solid.shape);

            // Hollow by subtracting a shrunken copy of yourself.
            //
            // OCCT's own `hollow` wants to be told which face to open and, given
            // none, shrinks the solid instead of hollowing it — measured: a
            // 64x39x22 box shelled by 2 mm comes back a *solid* 60x35x18 box.
            // That failure is the tool. A shrunken solid is exactly the cavity
            // this needs, so shelling is "the shape, minus itself moved inward",
            // which leaves the outer surface untouched by construction.
            breadcrumb(&format!(
                "shrink node {id} ({label}) by {thickness} mm to form the cavity"
            ));
            let what = op_phrase(&doc.node(*child)?.op);
            // The kernel hands back the inward offset of a boolean result as a
            // bare shell, which a boolean reads as nothing.
            let join = match corners {
                ShellCorners::Round => OffsetJoin::Arc,
                ShellCorners::Sharp => OffsetJoin::Intersection,
            };
            let Some(cavity) = solid.shape.clone().offset_surface_joined(-thickness, join).closed_solid() else {
                bail!(
                    "node {id} ({label}) shells {what} by {thickness} mm, and the kernel's \
                     inward offset of it did not close into a cavity. That happens where the \
                     part is thinner than twice the wall or a round on it is tighter than the \
                     wall, so the wall has nowhere to go. Thin the wall, or shell the pieces \
                     before combining them"
                );
            };
            let cavity = facing_outward(cavity, &|| format!("node {id} ({label})'s cavity"))?;

            // The inward offset has the same silent-failure mode as the outward
            // one, and here it would be invisible: a lost body leaves the outer
            // shape correct and simply fails to hollow part of it. Check the
            // cavity itself, before it is subtracted and the evidence is gone.
            let slip = offset_slip(before, bbox(&cavity), -thickness);
            if slip > SLIP_TOLERANCE_MM {
                let corner = match corners {
                    ShellCorners::Round => {
                        ", where the round a shell puts in an inside corner has no room (corners: \"sharp\" keeps the corner instead)"
                    }
                    ShellCorners::Sharp => "",
                };
                bail!(
                    "node {id} ({label}) shells {what} by {thickness} mm, and the cavity's \
                     extent is {slip:.2} mm off where a {thickness} mm shrink puts it: the \
                     kernel dropped part of the shape. That happens at a step or lobe narrower \
                     than the wall{corner}, and at a part combined from several solids: shell \
                     the pieces before combining them"
                );
            }
            if let Some(crossing) = self_crossing(&cavity, None) {
                bail!(
                    "node {id} ({label}) shells {what} by {thickness} mm, and the cavity \
                     the kernel made for it is wrong: {crossing}. Where the part is thinner than \
                     twice the wall, the walls from either side run through each other. Thin the \
                     wall, or thicken the part there"
                );
            }

            // What a shell is: the cavity lies `thickness` inside the part
            // everywhere. Sampled over the cavity's faces: every sample inside
            // the part and no nearer its boundary than `thickness` — a fold,
            // or a cavity reaching the outside, reads here, with where — and
            // with a round join no further either, since every point of that
            // offset is exactly `thickness` away; a sharp join runs its faces
            // past `thickness` into a corner, which is what it is for.
            let reach = thickness + 2.0 * SLIP_TOLERANCE_MM;
            let samples = cavity.face_grid(8);
            let states = solid.shape.classify_points(&samples, 1e-7);
            let mut nearest = solid.shape.nearest_boundary();
            let mut thinnest: Option<(f64, DVec3)> = None;
            let mut beyond: Option<DVec3> = None;
            for (p, state) in samples.iter().zip(states) {
                let depth = match state {
                    PointState::Inside => nearest.nearest_within(*p, reach).map(|b| b.distance),
                    _ => Some(0.0),
                };
                match depth {
                    Some(d) if thinnest.is_none_or(|(t, _)| d < t) => thinnest = Some((d, *p)),
                    None if beyond.is_none() => beyond = Some(*p),
                    _ => {}
                }
            }
            if let Some((d, at)) = thinnest.filter(|(d, _)| *d < thickness - SLIP_TOLERANCE_MM) {
                bail!(
                    "node {id} ({label}) shells {what} by {thickness} mm, and the wall measures \
                     {d:.3} mm near ({:.1}, {:.1}, {:.1}), thinner than asked: the kernel's \
                     cavity is not the part stepped {thickness} mm inward there. Thin the wall, \
                     or thicken the part there",
                    at.x,
                    at.y,
                    at.z
                );
            }
            if let (ShellCorners::Round, Some(at)) = (corners, beyond) {
                bail!(
                    "node {id} ({label}) shells {what} by {thickness} mm, and the cavity lies more \
                     than {reach:.2} mm inside the part near ({:.1}, {:.1}, {:.1}), where the wall \
                     is {thickness} mm: the kernel's cavity is not the part stepped inward there. \
                     Shell the pieces before combining them",
                    at.x,
                    at.y,
                    at.z
                );
            }

            breadcrumb(&format!("hollow node {id} ({label})"));
            let hollowed = solid.shape.subtract(&cavity);
            // The cavity's faces come from an offset with no history, so the shell made them.
            let makers = FaceMakers::through([&solid.lineage.makers], |face| evolved_face(face, &hollowed));
            let hollow = hollowed.shape;
            // The cavity lies inside the part, so the hollow part holds the
            // difference of the two volumes, to the volume integral's own noise:
            // 2e-6 of the part on a revolved B-spline wall (docs/GOTCHAS.md,
            // "`shell` refused every revolved B-spline wall"). What is left to
            // catch here is a cut that removed nothing or too much.
            let (outer, inner, left) = (solid.shape.signed_volume(), cavity.signed_volume(), hollow.signed_volume());
            if !(inner > 0.0) || (left - (outer - inner)).abs() > 1e-4 * outer.abs() + 1e-3 {
                bail!(
                    "node {id} ({label}) shells {what} by {thickness} mm, and the result holds \
                     {left:.3} mm³ where the part's {outer:.3} mm³ less its {inner:.3} mm³ cavity \
                     is {:.3} mm³: the cut did not take the cavity out of the part cleanly. Thin \
                     the wall, or shell the pieces before combining them",
                    outer - inner
                );
            }
            BuiltShape {
                shape: hollow,
                lineage: EdgeLineage { makers, ..EdgeLineage::default() },
                features: solid.features,
                collisions: solid.collisions,
            }
            .named(node.tag.as_deref())
        }

        Op::BridgeHoles { child, layer, up, on } => {
            if !(layer.is_finite() && *layer > 0.0 && *layer <= 1.0) {
                bail!(
                    "node {id} ({label}) steps by {layer} mm a layer, and a layer is the printer's \
                     layer height: above 0 and at most 1 mm, 0.2 for most prints"
                );
            }
            let up = up.map_or(DVec3::Z, v);
            if !(up.is_finite() && up.length() > 1e-9) {
                bail!("node {id} ({label}) prints up ({}, {}, {}), which points nowhere", up.x, up.y, up.z);
            }
            let up = up.normalize();
            let call = node.op.print_trick_call().unwrap_or_default();
            let solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "bridges the holes of", *child, &solid)?;
            refuse_unknown_trick_tags(id, label, &call, on, &solid)?;
            breadcrumb(&format!("find the ceilings node {id} ({label}) steps over"));
            let tags = face_tags_in_order(doc, &solid);
            let steps = crate::stepped::steps(&solid.shape, up, *layer, &tags, on);
            let two = 2.0 * layer;
            let place = |p: DVec3| {
                let p = (p * 100.0).round() / 100.0 + DVec3::ZERO;
                format!("({:.2}, {:.2}, {:.2})", p.x, p.y, p.z)
            };
            let quoted = |tags: &[String]| tags.iter().map(|t| js_string(t)).collect::<Vec<_>>().join(", ");
            if let Some(tag) = on.iter().find(|tag| !steps.named.contains(tag)) {
                let faces = tags.iter().filter(|carried| carried.contains(tag)).count();
                bail!(
                    "node {id} ({label}) {call} cannot step what on names: {} names {faces} face{} and no hole \
                     opening up out of a flat ceiling that faces down printed up {}. Tag the cutter of the hole, or of \
                     the pocket whose ceiling it opens out of, or name the way the body prints: .printedUp() on the \
                     body, or {{ up }} here",
                    js_string(tag),
                    if faces == 1 { "" } else { "s" },
                    crate::perceive::axis_name(up.to_array())
                );
            }
            if let Some((naming, at)) = steps.named_left.first() {
                bail!(
                    "node {id} ({label}) {call} cannot step what on names: the hole {} names{} at {} is not open \
                     straight up out of its ceiling for {two} mm, two layers: its roof is thinner than that, or it \
                     narrows. Thicken the roof, or step by a thinner layer: {{ layer: {} }}",
                    quoted(naming),
                    if steps.named_left.len() > 1 { format!(", the first of {}", steps.named_left.len()) } else { String::new() },
                    place(*at),
                    layer / 2.0
                );
            }
            if let Some((naming, at, other, others_tags)) = steps.crossed.first() {
                let name_it = match others_tags.as_slice() {
                    [] => "tag its cutter and name it too".to_string(),
                    [one] => format!("name it too, by its tag {}", js_string(one)),
                    many => format!("name it too, by one of its tags {}", quoted(many)),
                };
                bail!(
                    "node {id} ({label}) {call} cannot step what on names: the slot over the hole {} names at {} runs \
                     through the hole at {}, which on does not name. Holes side by side along the strands share one \
                     slot; {name_it}, or step neither",
                    quoted(naming),
                    place(*at),
                    place(*other)
                );
            }
            if steps.tools.is_empty() {
                let left = match steps.left.first() {
                    Some(at) => format!(
                        "; {} hole(s) in a ceiling were left as drawn, the first at ({:.2}, {:.2}, {:.2}): \
                         not open straight up for {two} mm, two layers",
                        steps.left.len(),
                        at.x,
                        at.y,
                        at.z
                    ),
                    None => String::new(),
                };
                bail!(
                    "node {id} ({label}) found no hole to step over: printed up ({}, {}, {}), no flat \
                     ceiling facing down has a hole opening up out of it{left}. Take .bridgeHoles() off, \
                     or name the way the body prints: .bridgeHoles({{ up: \"-z\" }})",
                    up.x, up.y, up.z
                );
            }
            breadcrumb(&format!("cut the steps of node {id} ({label}) over {} hole(s)", steps.stepped));
            let before = solid.shape.signed_volume();
            // Only under `on`: a plain call keeps the lineage it always had, so a saved check on a tag reads the same.
            let tools: Vec<BuiltShape> = steps.tools.into_iter().map(|(tool, tags)| BuiltShape::tool(tool, if on.is_empty() { &[] } else { &tags })).collect();
            let cut = boolean_in_layers(solid, tools, true, node.tag.as_deref());
            let (shape, lineage) = unified_tracked(cut.shape, cut.lineage);
            // A step is cut in material: less taken than the steps hold is a
            // roof thinner than two layers, or another cut inside them.
            let took = before - shape.signed_volume();
            if (took - steps.takes_mm3).abs() > 1e-6 * before.abs() + 1e-4 {
                bail!(
                    "node {id} ({label}) stepped over {} hole(s) and took {took:.4} mm³ where its steps \
                     hold {:.4} mm³: the material over a ceiling is not solid for {two} mm, two layers, \
                     round its holes. Thicken the roof the holes pass through to more than that, or \
                     step by a thinner layer",
                    steps.stepped,
                    steps.takes_mm3
                );
            }
            BuiltShape { shape, lineage, features: cut.features, collisions: cut.collisions }
        }

        Op::TeardropHoles { child, flat, up, on } => {
            let up = up.map_or(DVec3::Z, v);
            if !(up.is_finite() && up.length() > 1e-9) {
                bail!("node {id} ({label}) prints up ({}, {}, {}), which points nowhere", up.x, up.y, up.z);
            }
            let up = up.normalize();
            let call = node.op.print_trick_call().unwrap_or_default();
            let solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "points the holes of", *child, &solid)?;
            refuse_unknown_trick_tags(id, label, &call, on, &solid)?;
            breadcrumb(&format!("find the holes node {id} ({label}) points the roofs of"));
            let tags = face_tags_in_order(doc, &solid);
            let holes = crate::teardrop::holes(&solid.shape, up, *flat, &tags);
            if !on.is_empty() {
                for tag in on {
                    let kinds = || -> Vec<String> {
                        let described = crate::perceive::describe_faces(&solid.shape);
                        described.into_iter().zip(&tags).filter(|(_, carried)| carried.contains(tag)).map(|(face, _)| face.surface.kind).collect()
                    };
                    if let Some(why) = crate::teardrop::why_not(tag, &holes, &kinds, up, *flat) {
                        bail!("node {id} ({label}) {call} cannot point what on names: {why}");
                    }
                }
            }
            let drops = crate::teardrop::Teardrops::of(holes.iter().filter(|hole| on.is_empty() || hole.named_by(on)));
            if drops.tools.is_empty() {
                match drops.left.first() {
                    Some(at) => bail!(
                        "node {id} ({label}) found {} round hole(s) on their side and pointed none: the first, its \
                         roof at ({:.2}, {:.2}, {:.2}), has too little material over it for the point, 0.41 of its \
                         radius. Give .teardropHoles({{ flat: true }}), which ends at the top of the hole, or thicken \
                         the roof",
                        drops.left.len(),
                        at.x,
                        at.y,
                        at.z
                    ),
                    None => bail!(
                        "node {id} ({label}) found no round hole to point the roof of: printed up ({}, {}, {}), no \
                         hole lies square to that with its whole roof, 45° each side of its top. Take \
                         .teardropHoles() off, or name the axis that points up on the printer, square to the \
                         holes: .teardropHoles({{ up: \"+y\" }})",
                        up.x,
                        up.y,
                        up.z
                    ),
                }
            }
            breadcrumb(&format!("cut the teardrops of node {id} ({label}) over {} hole(s)", drops.tools.len()));
            let before = solid.shape.signed_volume();
            // Only under `on`: a plain call keeps the lineage it always had, so a saved check on a tag reads the same.
            let tools: Vec<BuiltShape> = drops.tools.into_iter().map(|(tool, tags)| BuiltShape::tool(tool, if on.is_empty() { &[] } else { &tags })).collect();
            let cut = boolean_in_layers(solid, tools, true, node.tag.as_deref());
            let (shape, lineage) = unified_tracked(cut.shape, cut.lineage);
            // A teardrop only takes material over its hole, and never more than its point holds.
            let took = before - shape.signed_volume();
            let noise = 1e-6 * before.abs() + 1e-4;
            if took < -noise || took > drops.takes_at_most_mm3 + noise {
                bail!(
                    "node {id} ({label}) pointed the roofs of {} hole(s) and took {took:.4} mm³ where the \
                     points hold at most {:.4} mm³: the kernel cut something other than the teardrops. \
                     Take {call} off and report the part",
                    drops.holes - drops.left.len(),
                    drops.takes_at_most_mm3
                );
            }
            BuiltShape { shape, lineage, features: cut.features, collisions: cut.collisions }
        }

        Op::SplitAt { child, level, over, up } => {
            let up = up.map_or(DVec3::Z, v);
            if !(up.is_finite() && up.length() > 1e-9) {
                bail!("node {id} ({label}) prints up ({}, {}, {}), which points nowhere", up.x, up.y, up.z);
            }
            let up = up.normalize();
            if !level.is_finite() {
                bail!("node {id} ({label}) splits at height {level}, and a height is a number of mm: .splitAt(3)");
            }
            let solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "splits", *child, &solid)?;
            breadcrumb(&format!("split node {id} ({label}) at {level} mm"));
            let seed = if up.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
            let u = up.cross(seed).normalize();
            let frame = [u, up.cross(u), up];
            let (lo, hi) = crate::stepped::in_frame(&solid.shape, frame[0], frame[1], up)
                .bounds_optimal()
                .ok_or_else(|| anyhow::anyhow!("node {id} ({label}) splits a shape with no extent"))?;
            // The plane is written in the node's own frame; the shape is built where its translations put it.
            let plane = level + offset.dot(up);
            if !(plane > lo.z + 1e-6 && plane < hi.z - 1e-6) {
                bail!(
                    "node {id} ({label}) splits at height {level}, and the shape runs from {:.3} to {:.3} that way up: \
                     the plane misses it and one side would be empty. Give a height between the two, \
                     the one print_check names for the ceiling",
                    lo.z - offset.dot(up),
                    hi.z - offset.dot(up)
                );
            }
            let (from, to) = if *over { (plane, hi.z + crate::overhang::SPLIT_BEYOND_MM) } else { (lo.z - crate::overhang::SPLIT_BEYOND_MM, plane) };
            let tool = crate::overhang::slab(frame, ((lo.x, lo.y), (hi.x, hi.y)), from, to);
            let met = BooleanShape::common(&solid.shape, &tool);
            if met.shape.faces().count() == 0 {
                bail!("node {id} ({label}) splits at height {level} and nothing lies {} the plane; give a height inside the shape", if *over { "over" } else { "under" });
            }
            let mut lineage = solid.lineage.through_boolean_all(vec![EdgeLineage::primitive(&tool, None)], &met, None, false);
            // A feature's solid is what it was before the split: nothing for a later cut to be measured against.
            lineage.solids_by_source.clear();
            let (shape, lineage) = unified_tracked(met.shape, lineage);
            BuiltShape { shape, lineage, features: solid.features, collisions: solid.collisions }.named(node.tag.as_deref())
        }

        Op::Piece { child, index, of } => {
            let whole = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "takes a piece of", *child, &whole)?;
            breadcrumb(&format!("take piece {} of {of} from node {child} for node {id} ({label})", index + 1));
            let mut solids: Vec<(DVec3, Shape)> = whole
                .shape
                .solids()
                .into_iter()
                .map(|solid| {
                    let (lo, hi) = bbox(&solid);
                    ((lo + hi) / 2.0, solid)
                })
                .collect();
            if solids.len() != *of || index >= of {
                let fix = match solids.len() {
                    1 => "use the shape as it is, without .pieces()".to_owned(),
                    n => format!("write .pieces({n})"),
                };
                bail!("node {id} ({label}) asks for {of} pieces, and the shape is in {}: {fix}", solids.len());
            }
            // Along x, then y, then z, by each piece's centre to the micron: an order the author can read off the part.
            let key = |c: &DVec3| [(c.x * 1e3).round(), (c.y * 1e3).round(), (c.z * 1e3).round()];
            solids.sort_by(|a, b| {
                let (ka, kb) = (key(&a.0), key(&b.0));
                ka[0].total_cmp(&kb[0]).then(ka[1].total_cmp(&kb[1])).then(ka[2].total_cmp(&kb[2]))
            });
            let shape = solids.swap_remove(*index).1;
            let lineage = whole.lineage.through_transform(&shape, |sub| sub);
            BuiltShape { shape, lineage, features: whole.features, collisions: whole.collisions }.named(node.tag.as_deref())
        }

        Op::SurfaceExtrude { curve, closed, height } => surfaces::surface_extrude(node, id, offset, curve, *closed, *height)?,
        Op::SurfaceRevolve { curve, closed, degrees } => surfaces::surface_revolve(node, id, offset, curve, *closed, *degrees)?,
        Op::SurfaceLoft { sections, closed, smooth } => surfaces::surface_loft(node, id, offset, sections, *closed, *smooth)?,
        Op::SurfaceSweep { curve, closed, path, bend, helix, spline } => {
            surfaces::surface_sweep(node, id, offset, curve, *closed, path, *bend, helix.as_ref(), spline)?
        }
        Op::Patch { child, selector, expect, tangent } => {
            surfaces::patch(doc, node, id, offset, *child, selector, expect.as_ref(), *tangent)?
        }
        Op::Stitch { children, tolerance, solid } => surfaces::stitch(doc, node, id, offset, children, *tolerance, *solid)?,
        Op::Trim { child, tool, plane, keep } => surfaces::trim(doc, node, id, offset, *child, *tool, plane.as_ref(), *keep)?,
        Op::Thicken { child, thickness, side } => surfaces::thicken(doc, node, id, offset, *child, *thickness, *side)?,
        Op::OffsetSurface { child, distance } => surfaces::offset_surface(doc, node, id, offset, *child, *distance)?,

        Op::Fillet {
            child,
            radius,
            target,
            recipe,
        } => {
            if *radius <= 0.0 {
                bail!("node {id} ({label}) fillets by {radius} mm, which is not a radius");
            }
            if recipe.corner != FilletCorner::RollingBall {
                bail!(
                    "node {id} ({label}) requests fillet corner \"setback\", but the exact backend \
                     currently supports only \"rollingBall\"",
                );
            }
            let (continuity, verb) = match recipe.continuity {
                FilletContinuity::Tangent => (BlendContinuity::Tangent, "fillets"),
                FilletContinuity::Curvature => (BlendContinuity::Curvature, "smooths"),
            };
            let mut solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, verb, *child, &solid)?;
            let selected = select_edge_target(&solid.shape, target, &solid.lineage, id, label)?;
            let count = selected.report.edges;
            solid.features.add_resolved(selected.report.clone());
            if continuity == BlendContinuity::Curvature {
                if let Some(corner) = smoothed_corner(&selected.edges) {
                    bail!(
                        "node {id} ({label}) smooths {count} edge(s) by {radius} mm, and {corner}. \
                         A curvature-continuous blend has no corner patch where three or more of \
                         its edges meet: the kernel's would leave the corner 2.8° off tangent, \
                         measured. Smooth edges that run face to face, and fillet() the ones \
                         that meet at a corner."
                    );
                }
            }
            breadcrumb(&format!(
                "{verb} node {id} ({label}) {radius} mm on {count} selected edge(s)"
            ));
            let kind = TreatmentKind::Fillet(*radius, continuity);
            if let Some(built) = treat_before_cuts(doc, node, id, label, *child, kind, target, &selected, offset)? {
                return Ok(built);
            }
            apply_treatment(node.tag.as_deref(), id, label, kind, solid, &selected)?
        }

        Op::Chamfer {
            child,
            distance,
            target,
            recipe,
            unequal,
        } => {
            if !(distance.is_finite() && *distance > 0.0) {
                bail!("node {id} ({label}) chamfers by {distance} mm, which is not a distance");
            }
            if let Some(legs) = unequal {
                let call = format!("node {id} ({label}) chamfers by {distance} mm {}", legs.written());
                match (legs.other, legs.angle) {
                    (Some(other), None) if other.is_finite() && other > 0.0 => {}
                    (None, Some(angle)) if angle > 0.0 && angle < 180.0 => {}
                    (Some(other), None) => bail!("{call}, and an `other` of {other} mm is not a distance: give the leg on each edge's other face, above zero"),
                    (None, Some(angle)) => bail!(
                        "{call}, and {angle}° is not an angle a bevel can make with the face its distance lies on: \
                         give one above 0° and below the turn between the edge's two faces, 90° on a square edge"
                    ),
                    (Some(_), Some(_)) => bail!("{call}, and `other` and `angle` each fix the bevel on their own: keep one of the two"),
                    (None, None) => bail!(
                        "{call}, which names the face its distance lies on and nothing for the face across the edge: \
                         add other: <mm>, or angle: <degrees>"
                    ),
                }
            }
            if recipe.corner != ChamferCorner::Chamfer {
                let corner = match recipe.corner {
                    ChamferCorner::Chamfer => "chamfer",
                    ChamferCorner::Miter => "miter",
                    ChamferCorner::Blend => "blend",
                };
                bail!(
                    "node {id} ({label}) requests chamfer corner {corner:?}, but the exact backend currently supports only \"chamfer\"",
                );
            }
            let mut solid = build_node(doc, *child, offset)?;
            surfaces::require_solid(doc, id, label, "chamfers", *child, &solid)?;
            let selected = select_edge_target(&solid.shape, target, &solid.lineage, id, label)?;
            let count = selected.report.edges;
            solid.features.add_resolved(selected.report.clone());
            breadcrumb(&format!(
                "chamfer node {id} ({label}) {distance} mm on {count} selected edge(s)"
            ));
            let kind = TreatmentKind::Chamfer(*distance, unequal.as_ref());
            if let Some(built) = treat_before_cuts(doc, node, id, label, *child, kind, target, &selected, offset)? {
                return Ok(built);
            }
            apply_treatment(node.tag.as_deref(), id, label, kind, solid, &selected)?
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polygon_wire(points: &[[f64; 2]]) -> Wire {
        let edges: Vec<Edge> = points
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let b = points[(i + 1) % points.len()];
                Edge::segment(DVec3::new(a[0], a[1], 0.0), DVec3::new(b[0], b[1], 0.0))
            })
            .collect();
        Wire::from_edges(&edges)
    }

    /// The rule every inset is held to, on wires drawn by hand: a valley's
    /// corner is allowed exactly as far as the two offsets meet, and every
    /// other departure from the distance is named for what it is.
    #[test]
    fn an_inset_is_measured_point_by_point_with_only_a_valley_allowed_past_the_distance() {
        let l = polygon_wire(&[[0.0, 0.0], [100.0, 0.0], [100.0, 60.0], [60.0, 60.0], [60.0, 100.0], [0.0, 100.0]]);
        let right = polygon_wire(&[[10.0, 10.0], [90.0, 10.0], [90.0, 50.0], [50.0, 50.0], [50.0, 90.0], [10.0, 90.0]]);
        let report = l.measure_inset(&right, 10.0, SLIP_TOLERANCE_MM).unwrap();
        assert!(report.short_mm < 1e-6 && report.excess_mm < 1e-6, "{report:?}");
        // The corner opposite (60,60) sits on the bisector 10·√2 from it.
        assert!((report.valley_mm - 10.0 * 2f64.sqrt()).abs() < 1e-6, "{report:?}");
        assert!(report.valley_at.distance(DVec3::new(50.0, 50.0, 0.0)) < 1e-6, "{report:?}");
        assert!(report.area_mm2 < report.outline_area_mm2);

        // Pulled past where the offsets meet, the same corner is excess with
        // no valley to explain it, at the point it was measured.
        let too_deep = polygon_wire(&[[10.0, 10.0], [90.0, 10.0], [90.0, 50.0], [45.0, 45.0], [50.0, 90.0], [10.0, 90.0]]);
        let report = l.measure_inset(&too_deep, 10.0, SLIP_TOLERANCE_MM).unwrap();
        assert!((report.excess_mm - (15.0 * 2f64.sqrt() - 10.0)).abs() < 1e-6, "{report:?}");
        assert!(report.excess_at.distance(DVec3::new(45.0, 45.0, 0.0)) < 1e-6, "{report:?}");

        // A fold or a wall thinner than asked is short, wherever a wrong offset
        // leaves the rest.
        let square = polygon_wire(&[[-10.0, -10.0], [10.0, -10.0], [10.0, 10.0], [-10.0, 10.0]]);
        let shifted = polygon_wire(&[[-7.0, -8.0], [9.0, -8.0], [9.0, 8.0], [-7.0, 8.0]]);
        let report = square.measure_inset(&shifted, 2.0, SLIP_TOLERANCE_MM).unwrap();
        assert!((report.short_mm - 1.0).abs() < 1e-6, "{report:?}");
        assert!((report.short_at.x - 9.0).abs() < 1e-6, "{report:?}");
        assert!((report.excess_mm - 1.0).abs() < 1e-6, "{report:?}");
        assert!((report.excess_at.x + 7.0).abs() < 1e-6, "{report:?}");

        // A step shallower than the distance: the corner at (87,30) is nearer
        // the right edge (13 mm) than the corner it belongs to (10·√2), and
        // lies on the step edge's offset line, so it is the valley's.
        let step = polygon_wire(&[[0.0, 0.0], [100.0, 0.0], [100.0, 40.0], [97.0, 40.0], [97.0, 60.0], [0.0, 60.0]]);
        let kept = polygon_wire(&[[10.0, 10.0], [90.0, 10.0], [90.0, 30.0], [87.0, 30.0], [87.0, 50.0], [10.0, 50.0]]);
        let report = step.measure_inset(&kept, 10.0, SLIP_TOLERANCE_MM).unwrap();
        assert!(report.short_mm < 1e-6 && report.excess_mm < 1e-6, "{report:?}");
        assert!((report.valley_mm - 10.0 * 2f64.sqrt()).abs() < 1e-6, "{report:?}");
    }

    /// A face's normals from one projector are `Face::normal_at`'s, to the bit,
    /// on every kind of face a part is made of: planes, a revolved spline, a
    /// skinned loft and a fillet.
    #[test]
    fn a_face_s_normals_from_one_projector_are_each_point_s_own() {
        let part = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"revolve","profile":[[0,0],[12,0],{"spline":[[14,6],[9,14]]},[6,20],[0,20]]},
            {"op":"loft","sections":[
                {"z":0,"outline":[[-8,-8],[8,-8],{"through":[11,0]},[8,8],[-8,8]]},
                {"z":8,"outline":[[-6,-7],[7,-6],{"through":[10,1]},[6,7],[-7,6]]},
                {"z":16,"outline":[[-5,-5],[5,-5],{"through":[7,0]},[5,5],[-5,5]]}]},
            {"op":"translate","child":1,"by":{"x":0,"y":0,"z":18}},
            {"op":"union","children":[0,2],"blend":0},
            {"op":"fillet","child":3,"radius":1,"selector":">Z"}
        ]}));
        let shape = build(&part).unwrap();
        let mut asked = 0;
        for face in shape.faces() {
            let mut normals = face.normals();
            for edge in face.edges() {
                for at in [edge.start_point(), edge.end_point()] {
                    assert_eq!(normals.at(at).to_array().map(f64::to_bits), face.normal_at(at).to_array().map(f64::to_bits));
                    asked += 1;
                }
            }
        }
        assert!(asked > 40, "{asked} points");
    }

    /// A curve meeting an edge at a re-entrant corner offsets, and its corner
    /// lands where two edges' would: on the bisector of the tangents,
    /// `distance / cos(turn / 2)` from the corner. OCCT's offset builder
    /// failed every such outline until
    /// `vendor/occt-sys/patches/0008-offset-a-curve-past-a-re-entrant-corner.patch`.
    #[test]
    fn a_curve_meeting_an_edge_at_a_re_entrant_corner_insets_to_the_corner_two_edges_would() {
        use opencascade::curve::InsetOutcome;
        let p = |x: f64, y: f64| DVec3::new(x, y, 0.0);
        // The Bezier arrives at (40,125) heading 9.46° below the edge that
        // leaves it toward (0,125): a 9.46° turn toward the inside.
        let bezier = Edge::bspline(&[p(200.0, 100.0), p(170.0, 140.0), p(100.0, 135.0), p(40.0, 125.0)], &[0.0, 1.0], &[4, 4], 3).unwrap();
        let outline = Wire::from_edges(&[
            Edge::segment(p(0.0, 0.0), p(200.0, 0.0)),
            Edge::segment(p(200.0, 0.0), p(200.0, 100.0)),
            bezier,
            Edge::segment(p(40.0, 125.0), p(0.0, 125.0)),
            Edge::segment(p(0.0, 125.0), p(0.0, 0.0)),
        ]);
        let InsetOutcome::Built(inset, report) = outline.inset(10.0, SLIP_TOLERANCE_MM).unwrap() else {
            panic!("the offset builder gave up on a curve meeting an edge at a re-entrant corner");
        };
        let edges: Vec<Edge> = inset.to_shape().edges().collect();
        assert_eq!(edges.len(), 5);
        assert!(report.short_mm < SLIP_TOLERANCE_MM && report.excess_mm < SLIP_TOLERANCE_MM, "{report:?}");
        // 10 / cos(4.73°) = 10.034 from (40,125), on the edge's offset y = 115:
        // 0.034 past the distance, which is under the tolerance and so not
        // a valley the report has to name, but exactly the corner two edges
        // would make.
        let turn = (10f64 / 60.0).atan();
        let corner = p(40.0, 125.0) + DVec3::new((turn / 2.0).sin(), -(turn / 2.0).cos(), 0.0) * (10.0 / (turn / 2.0).cos());
        assert!((corner.y - 115.0).abs() < 1e-9);
        assert!(
            edges.iter().any(|e| e.start_point().distance(corner) < 1e-3 || e.end_point().distance(corner) < 1e-3),
            "no inset vertex at {corner:?}: {:?}",
            edges.iter().map(|e| (e.start_point(), e.end_point())).collect::<Vec<_>>()
        );
    }

    /// The first part refused for a curve at a re-entrant corner: a tray
    /// round a ten-point spline that meets a straight edge at a 7° inward
    /// turn, inset 18. The spline is cut at its curvature extrema into four
    /// pieces on the way, each of whose parallels is extended too, and the
    /// 13 mm edge past the corner has no parallel of its own at 18.
    #[test]
    fn a_spline_tray_insets_at_a_depth_its_short_edge_does_not_survive() {
        use opencascade::curve::InsetOutcome;
        let json = r#"[[0,0],[960,0],[960,180],{"spline":[[954.8387096774193,250],[929.0322580645161,320],[877.4193548387096,375],[805.1612903225806,405],[722.5806451612902,410],[619.3548387096774,385],[516.1290322580645,340],[392.258064516129,285],[258.06451612903226,245],[123.87096774193549,228]]},[13,215],[0,215]]"#;
        let entries: Vec<parcad_core::section::SectionEntry> = serde_json::from_str(json).unwrap();
        let section = parcad_core::section::resolve(&entries, "p").unwrap();
        let (outline, _) = section_wire_fitted(&section, |[x, y]| DVec3::new(x, y, -9.0), "p").unwrap();
        let InsetOutcome::Built(inset, report) = outline.inset(18.0, SLIP_TOLERANCE_MM).unwrap() else {
            panic!("the offset builder gave up on the spline tray");
        };
        assert!(report.short_mm < SLIP_TOLERANCE_MM && report.excess_mm < SLIP_TOLERANCE_MM, "{report:?}");
        assert!(report.area_mm2 < report.outline_area_mm2, "{report:?}");
        let edges: Vec<Edge> = inset.to_shape().edges().collect();
        assert_eq!(edges.len(), 7, "{:?}", edges.iter().map(|e| (e.start_point(), e.end_point())).collect::<Vec<_>>());
    }

    #[test]
    fn a_curve_from_a_function_is_measured_against_it_and_refused_past_its_bound() {
        // A quarter circle of radius 10 as one cubic Hermite piece: at its
        // middle it bends 0.152 mm inside the circle, under the remainder's
        // √2 · 10 · (π/2)⁴ / 384 = 0.2255 mm.
        let k = std::f64::consts::FRAC_PI_6 * 10.0;
        let section = |within: f64| {
            let json = format!(
                r#"[[0,0],[10,0],{{"bspline":[[10,{k}],[{k},10]],"knots":[0,0,0,0,1.5707963267948966,1.5707963267948966,1.5707963267948966,1.5707963267948966],"within":{within},"certified":true,"check":[[7.0710678118654755,7.0710678118654755]]}},[0,10]]"#
            );
            let entries: Vec<parcad_core::section::SectionEntry> = serde_json::from_str(&json).unwrap();
            parcad_core::section::resolve(&entries, "quarter").unwrap()
        };
        let place = |p: [f64; 2]| DVec3::new(p[0], p[1], 0.0);
        let (built, deviation) = measuring_fits(|| section_wire(&section(0.2256), place, "quarter"));
        built.unwrap();
        let deviation = deviation.deviation_mm.unwrap();
        assert!((deviation - (10.0 - 6.963495408493621 * std::f64::consts::SQRT_2)).abs() < 1e-6, "{deviation}");
        let (refused, _) = measuring_fits(|| section_wire(&section(0.1), place, "quarter"));
        let err = refused.err().unwrap().to_string();
        assert!(err.contains("past the 1.000e-1 mm the script stated (certified)"), "{err}");
    }

    /// docs/NEXT.md, item 1: a grille that nicks a screw boss. A 30 x 30 x 5
    /// plate with a 6 x 6 x 8 boss on it, cut by a 2 mm slot 3 deep whose
    /// floor runs 1 mm into the boss: 2 x 30 x 2 = 120 mm³ leaves the plate,
    /// which is the target, and 1 x 6 x 1 = 6 mm³ leaves the boss, which the
    /// cut was not for. A tag on the whole union says nothing more and is
    /// not reported; a cut that meets one feature only reports nothing.
    #[test]
    fn a_collision_names_its_two_features_and_the_volume_it_took() {
        let doc: Doc = serde_json::from_str(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":30,"y":30,"z":5},"tag":"plate"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":2.5}},
            {"op":"cuboid","size":{"x":6,"y":6,"z":8},"tag":"boss"},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":9}},
            {"op":"union","children":[1,3],"blend":0,"tag":"body"},
            {"op":"cuboid","size":{"x":2,"y":40,"z":3},"tag":"grille"},
            {"op":"difference","base":4,"tools":[7],"blend":0},
            {"op":"translate","child":5,"by":{"x":3,"y":0,"z":4.5}}]}"#).unwrap();
        let part = build_part(&doc).unwrap();
        assert_eq!(part.collisions.len(), 1, "{:?}", part.collisions);
        let c = &part.collisions[0];
        assert_eq!((c.cut.as_str(), c.target.as_str(), c.feature.as_str()), ("grille", "plate", "boss"));
        assert!((c.removed_mm3 - 6.0).abs() < 1e-6, "{}", c.removed_mm3);
        assert!((DVec3::from_array(c.at) - DVec3::new(2.5, 0.0, 5.5)).length() < 1e-6, "{:?}", c.at);
        assert!((DVec3::from_array(c.extent_mm) - DVec3::new(1.0, 6.0, 1.0)).length() < 1e-6, "{:?}", c.extent_mm);
        assert!((part.shape.signed_volume() - (4500.0 + 288.0 - 126.0)).abs() < 1e-6);

        // The same cut with the boss out of its reach takes from the plate alone.
        let mut alone = doc.clone();
        alone.nodes[7].op = Op::Translate { child: 5, by: V3::new(-10.0, 0.0, 4.5) };
        assert!(build_part(&alone).unwrap().collisions.is_empty());

        // Rotated as a whole, the place turns with the part.
        let mut turned = doc.clone();
        turned.nodes.push(parcad_core::graph::Node {
            op: Op::Rotate { child: 6, axis: V3::new(0.0, 0.0, 1.0), degrees: 90.0 },
            tag: None,
            material: None,
        });
        turned.root = 8;
        let c = &build_part(&turned).unwrap().collisions[0];
        assert!((DVec3::from_array(c.at) - DVec3::new(0.0, 2.5, 5.5)).length() < 1e-6, "{:?}", c.at);
        assert!((DVec3::from_array(c.extent_mm) - DVec3::new(6.0, 1.0, 1.0)).length() < 1e-6, "{:?}", c.extent_mm);
    }

    #[test]
    fn composed_selector_finds_one_physical_box_edge() {
        let shape = AdHocShape::make_box_point_point(
            DVec3::new(-40.0, -30.0, -4.0),
            DVec3::new(40.0, 30.0, 4.0),
        )
        .0;

        // The explorer reaches an edge through both of its neighbouring faces.
        // The selector must pass the physical edge once to the fillet builder.
        let selector = EdgeSelector::Directional(">Z and >Y and |X".to_owned());
        let selected = select_edges(&shape, &selector, &EdgeLineage::default(), 0, "body").unwrap();
        assert_eq!(selected.len(), 1);
    }

    /// The selector a session wrote as `">Z and not |Z"` and could not say:
    /// docs/COIN_HOLDER_REVIEW.md, L2.
    #[test]
    fn a_not_takes_its_edges_out_before_the_extrema_are_taken() {
        let shape = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -10.0, -5.0),
            DVec3::new(20.0, 10.0, 5.0),
        )
        .0;
        let query = |not: Option<EdgeQuery>| {
            EdgeSelector::Query(EdgeQuery {
                dihedral: Some(Dihedral::Convex),
                not: not.map(Box::new),
                ..Default::default()
            })
        };
        let all = select_edges(&shape, &query(None), &EdgeLineage::default(), 0, "body").unwrap();
        assert_eq!(all.len(), 12, "a box has twelve edges and every one is convex");

        // Every outside edge except the four upright ones: the doc comment's
        // own example, and the eight that are left are the two rectangles.
        let without_uprights = select_edges(
            &shape,
            &query(Some(EdgeQuery { parallel: Some(Axis::Z), ..Default::default() })),
            &EdgeLineage::default(),
            0,
            "body",
        )
        .unwrap();
        assert_eq!(without_uprights.len(), 8);

        // The extrema are taken among what survives: the top four edges are
        // all at z = 5, so removing them leaves `at: { z: "max" }` naming the
        // four uprights, whose centres are the next highest.
        let top = EdgeSelector::Query(EdgeQuery {
            at: Some(EdgeExtrema { z: Some(parcad_core::selectors::Extreme::Max), ..Default::default() }),
            ..Default::default()
        });
        let untouched = select_edges(&shape, &top, &EdgeLineage::default(), 0, "body").unwrap();
        assert_eq!(untouched.len(), 4);
        let EdgeSelector::Query(mut with_not) = top else { unreachable!() };
        with_not.not = Some(Box::new(EdgeQuery {
            at: Some(EdgeExtrema { z: Some(parcad_core::selectors::Extreme::Max), ..Default::default() }),
            parallel: Some(Axis::X),
            ..Default::default()
        }));
        let rest = select_edges(&shape, &EdgeSelector::Query(with_not), &EdgeLineage::default(), 0, "body").unwrap();
        assert_eq!(rest.len(), 2, "the top four less the two running along x");
    }

    #[test]
    fn circular_edges_adjacent_to_top_face_select_only_top_hole_rim() {
        let body = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -20.0, -4.0),
            DVec3::new(20.0, 20.0, 4.0),
        )
        .0;
        let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
        let shape = body.subtract(&cutter).shape;
        let selector = EdgeSelector::Query(EdgeQuery {
            generated_by: None,
            curve: Some(CurveKind::Circle),
            role: Some(EdgeRole::Hole),
            adjacent_to: Some(parcad_core::selectors::AdjacentFace {
                face_normal: AxisDirection::PosZ,
            }),
            at: None,
            ..Default::default()
        });

        let selected =
            select_edges(&shape, &selector, &EdgeLineage::default(), 0, "drilled").unwrap();
        assert_eq!(selected.len(), 1);
    }

    #[test]
    fn provenance_keeps_the_first_hole_after_a_later_cut() {
        let body = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -20.0, -4.0),
            DVec3::new(20.0, 20.0, 4.0),
        )
        .0;
        let first_tool = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
        let first_cut = body.subtract(&first_tool);
        let lineage = EdgeLineage::default().through_boolean(
            EdgeLineage::default(),
            &first_cut,
            Some("mount_holes"),
        );

        let second_tool = AdHocShape::make_cylinder(DVec3::new(12.0, 0.0, -8.0), 3.0, 16.0).0;
        let later_cut = first_cut.shape.subtract(&second_tool);
        let lineage = lineage.through_boolean(EdgeLineage::default(), &later_cut, None);
        let selector = EdgeSelector::Query(EdgeQuery {
            generated_by: Some("mount_holes".to_owned()),
            curve: Some(CurveKind::Circle),
            role: Some(EdgeRole::Hole),
            adjacent_to: Some(parcad_core::selectors::AdjacentFace {
                face_normal: AxisDirection::PosZ,
            }),
            at: None,
            ..Default::default()
        });

        let selected = select_edges(&later_cut.shape, &selector, &lineage, 0, "later_cut").unwrap();
        assert_eq!(selected.len(), 1);
    }

    /// The editor offers to swap a directional selector for
    /// `{ generatedBy: tag }`, so this must only report a tag that selects the
    /// *same* edges. A tag covering these and more would make the offered edit
    /// treat edges the author never selected.
    #[test]
    fn a_tag_is_equivalent_only_when_it_selects_exactly_the_same_edges() {
        let body = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -20.0, -4.0),
            DVec3::new(20.0, 20.0, 4.0),
        )
        .0;
        let tool = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
        let cut = body.subtract(&tool);
        let lineage =
            EdgeLineage::default().through_boolean(EdgeLineage::default(), &cut, Some("hole"));

        // The cut creates two rims, top and bottom, and both carry the tag.
        let rim_query = |adjacent| {
            EdgeSelector::Query(EdgeQuery {
                curve: Some(CurveKind::Circle),
                role: Some(EdgeRole::Hole),
                adjacent_to: adjacent,
                ..Default::default()
            })
        };
        let both = select_edges(&cut.shape, &rim_query(None), &lineage, 0, "drilled").unwrap();
        assert_eq!(both.len(), 2);
        let both: Vec<Edge> = both.into_iter().flat_map(|edge| edge.edges).collect();
        assert_eq!(lineage.equivalent_sources(&both), ["hole"]);

        let top = select_edges(
            &cut.shape,
            &rim_query(Some(parcad_core::selectors::AdjacentFace {
                face_normal: AxisDirection::PosZ,
            })),
            &lineage,
            0,
            "drilled",
        )
        .unwrap();
        assert_eq!(top.len(), 1);
        // `hole` also owns the bottom rim, so it is not a replacement for a
        // selector that picked only the top one.
        let top: Vec<Edge> = top.into_iter().flat_map(|edge| edge.edges).collect();
        assert!(lineage.equivalent_sources(&top).is_empty());
    }

    #[test]
    fn edge_expectation_reports_a_topology_change_and_lists_the_edges() {
        let shape = AdHocShape::make_box_point_point(
            DVec3::new(-5.0, -5.0, -5.0),
            DVec3::new(5.0, 5.0, 5.0),
        )
        .0;
        let selector = EdgeSelector::Query(EdgeQuery {
            curve: Some(CurveKind::Line),
            ..Default::default()
        });
        let matched = select_edges(&shape, &selector, &EdgeLineage::default(), 0, "box").unwrap();
        let error = check_edge_expectation(
            EdgeExpectation { count: Some(4), ..Default::default() },
            &matched,
            0,
            &selector,
            7,
            "top_hole_rims",
        )
        .unwrap_err()
        .to_string();

        assert!(error.contains("expected 4 edge(s), but matched 12"), "{error}");
        assert!(error.contains("shortest first"), "{error}");
        assert!(error.contains("10.00 mm line at"), "{error}");
        assert!(error.contains("convex 90°"), "{error}");
    }

    #[test]
    fn a_refusal_that_names_no_node_is_named_by_the_node_it_rose_through() {
        let doc = cube_at(5.0);
        let named = named_at(&doc, 1, anyhow::anyhow!("the curve could not be fitted"));
        assert_eq!(format!("{named:#}"), "node 1 (untagged): the curve could not be fitted");
        let inner = named_at(&doc, 0, anyhow::anyhow!("node 0 (untagged) is a box of 0 x 1 x 1 mm"));
        assert_eq!(format!("{:#}", named_at(&doc, 1, inner)), "node 0 (untagged) is a box of 0 x 1 x 1 mm", "the innermost node is kept");
    }

    fn cube_at(x: f64) -> Doc {
        serde_json::from_str(&format!(
            r#"{{"units":"mm","root":1,"nodes":[{{"op":"cuboid","size":{{"x":10,"y":10,"z":10}}}},{{"op":"translate","child":0,"by":{{"x":{x},"y":0,"z":0}}}}]}}"#
        ))
        .unwrap()
    }

    fn cube_offset(x: f64, y: f64, z: f64) -> Doc {
        serde_json::from_str(&format!(
            r#"{{"units":"mm","root":1,"nodes":[{{"op":"cuboid","size":{{"x":10,"y":10,"z":10}}}},{{"op":"translate","child":0,"by":{{"x":{x},"y":{y},"z":{z}}}}}]}}"#
        ))
        .unwrap()
    }

    /// A shared volume is not a penetration depth and `touching` is not a
    /// seat: both were read as if they were, and both are now measured.
    /// docs/COIN_HOLDER_REVIEW.md §2.3.
    #[test]
    fn a_fit_says_how_deep_it_reaches_and_how_much_it_touches() {
        // 10 mm cubes overlapping by 0.4 mm: a 0.4 × 10 × 10 slab of shared
        // material, 0.4 mm thick wherever it is thickest.
        let deep = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(9.6, 0.0, 0.0)).unwrap()).unwrap();
        assert_eq!(deep.verdict, "interfering");
        assert!((deep.interference_mm3 - 40.0).abs() < 1e-6, "{deep:?}");
        let depth = deep.depth_mm.expect("a depth for an overlap");
        assert!((depth - 0.4).abs() < 1e-3, "depth {depth} is not 0.4: {deep:?}");
        let at = deep.deepest_mm.expect("where it is deepest");
        assert!((at[0] - 4.8).abs() < 1e-2, "deepest at {at:?}");

        // Face to face: a seat, the whole 10 × 10 face, in one patch.
        let seated = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 0.0, 0.0)).unwrap()).unwrap();
        assert_eq!(seated.verdict, "touching");
        assert!((seated.contact_mm2.unwrap() - 100.0).abs() < 1e-6, "{seated:?}");
        assert_eq!(seated.contact_patches, Some(1));
        let centre = seated.contact_center_mm.unwrap();
        assert!(centre.iter().zip([5.0, 0.0, 0.0]).all(|(c, want)| (c - want).abs() < 1e-6), "{centre:?}");
        assert!(seated.depth_mm.is_none(), "nothing is shared, so nothing is deep");

        // Half of that face, offset along it.
        let half = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 5.0, 0.0)).unwrap()).unwrap();
        assert_eq!(half.verdict, "touching");
        assert!((half.contact_mm2.unwrap() - 50.0).abs() < 1e-6, "{half:?}");

        // Corner to corner: the same verdict, and no contact at all. This is
        // the pair the session read as a seated stack.
        let corner = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 10.0, 10.0)).unwrap()).unwrap();
        assert_eq!(corner.verdict, "touching");
        assert_eq!(corner.contact_mm2, Some(0.0));
        assert_eq!(corner.contact_patches, Some(0));
    }

    /// A lid on two bosses touches over two patches, not one: the count is
    /// what tells a seat from several stubs.
    #[test]
    fn a_contact_in_two_places_is_counted_as_two_patches() {
        let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
        let plate = doc(serde_json::json!({"units":"mm","root":0,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":10,"z":4}}
        ]}));
        // Two 5 mm cubes resting on the plate's top face, 24 mm apart.
        let feet = doc(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":5,"y":5,"z":5}},
            {"op":"translate","child":0,"by":{"x":-12,"y":0,"z":4.5}},
            {"op":"cuboid","size":{"x":5,"y":5,"z":5}},
            {"op":"translate","child":2,"by":{"x":12,"y":0,"z":4.5}},
            {"op":"union","children":[1,3],"blend":0}
        ]}));
        let fit = fit_between(&build(&plate).unwrap(), &build(&feet).unwrap()).unwrap();
        assert_eq!(fit.verdict, "touching");
        assert!((fit.contact_mm2.unwrap() - 50.0).abs() < 1e-6, "{fit:?}");
        assert_eq!(fit.contact_patches, Some(2));
    }

    /// A lid seated on a rim touches it, and how it fits is beside that
    /// contact: the lip to the wall. A box on a plate has no such gap.
    #[test]
    fn a_seated_lid_says_how_far_its_lip_is_from_the_wall() {
        let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
        // 60 × 40 × 20 outside, a 56 × 36 pocket from z = 2 up through the top.
        let base = doc(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":60,"y":40,"z":20}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":10}},
            {"op":"cuboid","size":{"x":56,"y":36,"z":20}},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":12}},
            {"op":"difference","base":1,"tools":[3],"blend":0}
        ]}));
        // A plate resting on the rim at z = 20, and a lip 0.3 mm inside the
        // pocket along x and 0.5 mm along y, hanging 4 mm under it.
        let lid = |lip_x: f64, lip_y: f64| {
            doc(serde_json::json!({"units":"mm","root":4,"nodes":[
                {"op":"cuboid","size":{"x":60,"y":40,"z":3}},
                {"op":"translate","child":0,"by":{"x":0,"y":0,"z":21.5}},
                {"op":"cuboid","size":{"x":lip_x,"y":lip_y,"z":4}},
                {"op":"translate","child":2,"by":{"x":0,"y":0,"z":18}},
                {"op":"union","children":[1,3],"blend":0}
            ]}))
        };
        let base = build(&base).unwrap();
        let fit = fit_between(&base, &build(&lid(55.4, 35.0)).unwrap()).unwrap();
        assert_eq!(fit.verdict, "touching");
        let gap = fit.gap_mm.expect("a lip inside a pocket has a gap to the wall");
        assert!((gap - 0.3).abs() < 1e-9, "{fit:?}");
        let [on_base, on_lid] = fit.gap_at_mm.unwrap();
        assert!((on_base[0].abs() - 28.0).abs() < 1e-9 && (on_lid[0].abs() - 27.7).abs() < 1e-9, "{fit:?}");

        // No lip: the plate only rests, and nothing looks across a gap but
        // the pocket's floor, 18 mm under the plate and no part of the fit.
        let plate = doc(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":60,"y":40,"z":3}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":21.5}}
        ]}));
        let rests = fit_between(&base, &build(&plate).unwrap()).unwrap();
        assert_eq!(rests.verdict, "touching");
        assert_eq!(rests.gap_mm, None, "{rests:?}");

        // A lip standing on the pocket's floor holds the plate 1 mm over the
        // rim: nothing can close that, and the lip's 0.3 mm is still the play.
        let stands = doc(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":60,"y":40,"z":3}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":22.5}},
            {"op":"cuboid","size":{"x":55.4,"y":35.0,"z":19}},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":11.5}},
            {"op":"union","children":[1,3],"blend":0}
        ]}));
        let stood = fit_between(&base, &build(&stands).unwrap()).unwrap();
        assert_eq!(stood.verdict, "touching");
        assert!((stood.gap_mm.unwrap() - 0.3).abs() < 1e-9, "{stood:?}");

        // Two cubes face to face look at each other nowhere but the contact.
        let seated = fit_between(&build(&cube_offset(0.0, 0.0, 0.0)).unwrap(), &build(&cube_offset(10.0, 0.0, 0.0)).unwrap()).unwrap();
        assert_eq!((seated.verdict.as_str(), seated.gap_mm), ("touching", None));
    }

    /// The review's own worked example: a 5 mm cube sunk 0.4 mm into a plate.
    #[test]
    fn a_cube_sunk_into_a_plate_reads_the_depth_it_was_sunk() {
        let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
        let plate = doc(serde_json::json!({"units":"mm","root":0,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":4}}
        ]}));
        // Half of 5 is 2.5 above the plate's top face at z = 2, less 0.4 sunk.
        let cube = doc(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":5,"y":5,"z":5}},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":4.1}}
        ]}));
        let fit = fit_between(&build(&plate).unwrap(), &build(&cube).unwrap()).unwrap();
        assert_eq!(fit.verdict, "interfering");
        assert!((fit.interference_mm3 - 10.0).abs() < 1e-6, "{fit:?}");
        let depth = fit.depth_mm.expect("a depth");
        assert!((depth - 0.4).abs() < 1e-3, "depth {depth} is not 0.4: {fit:?}");
    }

    #[test]
    fn check_fit_measures_a_gap_then_an_overlap() {
        let clear = check_fit(&cube_at(0.0), &cube_at(13.0)).unwrap();
        assert_eq!(clear.verdict, "clear");
        assert!((clear.clearance_mm.unwrap() - 3.0).abs() < 1e-6, "{clear:?}");
        assert_eq!(clear.interference_mm3, 0.0);
        let [on_part, on_reference] = clear.closest_mm.unwrap();
        assert!((on_part[0] - 5.0).abs() < 1e-6 && (on_reference[0] - 8.0).abs() < 1e-6);

        let touching = check_fit(&cube_at(0.0), &cube_at(10.0)).unwrap();
        assert_eq!(touching.verdict, "touching");
        assert!(touching.clearance_mm.unwrap().abs() < 1e-6);

        let overlap = check_fit(&cube_at(0.0), &cube_at(9.5)).unwrap();
        assert_eq!(overlap.verdict, "interfering");
        assert!((overlap.interference_mm3 - 50.0).abs() < 1e-6, "{overlap:?}");
        assert!(overlap.clearance_mm.is_none());
        assert_eq!(overlap.part_bounds, [[-5.0, -5.0, -5.0], [5.0, 5.0, 5.0]]);
    }

    #[test]
    fn a_document_the_cache_was_not_installed_for_is_built_as_itself() {
        let cuboid = |x: f64, y: f64, z: f64| -> Doc {
            serde_json::from_str(&format!(
                r#"{{"root":0,"nodes":[{{"op":"cuboid","size":{{"x":{x},"y":{y},"z":{z}}}}}]}}"#
            ))
            .unwrap()
        };
        let plate = cuboid(40.0, 40.0, 10.0);
        let block = cuboid(19.5, 19.5, 30.0);
        let (lo, hi) = with_reuse(&mut BuildCache::default(), &plate, || {
            build(&plate).unwrap();
            bbox(&build(&block).unwrap())
        });
        assert_eq!((lo, hi), (DVec3::new(-9.75, -9.75, -15.0), DVec3::new(9.75, 9.75, 15.0)));
    }

    /// A line inserted above a fillet renumbers it, and the cache, keyed by
    /// what a subtree is, still serves it: its report must follow it to the
    /// new id or the reply loses the treatment's edge count and warning.
    #[test]
    fn a_reused_treatment_reports_under_its_new_node_id() {
        let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
        let first = doc(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"fillet","child":0,"radius":1,"selector":"|Z"}
        ]}));
        let renumbered = doc(serde_json::json!({"units":"mm","root":2,"nodes":[
            {"op":"sphere","r":1},
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"fillet","child":1,"radius":1,"selector":"|Z"}
        ]}));
        let mut cache = BuildCache::default();
        let before = with_reuse(&mut cache, &first, || build_part(&first).unwrap().treatment_edges);
        assert_eq!(before.keys().copied().collect::<Vec<_>>(), [1]);
        let after = with_reuse(&mut cache, &renumbered, || build_part(&renumbered).unwrap().treatment_edges);
        assert_eq!(
            after.values().cloned().collect::<Vec<_>>(),
            [TreatmentEdges { node: 2, edges: 4, convex: 4, concave: 0, before_cuts: Vec::new() }],
            "the fillet is node 2 now",
        );
    }

    /// The enclosing box holds the tight one, on every kind of face it reads
    /// without evaluating and on the ones it hands to the optimiser: a wrong
    /// "apart" would put two overlapping tools into one boolean.
    #[test]
    fn the_enclosing_box_holds_the_tight_one() {
        let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
        let turned = |inner: serde_json::Value| {
            serde_json::json!({"units":"mm","root":1,"nodes":[
                inner, {"op":"rotate","child":0,"axis":{"x":1,"y":2,"z":3},"degrees":37}]})
        };
        let shapes = [
            turned(serde_json::json!({"op":"cuboid","size":{"x":10,"y":6,"z":3}})),
            turned(serde_json::json!({"op":"cylinder","r":4,"h":9})),
            turned(serde_json::json!({"op":"sphere","r":5})),
            turned(serde_json::json!({"op":"torus","major":8,"minor":2})),
            turned(serde_json::json!({"op":"revolve","profile":[[0,-4],[5,-4],[3,4],[0,4]]})),
            turned(serde_json::json!({"op":"extrude","profile":[[0,0],[9,-9],[18,0],{"spline":[[12,6],[6,3]]}],"height":7})),
            serde_json::json!({"units":"mm","root":1,"nodes":[
                {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
                {"op":"fillet","child":0,"radius":2,"selector":"|Z"}]}),
        ];
        for json in shapes {
            let shape = build(&doc(json.clone())).unwrap_or_else(|e| panic!("{json}: {e:#}"));
            let (e0, e1) = shape.bounds_enclosing().unwrap();
            let (t0, t1) = shape.bounds_optimal().unwrap();
            assert!(e0.cmple(t0 + 2e-7).all() && e1.cmpge(t1 - 2e-7).all(), "{json}: {e0:?}..{e1:?} inside {t0:?}..{t1:?}");
            assert!((e0 - t0).abs().max_element() < 12.0 && (e1 - t1).abs().max_element() < 12.0, "{json}: a box of nothing");
        }
    }

    /// A proof that a shape is inside a box is given, with a hundredth to
    /// spare, for every kind of face it encloses, and never for a box the
    /// shape leaves: a loft that bulged would otherwise pass unmeasured.
    #[test]
    fn a_shape_is_proven_within_a_box_only_when_it_is() {
        let doc = |json: serde_json::Value| -> Doc { serde_json::from_value(json).unwrap() };
        let turned = |inner: serde_json::Value| {
            serde_json::json!({"units":"mm","root":1,"nodes":[
                inner, {"op":"rotate","child":0,"axis":{"x":1,"y":2,"z":3},"degrees":37}]})
        };
        let shapes = [
            turned(serde_json::json!({"op":"cuboid","size":{"x":10,"y":6,"z":3}})),
            turned(serde_json::json!({"op":"cylinder","r":4,"h":9})),
            turned(serde_json::json!({"op":"sphere","r":5})),
            turned(serde_json::json!({"op":"torus","major":8,"minor":2})),
            turned(serde_json::json!({"op":"revolve","profile":[[0,-4],[5,-4],[3,4],[0,4]]})),
            turned(serde_json::json!({"op":"extrude","profile":[[0,0],[9,-9],[18,0],{"spline":[[12,6],[6,3]]}],"height":7})),
        ];
        for json in shapes {
            let shape = build(&doc(json.clone())).unwrap_or_else(|e| panic!("{json}: {e:#}"));
            let (t0, t1) = shape.bounds_optimal().unwrap();
            assert!(shape.proven_within(t0 - 0.01, t1 + 0.01), "{json}: not proven inside {t0:?}..{t1:?}");
            for axis in 0..3 {
                let mut inset = DVec3::ZERO;
                inset[axis] = 0.01;
                assert!(!shape.proven_within(t0 + inset, t1), "{json}: proven inside a box it leaves below on axis {axis}");
                assert!(!shape.proven_within(t0, t1 - inset), "{json}: proven inside a box it leaves above on axis {axis}");
            }
        }
    }

    /// The union check classifies only the points nothing else places: of a
    /// cube fused with one at its corner, the three faces the other cube
    /// never reached and every point left on the three it cut are on the
    /// result, and the one corner buried in the other cube is not.
    #[test]
    fn only_a_point_off_the_result_is_left_to_classify() {
        let cube = |at: f64| AdHocShape::make_box_point_point(DVec3::splat(at - 5.0), DVec3::splat(at + 5.0)).0;
        let first = cube(0.0);
        let second = cube(5.0);
        let fused = BooleanShape::fuse_all(&first, [&second]);
        let (off, sampled) = first.face_grid_off(&fused.shape, KEPT_GRID);
        assert_eq!(sampled, 54, "six faces, three by three");
        assert_eq!(off.len(), 3, "{off:?}");
        for p in &off {
            assert!((*p - DVec3::splat(5.0)).length() < 1e-9, "{p:?}");
        }
        assert_eq!(fused.shape.classify_points(&off, KEPT_TOLERANCE_MM), [PointState::Inside; 3]);
        // Against a shape it shares nothing with, every point is left.
        assert_eq!(first.face_grid_off(&cube(5.0), KEPT_GRID).0.len(), 54);
    }

    /// Whether the cache served `doc`'s root from the build of `built_in`:
    /// a hit keeps the ids that build recorded, a build replaces them.
    fn served_from(cache: &BuildCache, doc: &Doc, built_in: &Doc) -> bool {
        let key = (doc.subtree_key(doc.root, &mut vec![None; doc.nodes.len()]).unwrap(), offset_key(DVec3::ZERO));
        cache.entries.get(&key).is_some_and(|entry| entry.ids == subtree_ids(built_in, built_in.root).unwrap())
    }

    /// A curved extrusion placed twice and then moved by an edit is built
    /// once, at the origin, and moved: each build answers what a fresh worker
    /// builds, face for face, and its tag still names its own faces.
    #[test]
    fn a_leaf_placed_anywhere_is_built_once_at_the_origin() {
        let placed = |a: f64, b: f64| {
            graph(serde_json::json!({"units":"mm","root":4,"nodes":[
                {"op":"cuboid","size":{"x":80,"y":20,"z":4}},
                {"op":"extrude","profile":[[-3,-4],[3,-4],{"through":[5,0]},[3,4],[-3,4]],"height":2},
                {"op":"translate","child":1,"by":{"x":a,"y":0,"z":3},"tag":"left"},
                {"op":"translate","child":1,"by":{"x":b,"y":0,"z":3}},
                {"op":"union","children":[0,2,3],"blend":0}
            ]}))
        };
        let origin_key = |doc: &Doc| (doc.subtree_key(1, &mut vec![None; doc.nodes.len()]).unwrap(), offset_key(DVec3::ZERO));
        let same = |cached: &BuiltPart, fresh: &BuiltPart| {
            assert_eq!(cached.shape.faces_json(), fresh.shape.faces_json());
            assert_eq!(cached.shape.signed_volume().to_bits(), fresh.shape.signed_volume().to_bits());
            let named = |part: &BuiltPart| {
                let faces = &part.names[0];
                let left = faces.tags.iter().find(|(tag, _)| tag == "left").map(|(_, faces)| faces.iter().map(|f| f.center_of_mass().to_array()).collect::<Vec<_>>());
                (left, faces.made_by.clone())
            };
            assert_eq!(named(cached), named(fresh));
        };
        let mut cache = BuildCache::default();
        let first = placed(-20.0, 20.0);
        let built = with_reuse(&mut cache, &first, || build_part(&first).unwrap());
        assert!(cache.entries.contains_key(&origin_key(&first)), "the letter was built at the origin");
        same(&built, &build_part(&first).unwrap());
        let moved = placed(-25.0, 30.0);
        let built = with_reuse(&mut cache, &moved, || build_part(&moved).unwrap());
        same(&built, &build_part(&moved).unwrap());
    }

    /// One filleted block placed twice, then the same part with a block of
    /// its own in each place: one cache key, and each fillet has to own its
    /// own edges, which only the path through the moves can say.
    #[test]
    fn a_treatment_shared_when_cached_reports_under_each_copy_of_it() {
        let shared = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"fillet","child":0,"radius":1,"selector":"|Z"},
            {"op":"translate","child":1,"by":{"x":-15,"y":0,"z":0}},
            {"op":"translate","child":1,"by":{"x":15,"y":0,"z":0}},
            {"op":"union","children":[2,3],"blend":0}
        ]}));
        let apart = graph(serde_json::json!({"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"fillet","child":0,"radius":1,"selector":"|Z"},
            {"op":"fillet","child":1,"radius":1,"selector":"|Z"},
            {"op":"translate","child":2,"by":{"x":-15,"y":0,"z":0}},
            {"op":"translate","child":3,"by":{"x":15,"y":0,"z":0}},
            {"op":"union","children":[4,5],"blend":0}
        ]}));
        let owners = |part: &BuiltPart| -> std::collections::BTreeSet<(bool, NodeId)> {
            part.treatment_owners.iter().map(|(edge, &node)| (edge[0][0] < 0, node)).collect()
        };
        let mut cache = BuildCache::default();
        let before = with_reuse(&mut cache, &shared, || build_part(&shared).unwrap());
        assert_eq!(before.treatment_edges.keys().copied().collect::<Vec<_>>(), [1]);
        assert_eq!(owners(&before), [(false, 1), (true, 1)].into());
        let after = with_reuse(&mut cache, &apart, || build_part(&apart).unwrap());
        assert!(served_from(&cache, &apart, &shared), "the union was reused");
        assert_eq!(after.treatment_edges.keys().copied().collect::<Vec<_>>(), [2, 3]);
        assert_eq!(owners(&after), [(false, 3), (true, 2)].into(), "the left block's fillet is node 2");
        let fresh = build_part(&apart).unwrap();
        assert_eq!((after.treatment_owners, after.treatment_edges), (fresh.treatment_owners, fresh.treatment_edges));
    }

    /// The cuts a treatment was built before are nodes under it, and a hit
    /// in a renumbered document names them in that document's numbers.
    #[test]
    fn a_reused_treatment_names_the_cuts_it_was_built_before_by_their_new_ids() {
        let pocketed = |root: usize, nodes: Vec<serde_json::Value>| graph(serde_json::json!({"units":"mm","root":root,"nodes":nodes}));
        let pocket = |at: usize| {
            vec![
                serde_json::json!({"op":"cuboid","size":{"x":40,"y":40,"z":20}}),
                serde_json::json!({"op":"cuboid","size":{"x":32.45,"y":34.35,"z":20}}),
                serde_json::json!({"op":"translate","child":at + 1,"by":{"x":0,"y":0,"z":1.63}}),
                serde_json::json!({"op":"difference","base":at,"tools":[at + 2],"blend":0}),
                serde_json::json!({"op":"chamfer","child":at + 3,"distance":5.41,"selector":"<Z"}),
            ]
        };
        let first = pocketed(4, pocket(0));
        let renumbered = pocketed(5, std::iter::once(serde_json::json!({"op":"sphere","r":1})).chain(pocket(1)).collect());
        let mut cache = BuildCache::default();
        let before = with_reuse(&mut cache, &first, || build_part(&first).unwrap().treatment_edges);
        assert_eq!(before[&4].before_cuts, [3]);
        let after = with_reuse(&mut cache, &renumbered, || build_part(&renumbered).unwrap().treatment_edges);
        assert!(served_from(&cache, &renumbered, &first), "the chamfer was reused");
        assert_eq!(after.keys().copied().collect::<Vec<_>>(), [5]);
        assert_eq!(after[&5].before_cuts, [4], "the pocket is node 4 now");
    }

    /// A vertex treatment's count is its corners, which is what
    /// `.vertices(…).expect({ count })` counts, so the reply's number can be
    /// pasted into it; the three edges meeting there are classified.
    #[test]
    fn a_vertex_treatment_counts_its_corners_and_classifies_their_edges() {
        let cube: Doc = serde_json::from_value(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":20}},
            {"op":"fillet","child":0,"radius":2,"vertices":">X and >Y and >Z"}
        ]}))
        .unwrap();
        assert_eq!(
            build_part(&cube).unwrap().treatment_edges.values().cloned().collect::<Vec<_>>(),
            [TreatmentEdges { node: 1, edges: 1, convex: 3, concave: 0, before_cuts: Vec::new() }],
        );
    }

    /// Two cubes 3 mm apart as named bodies, the second tagged `far`, and a
    /// treatment on the first selecting by that tag when `treated` is set.
    fn two_body_doc(treated: bool) -> Doc {
        let mut nodes = vec![
            serde_json::json!({"op":"cuboid","size":{"x":10,"y":10,"z":10}}),
            serde_json::json!({"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"far"}),
            serde_json::json!({"op":"translate","child":1,"by":{"x":13,"y":0,"z":0}}),
        ];
        let near = if treated {
            nodes.push(serde_json::json!({
                "op":"fillet","child":0,"radius":1,
                "selector":{"on":"far","dihedral":"convex"}
            }));
            3
        } else {
            0
        };
        nodes.push(serde_json::json!({"op":"bodies","bodies":[
            {"name":"near","child":near},{"name":"far","child":2}
        ]}));
        serde_json::from_value(serde_json::json!({
            "units":"mm","root":nodes.len()-1,"nodes":nodes
        }))
        .unwrap()
    }

    #[test]
    fn a_part_in_bodies_builds_each_body_apart_and_the_compound_of_them() {
        let part = build_part(&two_body_doc(false)).unwrap();
        assert_eq!(part.bodies.len(), 2);
        assert_eq!(part.bodies[0].name, "near");
        assert_eq!(part.bodies[1].name, "far");
        // Each body is its own closed solid; the compound holds both, unfused.
        assert!((part.bodies[0].shape.signed_volume() - 1000.0).abs() < 1e-6);
        assert!((part.bodies[1].shape.signed_volume() - 1000.0).abs() < 1e-6);
        assert!((part.shape.signed_volume() - 2000.0).abs() < 1e-6);
        assert_eq!(part.shape.faces().count(), 12);
        assert!(part.shape.single_solid().is_none(), "two solids must not unwrap to one");

        let fit = fit_between(&part.bodies[0].shape, &part.bodies[1].shape).unwrap();
        assert_eq!(fit.verdict, "clear");
        assert!((fit.clearance_mm.unwrap() - 3.0).abs() < 1e-6, "{fit:?}");
    }

    #[test]
    fn a_tag_in_one_body_is_not_a_name_the_other_body_can_select_by() {
        // The fillet in `near` asks for `far`'s faces. Nothing of `far` was
        // ever in `near`'s lineage, so this must refuse by name rather than
        // reach across and round the wrong cube.
        let err = match build_part(&two_body_doc(true)) {
            Ok(_) => panic!("a tag from another body selected something"),
            Err(e) => e.to_string(),
        };
        assert!(err.contains("far"), "{err}");
        assert!(!err.contains("fillet built"), "{err}");
        // And the same tag is selectable inside its own body.
        let mut doc = two_body_doc(true);
        let Op::Fillet { child, .. } = &mut doc.nodes[3].op else { unreachable!() };
        *child = 2;
        let Op::Bodies { bodies } = &mut doc.nodes[4].op else { unreachable!() };
        bodies[0].child = 0;
        bodies[1].child = 3;
        let part = build_part(&doc).unwrap();
        assert!(part.bodies[1].shape.signed_volume() < 1000.0, "the far cube's edges were rounded");
    }

    #[test]
    fn a_seam_ending_on_a_rim_does_not_cut_it_in_two() {
        // The bead sits on +X, where the big sphere's seam runs pole to pole,
        // so the seam ends on the bead's rim and the kernel holds the rim as
        // two arcs. It is one edge: the circle where the balls meet, radius
        // sqrt(1 - 0.45^2), since the bead's centre is 7.5 out and
        // 7.5^2 + 1 + 15 cos = 64.
        let big = AdHocShape::make_sphere(DVec3::ZERO, 8.0).0;
        let bead = AdHocShape::make_sphere(DVec3::new(7.5, 0.0, 0.0), 1.0).0;
        let shape = unified(big.union(&bead).shape);
        let edges = selectable_edges(&shape).unwrap();
        let summary: Vec<_> = edges.iter().map(|e| (e.centre, e.length, e.edges.len())).collect();
        assert_eq!(edges.len(), 1, "no seam, no pole, one rim: {summary:?}");
        let rim = &edges[0];
        assert_eq!(rim.edges.len(), 2, "the case is only a test while the kernel splits the rim");
        assert!(rim.curve == EdgeCurveKind::Circle, "the rim reads as a circle");
        assert!(rim.ends[0].distance(rim.ends[1]) < 1e-6, "one closed rim: {:?}", rim.ends);
        let radius = (1.0_f64 - 0.45 * 0.45).sqrt();
        assert!((rim.length - std::f64::consts::TAU * radius).abs() < 1e-2, "{} mm", rim.length);
        assert!(selectable_vertices(&shape).unwrap().is_empty(), "where the seam meets the rim is no corner");
    }

    #[test]
    fn a_box_edge_is_convex_and_a_pocket_floor_edge_is_concave() {
        let block = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -20.0, 0.0),
            DVec3::new(20.0, 20.0, 10.0),
        )
        .0;
        let pocket = AdHocShape::make_box_point_point(
            DVec3::new(-5.0, -5.0, 5.0),
            DVec3::new(5.0, 5.0, 11.0),
        )
        .0;
        let shape = block.subtract(&pocket).shape;
        let edges = selectable_edges(&shape).unwrap();
        let convex = edges.iter().filter(|e| e.dihedral == Some(Dihedral::Convex)).count();
        let concave = edges.iter().filter(|e| e.dihedral == Some(Dihedral::Concave)).count();
        // Twelve outer edges plus the pocket's four mouth edges are outside
        // corners; its four floor edges and the four upright corners between
        // its walls are inside ones.
        assert_eq!((convex, concave), (16, 8), "{:?}", edges.iter().map(|e| (e.centre, e.dihedral)).collect::<Vec<_>>());
        assert!(edges.iter().all(|e| (e.angle_deg - 90.0).abs() < 1e-6));
    }

    #[test]
    fn corner_vertex_expands_to_its_three_incident_box_edges() {
        let shape = AdHocShape::make_box_point_point(
            DVec3::new(-5.0, -5.0, -5.0),
            DVec3::new(5.0, 5.0, 5.0),
        )
        .0;
        let target = EdgeTarget::Vertices {
            vertices: VertexSelector::Directional(">X and >Y and >Z".to_owned()),
            expect: Some(EdgeExpectation { count: Some(1), ..Default::default() }),
        };

        let selected = select_edge_target(&shape, &target, &EdgeLineage::default(), 0, "body")
            .unwrap();
        assert_eq!(selected.edges.len(), 3);
        assert_eq!(selected.vertices, [DVec3::new(5.0, 5.0, 5.0)]);
    }

    #[test]
    fn fillets_one_selected_box_corner() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "vertices": ">X and >Y and >Z",
                        "expect": { "count": 1 }
                    }
                ]
            }"#,
        )
        .unwrap();

        let target = inspect_edge_target(&doc, 1).unwrap();
        assert_eq!(target.edges.len(), 3);
        assert_eq!(target.vertices.len(), 1);
        assert_eq!(target.vertices[0].point, [5.0, 5.0, 5.0]);
        build(&doc).unwrap();
    }

    /// A fillet whose trim line on the floor ends exactly on a hole's rim, put
    /// to the kernel directly: stock OCCT returns the floor face with its
    /// outer wire touching the hole at a point no vertex marks, which
    /// `BRepCheck` rejects. The vendored kernel patch 0007 has the fillet
    /// builder cut both edges there, sharing one vertex, and the volume is the
    /// one a point contact gives — the same part with the hole clear.
    /// docs/GOTCHAS.md, "A fillet that ends exactly on a hole's rim". Through
    /// the graph the same part is built before its cut (see
    /// `treat_before_cuts`), which is why this test does not go that way.
    #[test]
    fn a_fillet_ending_on_a_hole_rim_builds_valid_with_the_touch_as_a_vertex() {
        let part = |hole_x: f64| -> Shape {
            let base = AdHocShape::make_box_point_point(DVec3::new(-20.0, -15.0, 0.0), DVec3::new(20.0, 15.0, 5.0)).0;
            let fin = AdHocShape::make_box_point_point(DVec3::new(-1.5, -15.0, 5.0), DVec3::new(1.5, 15.0, 20.0)).0;
            let body = unified(base.union(&fin).shape);
            let hole = AdHocShape::make_cylinder(DVec3::new(hole_x, 0.0, -5.0), 2.5, 20.0).0;
            let mut cut = unified(body.subtract(&hole).shape);
            let roots: Vec<Edge> = cut
                .edges()
                .filter(|e| {
                    let (p, _) = e.middle();
                    (p.x.abs() - 1.5).abs() < 1e-6 && (p.z - 5.0).abs() < 1e-6 && p.y.abs() < 1e-6
                })
                .collect();
            let unique: Vec<Edge> = {
                let mut seen = HashSet::new();
                roots.into_iter().filter(|e| describe_edge(e.clone()).is_some_and(|d| seen.insert(d.key))).collect()
            };
            assert_eq!(unique.len(), 2, "the fin's two root edges");
            cut.fillet_edges_with_history(2.0, &unique, BlendContinuity::Tangent).expect("the fillet builds");
            cut
        };
        let touching = part(6.0);
        let clear = part(8.0);
        touching.check_validity(true).expect("BRepCheck accepts the builder's own result");
        let touched = touching.signed_volume();
        let cleared = clear.signed_volume();
        assert!((touched - cleared).abs() < 1e-3, "touching {touched} vs clear {cleared}");
        assert!((touched - 7303.330).abs() < 1e-3, "{touched}");
        assert_eq!(touching.faces().count(), clear.faces().count());
        // The floor's trim line and the rim are each cut in two at the touch;
        // the explorer visits an edge once per face, so two edges in two faces.
        assert_eq!(touching.edges().count(), clear.edges().count() + 4);
    }

    /// A post whose fillet or chamfer just reaches the side of its plate, put
    /// to the kernel directly: patch 0014, docs/GOTCHAS.md, "A foot that
    /// touches the plate's own edge". Turned to angles no axis lines up with as
    /// well, because the faulty face passed `BRepCheck` at some and not at others.
    #[test]
    fn a_foot_touching_the_plates_edge_builds_valid_wherever_it_touches() {
        use std::f64::consts::PI;
        let post_radius = 9.0;
        let post_above_plate = 25.0;
        let blend = 4.0;
        let plate_and_post = 60.0 * 60.0 * 10.0 + PI * post_radius * post_radius * post_above_plate;
        let corner_square = blend * blend;
        let corner_quarter_disc = PI * corner_square / 4.0;
        let fillet_section = corner_square - corner_quarter_disc;
        let quarter_disc_centroid = blend - 4.0 * blend / (3.0 * PI);
        let fillet_centroid = (corner_square * blend / 2.0 - corner_quarter_disc * quarter_disc_centroid) / fillet_section;
        let filleted = plate_and_post + 2.0 * PI * (post_radius + fillet_centroid) * fillet_section;
        let chamfered = plate_and_post + 2.0 * PI * (post_radius + blend / 3.0) * corner_square / 2.0;

        let root_blended = |post: DVec3, turn_deg: f64, chamfer: bool| -> Shape {
            let plate = AdHocShape::make_box_point_point(DVec3::new(-30.0, -30.0, 0.0), DVec3::new(30.0, 30.0, 10.0)).0;
            let post_shape = AdHocShape::make_cylinder(post, post_radius, 30.0).0;
            let turn_axis = DVec3::new(1.0, 2.0, 3.0).normalize();
            let mut part = unified(plate.union(&post_shape).shape).rotated(DVec3::ZERO, turn_axis, turn_deg.to_radians());
            let turned = glam::DQuat::from_axis_angle(turn_axis, turn_deg.to_radians());
            let root_centre = turned * DVec3::new(post.x, post.y, 10.0);
            let mut seen = HashSet::new();
            let root: Vec<Edge> = part
                .edges()
                .filter(|e| {
                    describe_edge(e.clone()).is_some_and(|d| {
                        (DVec3::from(d.centre) - root_centre).length() < 1e-6 && seen.insert(d.key)
                    })
                })
                .collect();
            assert_eq!(root.len(), 1, "the post's root edge");
            if chamfer {
                part.chamfer_edges_with_history(blend, &root).expect("the chamfer builds");
            } else {
                part.fillet_edges_with_history(blend, &root, BlendContinuity::Tangent).expect("the fillet builds");
            }
            part
        };

        let clear_edges = root_blended(DVec3::new(0.0, 0.0, 5.0), 0.0, false).edges().count();
        // The explorer visits an edge once per face, so each edge more counts twice.
        let touching = [
            ("where the foot starts", DVec3::new(17.0, 0.0, 5.0), 9, 2),
            ("half a turn on", DVec3::new(-17.0, 0.0, 5.0), 9, 4),
            ("a quarter on", DVec3::new(0.0, 17.0, 5.0), 9, 4),
            ("two sides, one where it starts", DVec3::new(17.0, 17.0, 5.0), 10, 6),
            ("two sides", DVec3::new(-17.0, -17.0, 5.0), 10, 8),
        ];
        for (name, post, faces, more_edges) in touching {
            for chamfer in [false, true] {
                for turn_deg in [0.0, 17.0, 101.0, 223.0] {
                    let part = root_blended(post, turn_deg, chamfer);
                    let what = format!("{name}, chamfer {chamfer}, turned {turn_deg}");
                    part.check_validity(true).unwrap_or_else(|e| panic!("{what}: {e}"));
                    let expected = if chamfer { chamfered } else { filleted };
                    let volume = part.signed_volume();
                    assert!((volume - expected).abs() < 1e-3, "{what}: {volume} vs {expected}");
                    assert_eq!(part.faces().count(), faces, "{what}");
                    assert_eq!(part.edges().count(), clear_edges + more_edges, "{what}");
                }
            }
        }
    }

    /// What a fillet's foot can meet on the face it trims, 0.01 mm short of it,
    /// on it and 0.01 mm past it, put to the kernel and the checks every
    /// treatment goes through, then meshed at the finest and coarsest a reply uses.
    /// The volumes are not the kernel's: closed forms, and where the foot has
    /// passed an edge the section the kernel defines there, integrated here.
    /// The refused rows are the limits docs/GOTCHAS.md states ("A foot that
    /// touches the plate's own edge"); one that starts to build is moved there.
    #[test]
    fn a_foot_meeting_an_edge_a_corner_or_another_foot_builds_or_is_refused_as_documented() {
        use std::f64::consts::PI;
        const POST_RADIUS: f64 = 9.0;
        const BLEND: f64 = 4.0;
        const FOOT_RADIUS: f64 = POST_RADIUS + BLEND;
        const EVERY: [bool; 3] = [true, true, true];
        const NOT_PAST: [bool; 3] = [true, true, false];
        const ONLY_SHORT: [bool; 3] = [true, false, false];

        struct Contact {
            name: &'static str,
            /// The part before the fillet, its foot this far past the contact.
            part: Box<dyn Fn(f64) -> Shape>,
            blend: f64,
            /// The post's root alone, where the part has other inside corners.
            only_root: bool,
            volume: Box<dyn Fn(f64) -> f64>,
            builds: [bool; 3],
        }

        fn block(from: [f64; 3], to: [f64; 3]) -> Shape {
            AdHocShape::make_box_point_point(DVec3::from(from), DVec3::from(to)).0.into()
        }
        fn rod(foot: [f64; 3], radius: f64, height: f64) -> Shape {
            AdHocShape::make_cylinder(DVec3::from(foot), radius, height).0.into()
        }
        fn post(x: f64, y: f64) -> Shape {
            rod([x, y, 5.0], POST_RADIUS, 30.0)
        }
        fn join(a: &Shape, b: &Shape) -> Shape {
            unified(a.union(b).shape)
        }
        fn less(a: &Shape, b: &Shape) -> Shape {
            unified(a.subtract(b).shape)
        }
        /// The ring a blend adds round a post of `radius` on a face with room for it.
        fn ring(radius: f64, blend: f64) -> f64 {
            let quarter_disc = PI * blend * blend / 4.0;
            let quarter_disc_centroid = radius + blend - 4.0 * blend / (3.0 * PI);
            let square_ring = PI * ((radius + blend).powi(2) - radius * radius) * blend;
            square_ring - 2.0 * PI * quarter_disc_centroid * quarter_disc
        }
        /// The same ring where the face stops `reach(azimuth)` from the axis: in
        /// each plane through the axis, the arc of the blend's radius tangent to the
        /// post that ends on the face's edge. That is the kernel's definition past an
        /// edge. A ball kept out of the solid leaves more: 1.31 mm³ at the corner.
        fn ring_resting_on(reach: impl Fn(f64) -> f64) -> f64 {
            const SECTORS: u32 = 40_000;
            let sector = 2.0 * PI / f64::from(SECTORS);
            let disc_under = |u: f64| (u * (BLEND * BLEND - u * u).max(0.0).sqrt() + BLEND * BLEND * (u / BLEND).min(1.0).asin()) / 2.0;
            let moment_under = |u: f64| -(BLEND * BLEND - u * u).max(0.0).powf(1.5) / 3.0;
            (0..SECTORS)
                .map(|k| {
                    let foot = reach(sector * (f64::from(k) + 0.5)).min(FOOT_RADIUS);
                    let short_by = FOOT_RADIUS - foot;
                    let arc_centre_height = (BLEND * BLEND - short_by * short_by).sqrt();
                    let square = arc_centre_height * (foot * foot - POST_RADIUS * POST_RADIUS) / 2.0;
                    let disc = FOOT_RADIUS * (disc_under(BLEND) - disc_under(short_by));
                    let moment = moment_under(BLEND) - moment_under(short_by);
                    (square - (disc - moment)) * sector
                })
                .sum()
        }
        /// How far the axis is from a straight side `distance` away in the direction `side`.
        fn to_side(distance: f64, side: f64) -> impl Fn(f64) -> f64 {
            move |azimuth| {
                let towards = (azimuth - side).cos();
                if towards > 0.0 { distance / towards } else { f64::INFINITY }
            }
        }

        let post_volume = PI * POST_RADIUS * POST_RADIUS * 25.0;
        let blended_post = post_volume + ring(POST_RADIUS, BLEND);
        let strip = BLEND * BLEND * (1.0 - PI / 4.0);
        let rim_volume = move |past: f64| {
            let off_centre = 17.0 + past;
            let to_rim = |azimuth: f64| (900.0 - (off_centre * azimuth.sin()).powi(2)).sqrt() - off_centre * azimuth.cos();
            PI * 9000.0 + post_volume + ring_resting_on(to_rim)
        };
        let square_plate = || block([-30.0, -30.0, 0.0], [30.0, 30.0, 10.0]);
        let long_plate = || block([-40.0, -30.0, 0.0], [40.0, 30.0, 10.0]);
        let square_volume = 36_000.0;
        let long_volume = 48_000.0;
        let at_corner = 30.0 - FOOT_RADIUS / 2f64.sqrt();
        let at_corner_volume = move |past: f64| {
            let gap = 30.0 - at_corner - past;
            let side = to_side(gap, 0.0);
            let other_side = to_side(gap, PI / 2.0);
            square_volume + post_volume + ring_resting_on(|azimuth| side(azimuth).min(other_side(azimuth)))
        };
        let pocketed = move |past: f64| less(&join(&long_plate(), &post(-10.0, 0.0)), &block([3.0 - past, -10.0, -10.0], [13.0 - past, 10.0, 20.0]));
        let pocket = 2000.0;
        let pocket_corners = 4.0 * strip * 10.0;
        // A foot round the wall's sharp upright corner runs on until the two strips meet.
        let mitred_corner = BLEND.powi(3) * (5.0 / 3.0 - PI / 2.0);

        let contacts = [
            Contact {
                name: "a straight side, where the foot starts",
                part: Box::new(move |past| join(&square_plate(), &post(17.0 + past, 0.0))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |past| square_volume + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, 0.0))),
                builds: EVERY,
            },
            Contact {
                name: "a straight side, partway round the foot",
                part: Box::new(move |past| join(&square_plate(), &post(0.0, 17.0 + past))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |past| square_volume + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, PI / 2.0))),
                builds: EVERY,
            },
            Contact {
                name: "a round plate's rim",
                part: Box::new(move |past| join(&rod([0.0; 3], 30.0, 10.0), &post(17.0 + past, 0.0))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(rim_volume),
                builds: EVERY,
            },
            Contact {
                name: "a round plate's rim, away from where either circle starts",
                part: Box::new(move |past| {
                    let towards_rim = 40.0_f64.to_radians();
                    let at = DVec3::new(towards_rim.cos(), towards_rim.sin(), 0.0) * (17.0 + past);
                    join(&rod([0.0; 3], 30.0, 10.0), &post(at.x, at.y).rotated(at, DVec3::Z, PI / 4.0))
                }),
                blend: BLEND,
                only_root: true,
                volume: Box::new(rim_volume),
                builds: EVERY,
            },
            Contact {
                name: "a corner of the plate",
                part: Box::new(move |past| join(&square_plate(), &post(at_corner + past, at_corner + past))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(at_corner_volume),
                builds: EVERY,
            },
            Contact {
                name: "a corner of the plate, where the foot starts",
                part: Box::new(move |past| {
                    let at = DVec3::new(at_corner + past, at_corner + past, 0.0);
                    join(&square_plate(), &post(at.x, at.y).rotated(at, DVec3::Z, PI / 4.0))
                }),
                blend: BLEND,
                only_root: true,
                volume: Box::new(at_corner_volume),
                builds: EVERY,
            },
            Contact {
                name: "four sides at once, the foot starting between two",
                part: Box::new(move |past| {
                    let half = FOOT_RADIUS - past;
                    let plate = block([-half, -half, 0.0], [half, half, 10.0]);
                    join(&plate, &post(0.0, 0.0).rotated(DVec3::ZERO, DVec3::Z, PI / 4.0))
                }),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |past| {
                    let half = FOOT_RADIUS - past;
                    let to_any_side = |azimuth: f64| half / azimuth.cos().abs().max(azimuth.sin().abs());
                    4.0 * half * half * 10.0 + post_volume + ring_resting_on(to_any_side)
                }),
                builds: EVERY,
            },
            Contact {
                name: "a pocket's edge",
                part: Box::new(pocketed),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |past| long_volume - pocket + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, 0.0))),
                builds: EVERY,
            },
            Contact {
                name: "a pocket's edge, the pocket's corners in the same fillet",
                part: Box::new(pocketed),
                blend: BLEND,
                only_root: false,
                volume: Box::new(move |past| {
                    long_volume - pocket + pocket_corners + post_volume + ring_resting_on(to_side(FOOT_RADIUS - past, 0.0))
                }),
                builds: EVERY,
            },
            Contact {
                name: "a hole's rim",
                part: Box::new(move |past| less(&join(&long_plate(), &post(-10.0, 0.0)), &rod([6.0 - past, 0.0, -15.0], 3.0, 40.0))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |_| long_volume - PI * 90.0 + blended_post),
                builds: EVERY,
            },
            Contact {
                name: "a straight foot and a hole's rim",
                part: Box::new(|past| {
                    let finned = join(&block([-20.0, -15.0, 0.0], [20.0, 15.0, 5.0]), &block([-1.5, -15.0, 5.0], [1.5, 15.0, 20.0]));
                    less(&finned, &rod([6.0 - past, 0.0, -5.0], 2.5, 20.0))
                }),
                blend: 2.0,
                only_root: false,
                volume: Box::new(|_| 7350.0 + 60.0 * 4.0 * (1.0 - PI / 4.0) - PI * 2.5 * 2.5 * 5.0),
                builds: EVERY,
            },
            Contact {
                name: "two round feet",
                part: Box::new(move |past| join(&join(&long_plate(), &post(-13.0, 0.0)), &post(13.0 - past, 0.0))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |_| long_volume + 2.0 * blended_post),
                builds: NOT_PAST,
            },
            Contact {
                name: "a round foot and a straight one",
                part: Box::new(move |past| join(&join(&long_plate(), &post(-10.0, 0.0)), &block([7.0 - past, -30.0, 5.0], [13.0 - past, 30.0, 35.0]))),
                blend: BLEND,
                only_root: false,
                volume: Box::new(move |_| long_volume + blended_post + 6.0 * 60.0 * 25.0 + 2.0 * 60.0 * strip),
                builds: NOT_PAST,
            },
            Contact {
                name: "three feet at once, in a tray whose corners are rounded as well",
                part: Box::new(|past| {
                    let tray = less(&block([-40.0, -30.0, 0.0], [40.0, 30.0, 20.0]), &block([-10.0, -7.0, 12.0], [10.0, 7.0, 40.0]));
                    join(&tray, &rod([3.0 + past, 0.0, 10.0], 3.0, 30.0))
                }),
                blend: 2.0,
                only_root: false,
                volume: Box::new(|_| {
                    let round = 4.0 * (1.0 - PI / 4.0);
                    let three_rounds_meeting = 8.0 * (1.0 - PI / 6.0);
                    let floor = 2.0 * (16.0 + 10.0) * round;
                    let uprights = 4.0 * (8.0 - 2.0) * round;
                    let tray = 80.0 * 60.0 * 20.0 - 20.0 * 14.0 * 8.0 + floor + uprights + 4.0 * three_rounds_meeting;
                    tray + PI * 9.0 * 28.0 + ring(3.0, 2.0)
                }),
                builds: NOT_PAST,
            },
            Contact {
                name: "two straight feet, the face between them used up",
                part: Box::new(move |past| {
                    let one = join(&long_plate(), &block([-10.0, -30.0, 5.0], [-4.0, 30.0, 35.0]));
                    join(&one, &block([4.0 - past, -30.0, 5.0], [10.0 - past, 30.0, 35.0]))
                }),
                blend: BLEND,
                only_root: false,
                volume: Box::new(move |_| long_volume + 2.0 * 6.0 * 60.0 * 25.0 + 4.0 * 60.0 * strip),
                builds: ONLY_SHORT,
            },
            Contact {
                name: "a side the foot runs along, the face beyond it used up",
                part: Box::new(move |past| join(&square_plate(), &block([-30.0, 16.0 + past, 5.0], [30.0, 26.0 + past, 30.0]))),
                blend: BLEND,
                only_root: false,
                volume: Box::new(move |_| square_volume + 60.0 * 10.0 * 20.0 + 2.0 * 60.0 * strip),
                builds: ONLY_SHORT,
            },
            Contact {
                name: "a side a short wall's foot runs along",
                part: Box::new(move |past| join(&square_plate(), &block([-10.0, 16.0 + past, 5.0], [10.0, 26.0 + past, 30.0]))),
                blend: BLEND,
                only_root: false,
                volume: Box::new(move |_| square_volume + 20.0 * 10.0 * 20.0 + 60.0 * strip + 4.0 * mitred_corner),
                builds: ONLY_SHORT,
            },
            Contact {
                name: "a round recess the foot fills",
                part: Box::new(|past| {
                    let cup = less(&rod([0.0; 3], 30.0, 20.0), &rod([0.0, 0.0, 10.0], FOOT_RADIUS - past, 20.0));
                    join(&cup, &rod([0.0, 0.0, 5.0], POST_RADIUS, 20.0))
                }),
                blend: BLEND,
                only_root: true,
                volume: Box::new(|past| {
                    PI * (900.0 * 20.0 - (FOOT_RADIUS - past).powi(2) * 10.0) + PI * 81.0 * 15.0 + ring(POST_RADIUS, BLEND)
                }),
                builds: ONLY_SHORT,
            },
            Contact {
                name: "a post no taller than its blend",
                part: Box::new(move |past| join(&square_plate(), &rod([0.0, 0.0, 5.0], POST_RADIUS, 5.0 + BLEND - past))),
                blend: BLEND,
                only_root: true,
                volume: Box::new(move |past| square_volume + PI * 81.0 * (BLEND - past) + ring(POST_RADIUS, BLEND)),
                builds: ONLY_SHORT,
            },
        ];

        let turn_axis = DVec3::new(1.0, 2.0, 3.0).normalize();
        for contact in &contacts {
            for (step, past) in [-0.01, 0.0, 0.01].into_iter().enumerate() {
                for turn_deg in [0.0, 101.0_f64] {
                    let what = format!("{}, {past} mm past, turned {turn_deg}", contact.name);
                    let part = (contact.part)(past).rotated(DVec3::ZERO, turn_axis, turn_deg.to_radians());
                    let inside_corners: Vec<Edge> = selectable_edges(&part)
                        .unwrap()
                        .into_iter()
                        .filter(|e| e.dihedral == Some(Dihedral::Concave))
                        .filter(|e| !contact.only_root || (e.length - 2.0 * PI * POST_RADIUS).abs() < 0.1)
                        .flat_map(|e| e.edges)
                        .collect();
                    let kind = Treat::Fillet(BlendContinuity::Tangent);
                    let built = attempt_treatment(&part, &inside_corners, contact.blend, kind, bbox(&part));
                    assert_eq!(built.is_ok(), contact.builds[step], "{what}: {:?}", built.as_ref().err());
                    if let Ok(built) = built {
                        let expected = (contact.volume)(past);
                        let volume = built.signed_volume();
                        assert!((volume - expected).abs() < 1e-3, "{what}: {volume} vs {expected}");
                        for deflection in [crate::protocol::SHOWN_DEFLECTION_MM, crate::protocol::MEASURING_DEFLECTION_MAX_MM] {
                            assert_eq!(open_mesh_edges(&built, deflection), 0, "{what}, meshed at {deflection}");
                        }
                    }
                }
            }
        }
    }

    /// How many edges of the welded mesh do not join two triangles, as
    /// `serve::draw` counts them to refuse a solid. On a copy with no mesh: the
    /// checks before this leave a fine one, which a coarser request would reuse.
    fn open_mesh_edges(shape: &Shape, deflection: f64) -> usize {
        let settings = opencascade::mesh::MeshSettings { deflection, ..Default::default() };
        let mesh = shape.bare_copy().unwrap().mesh_with(&settings).expect("the solid meshes");
        let welded = parcad_core::mesh::Tessellation {
            vertices: mesh.vertices.iter().map(|v| v.as_vec3().to_array()).collect(),
            triangles: mesh.indices.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
            resolution_mm: deflection,
        }
        .weld(1e-3);
        welded.stats().non_manifold_edges
    }

    /// A contact is a distance in millimetres. On a cylinder the kernel's
    /// parameter is an angle, and 1e-7 of it at a radius of 1000 mm is 1e-4 mm:
    /// a hole's rim 5e-5 mm clear of a rib's fillet was joined to it.
    #[test]
    fn a_foot_just_clear_of_an_edge_on_a_wide_cylinder_is_not_joined_to_it() {
        const DRUM_RADIUS: f64 = 1000.0;
        const HALF_RIB: f64 = 5.0;
        const HOLE_RADIUS: f64 = 6.0;
        const BLEND: f64 = 4.0;
        const HEIGHT: f64 = 60.0;

        let edges_with_rim_clear_by = |clear: f64| {
            let drum: Shape = AdHocShape::make_cylinder(DVec3::ZERO, DRUM_RADIUS, HEIGHT).0.into();
            let rib: Shape = AdHocShape::make_box_point_point(
                DVec3::new(-HALF_RIB, 0.9 * DRUM_RADIUS, 0.0),
                DVec3::new(HALF_RIB, DRUM_RADIUS + 20.0, HEIGHT),
            )
            .0
            .into();
            let ribbed = unified(drum.union(&rib).shape);

            let foot_angle = ((HALF_RIB + BLEND) / (DRUM_RADIUS + BLEND)).asin();
            let hole_half_angle = (HOLE_RADIUS / DRUM_RADIUS).asin();
            let hole_angle = foot_angle + hole_half_angle + clear / DRUM_RADIUS;
            let upright: Shape = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, 0.9 * DRUM_RADIUS), HOLE_RADIUS, 0.2 * DRUM_RADIUS).0.into();
            let along_y = upright.rotated(DVec3::ZERO, DVec3::X, -std::f64::consts::FRAC_PI_2);
            let hole = along_y
                .rotated(DVec3::ZERO, DVec3::Z, -hole_angle)
                .translated(DVec3::Z * (HEIGHT / 2.0));
            let part = unified(ribbed.subtract(&hole).shape);

            let root_middle = DVec3::new(HALF_RIB, (DRUM_RADIUS * DRUM_RADIUS - HALF_RIB * HALF_RIB).sqrt(), HEIGHT / 2.0);
            let root: Vec<Edge> = selectable_edges(&part)
                .unwrap()
                .into_iter()
                .filter(|e| (e.centre - root_middle).length() < 1e-4)
                .flat_map(|e| e.edges)
                .collect();
            assert_eq!(root.len(), 1, "the rib's root beside the hole, {clear} mm clear");
            let kind = Treat::Fillet(BlendContinuity::Tangent);
            let built = attempt_treatment(&part, &root, BLEND, kind, bbox(&part)).unwrap_or_else(|e| panic!("{clear} mm clear: {e}"));
            built.edges().count()
        };

        let apart = edges_with_rim_clear_by(1.0);
        assert_eq!(edges_with_rim_clear_by(5e-5), apart, "5e-5 mm is a gap");
        assert!(edges_with_rim_clear_by(0.0) > apart, "touching, both curves are cut at the contact");
    }

    /// The coincident-face trap, measured as topology. A cutter 0.004 mm short
    /// of the face it enters does not make a thin-lidded pocket — it makes no
    /// pocket at all: one solid, two shells, the tool's own shape sealed inside.
    /// The two safe rows of the docs/GOTCHAS.md table stay at zero voids, which
    /// is what lets the refusal fire on the accident and not on `v-block.js`.
    #[test]
    fn a_buried_cutter_seals_a_void_and_a_flush_or_proud_one_does_not() {
        let plate = AdHocShape::make_box_point_point(
            DVec3::new(-30.0, -20.0, -10.0),
            DVec3::new(30.0, 20.0, 10.0),
        )
        .0;
        assert_eq!(plate.internal_void_count(), 0);

        let pocket_to = |top: f64| {
            AdHocShape::make_box_point_point(
                DVec3::new(-15.0, -10.0, 6.0),
                DVec3::new(15.0, 10.0, top),
            )
            .0
        };

        // 0.004 mm short of the top face: the shipped field defect.
        assert_eq!(plate.subtract(&pocket_to(9.996)).shape.internal_void_count(), 1);
        // Exactly on the face, and 3 mm proud of it: correct open pockets.
        assert_eq!(plate.subtract(&pocket_to(10.0)).shape.internal_void_count(), 0);
        assert_eq!(plate.subtract(&pocket_to(13.0)).shape.internal_void_count(), 0);
        // A blind pocket short of the *far* face is an ordinary feature.
        assert_eq!(
            plate
                .subtract(&AdHocShape::make_box_point_point(
                    DVec3::new(-15.0, -10.0, 6.0),
                    DVec3::new(15.0, 10.0, 13.0),
                ).0)
                .shape
                .internal_void_count(),
            0
        );
    }

    #[test]
    fn a_cut_that_seals_a_void_is_refused_with_the_overshoot_rule() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 2,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 60, "y": 40, "z": 20 } },
                    { "op": "cuboid", "size": { "x": 30, "y": 20, "z": 3.996 } },
                    { "op": "difference", "base": 0, "tools": [3], "blend": 0.0 },
                    { "op": "translate", "child": 1, "by": { "x": 0, "y": 0, "z": 7.998 } }
                ]
            }"#,
        )
        .unwrap();

        let err = match build(&doc) {
            Ok(_) => panic!("a cut that seals a void must refuse, not build"),
            Err(e) => e.to_string(),
        };
        assert!(
            err.contains("sealed 1 closed void(s)") && err.contains("holeFor"),
            "the refusal must name the void and the overshoot fix, got: {err}"
        );
    }

    #[test]
    fn growth_slip_is_one_sided() {
        let before = (DVec3::splat(-5.0), DVec3::splat(5.0));
        // Shrinking is the normal outcome of a fillet and must read as zero.
        let shrunk = (DVec3::splat(-4.0), DVec3::splat(4.0));
        assert_eq!(growth_slip(before, shrunk), 0.0);

        // Growing on any single axis, in either direction, is the failure.
        let grew_up = (DVec3::splat(-5.0), DVec3::new(5.0, 5.0, 5.4));
        assert!((growth_slip(before, grew_up) - 0.4).abs() < 1e-9);
        let grew_down = (DVec3::new(-5.3, -5.0, -5.0), DVec3::splat(5.0));
        assert!((growth_slip(before, grew_down) - 0.3).abs() < 1e-9);
    }

    #[test]
    fn fillet_larger_than_the_material_is_rejected_not_returned() {
        // OCCT answers this one with a shape instead of an error, and the shape
        // is a 10 mm cube that came back roughly 14.95 x 14.10 x 10.54 mm. The
        // post-condition is the only thing standing between that and the user.
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    { "op": "fillet", "child": 0, "radius": 8, "selector": ">Z" }
                ]
            }"#,
        )
        .unwrap();

        // `Shape` is not Debug, so unwrap_err() is unavailable here.
        let err = match build(&doc) {
            Ok(_) => panic!("the kernel returned a shape for a fillet that cannot fit"),
            Err(e) => e.to_string(),
        };
        assert!(
            err.contains("outside the solid it started from"),
            "expected a containment refusal, got: {err}"
        );
    }

    #[test]
    fn chamfers_one_selected_box_corner() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "chamfer",
                        "child": 0,
                        "distance": 1,
                        "vertices": ">X and >Y and >Z",
                        "expect": { "count": 1 }
                    }
                ]
            }"#,
        )
        .unwrap();

        let target = inspect_edge_target(&doc, 1).unwrap();
        assert_eq!(target.edges.len(), 3);
        assert_eq!(target.vertices.len(), 1);
        build(&doc).unwrap();
    }

    #[test]
    fn chamfers_one_selected_box_edge() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "chamfer",
                        "child": 0,
                        "distance": 1,
                        "selector": ">Z and >Y and |X",
                        "expect": { "count": 1 }
                    }
                ]
            }"#,
        )
        .unwrap();

        let unchamfered_edges = build_node(&doc, 0, DVec3::ZERO)
            .unwrap()
            .shape
            .edges()
            .count();
        let chamfered_edges = build(&doc).unwrap().edges().count();

        // The selected edge is replaced by the new bevel-face boundary.
        assert_eq!(chamfered_edges, unchamfered_edges + 6);
    }

    #[test]
    fn target_preview_resolves_the_pre_treatment_edge() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "units": "mm",
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 80, "y": 60, "z": 8 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 2,
                        "selector": ">Z and >Y and |X"
                    }
                ]
            }"#,
        )
        .unwrap();

        let target = inspect_edge_target(&doc, 1).unwrap();
        assert_eq!(target.edges.len(), 1);
        assert!(target.vertices.is_empty());
        assert_eq!(target.edges[0].id, "target@1.0");
        assert!((target.edges[0].length_mm - 80.0).abs() < 1e-3);
    }

    #[test]
    fn target_preview_follows_a_parent_translation() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 2,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "selector": ">Z and >Y and |X"
                    },
                    { "op": "translate", "child": 1, "by": { "x": 20, "y": 0, "z": 0 } }
                ]
            }"#,
        )
        .unwrap();

        let target = inspect_edge_target(&doc, 1).unwrap();
        assert_eq!(target.edges.len(), 1);
        assert!((target.edges[0].center[0] - 20.0).abs() < 1e-3);
    }

    #[test]
    fn vertex_target_preview_follows_a_parent_translation() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 2,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "vertices": ">X and >Y and >Z",
                        "expect": { "count": 1 }
                    },
                    { "op": "translate", "child": 1, "by": { "x": 20, "y": 0, "z": 0 } }
                ]
            }"#,
        )
        .unwrap();

        let target = inspect_edge_target(&doc, 1).unwrap();
        assert_eq!(target.vertices.len(), 1);
        assert_eq!(target.vertices[0].id, "target-vertex@1.0");
        assert_eq!(target.vertices[0].point, [25.0, 5.0, 5.0]);
    }

    #[test]
    fn target_preview_follows_parent_rotation_and_scale() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 3,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "selector": ">Z and >Y and |X"
                    },
                    {
                        "op": "rotate",
                        "child": 1,
                        "axis": { "x": 0, "y": 0, "z": 1 },
                        "degrees": 90
                    },
                    { "op": "scale", "child": 2, "by": { "x": 2, "y": 2, "z": 2 } }
                ]
            }"#,
        )
        .unwrap();

        let target = inspect_edge_target(&doc, 1).unwrap();
        assert_eq!(target.edges.len(), 1);
        assert!((target.edges[0].center[0] + 10.0).abs() < 1e-3);
        assert!(target.edges[0].center[1].abs() < 1e-3);
        assert!((target.edges[0].center[2] - 10.0).abs() < 1e-3);
        assert!((target.edges[0].length_mm - 20.0).abs() < 1e-3);
    }

    #[test]
    fn unsupported_fillet_recipe_is_rejected_before_kernel_work() {
        let doc: Doc = serde_json::from_str(
            r#"{
                "root": 1,
                "nodes": [
                    { "op": "cuboid", "size": { "x": 10, "y": 10, "z": 10 } },
                    {
                        "op": "fillet",
                        "child": 0,
                        "radius": 1,
                        "selector": ">Z and |X",
                        "recipe": { "continuity": "tangent", "corner": "setback" }
                    }
                ]
            }"#,
        )
        .unwrap();

        let error = match build_node(&doc, doc.root, DVec3::ZERO) {
            Ok(_) => panic!("setback corners must not be silently accepted"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("currently supports only \"rollingBall\""));
    }

    /// A box's four vertical edges run face to face and build curvature
    /// continuous, measured; all twelve meet three at a corner and are refused
    /// before the kernel is asked, naming a corner.
    #[test]
    fn smoothed_edges_are_measured_curvature_continuous_or_refused_at_a_corner() {
        let smooth = |selector: &str| -> Doc {
            serde_json::from_str(&format!(
                r#"{{
                    "root": 1,
                    "nodes": [
                        {{ "op": "cuboid", "size": {{ "x": 40, "y": 30, "z": 10 }} }},
                        {{
                            "op": "fillet",
                            "child": 0,
                            "radius": 4,
                            "selector": {selector},
                            "recipe": {{ "continuity": "curvature", "corner": "rollingBall" }}
                        }}
                    ]
                }}"#
            ))
            .unwrap()
        };

        let doc = smooth(r#""|Z""#);
        let (built, measured) = measuring_fits(|| build_node(&doc, doc.root, DVec3::ZERO));
        let built = built.expect("four vertical edges smooth");
        assert_eq!(built.shape.faces().count(), 10);
        let jump = measured.curvature_jump_per_mm.expect("a smooth() records its curvature step");
        assert!(jump < 1e-9, "curvature step {jump}/mm where a fillet's would be 0.25");

        let doc = smooth(r#"{ "dihedral": "convex" }"#);
        let error = match build_node(&doc, doc.root, DVec3::ZERO) {
            Ok(_) => panic!("three smoothed edges at a corner must be refused"),
            Err(error) => error.to_string(),
        };
        assert!(error.contains("3 of them meet at") && error.contains("fillet() the ones"), "{error}");
    }

    /// Adjacency must be symmetric, and indexed as the writer says it is.
    ///
    /// Both halves are assumptions the C++ makes and cannot check for itself.
    /// The indices come from `TopExp::MapShapes`, while the list they index is
    /// written by a separate `TopExp_Explorer` walk — the two agree, but that
    /// is a property of OCCT rather than of this code, and if it ever stopped
    /// holding every neighbour list would quietly name the wrong faces.
    /// Symmetry is the cheap check that catches it: a face's neighbour that
    /// does not name it back means the indices are not pointing where the
    /// writer thinks.
    #[test]
    fn face_adjacency_is_symmetric_and_indexed_as_written() {
        use crate::protocol::FaceSummary;

        // A drilled plate: six planes plus the bore, so the answer is known by
        // hand — the bore touches the top and bottom faces and nothing else.
        let body = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -20.0, -4.0),
            DVec3::new(20.0, 20.0, 4.0),
        )
        .0;
        let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
        let shape = body.subtract(&cutter).shape;

        let faces: Vec<FaceSummary> = serde_json::from_str(&shape.faces_json())
            .expect("the wrapper's own output must match the protocol schema");
        assert_eq!(faces.len(), shape.faces().count());

        for (index, face) in faces.iter().enumerate() {
            let index = index as u32;
            assert!(face.area_mm2 > 0.0, "face {index} has no area");
            for &neighbour in &face.adjacent {
                assert_ne!(neighbour, index, "a face is not its own neighbour");
                assert!(
                    (neighbour as usize) < faces.len(),
                    "neighbour {neighbour} is not a face"
                );
                assert!(
                    faces[neighbour as usize].adjacent.contains(&index),
                    "face {index} names {neighbour}, which does not name it back"
                );
            }
        }

        // The bore is the one cylinder, and a through hole in a plate opens on
        // exactly two faces. Anything else means adjacency is counting edges
        // rather than faces, or missing the seam.
        let bore = faces
            .iter()
            .position(|f| f.surface.kind == "cylinder")
            .expect("the drilled plate has a cylindrical bore");
        assert_eq!(faces[bore].adjacent.len(), 2, "a through hole opens on two faces");

        // And the areas are the closed forms: the bore is pi*d*h through 8 mm
        // of plate, the top face is the 40x40 square less the hole it lost.
        let bore_area = std::f64::consts::PI * 6.0 * 8.0;
        assert!(
            (faces[bore].area_mm2 - bore_area).abs() < 1e-6,
            "bore area {} is not pi*d*h = {bore_area}",
            faces[bore].area_mm2
        );
        let top = faces[bore].adjacent[0] as usize;
        let expected = 40.0 * 40.0 - std::f64::consts::PI * 9.0;
        assert!(
            (faces[top].area_mm2 - expected).abs() < 1e-6,
            "the drilled face measures {} rather than {expected}",
            faces[top].area_mm2
        );
    }



    /// The mesher's face number and the geometry report's must be the same number.
    ///
    /// This is the join the whole face story rests on: a raycast gives a
    /// triangle, `FaceRun` turns that into a face number, and everything that
    /// then *describes* that face — surface kind, area, neighbours — is looked
    /// up by it. The two walks are not the same code, and once were not the
    /// same walk: the writer stopped at the first solid, so a body of two
    /// pieces described the second's faces as whatever came next. Two drilled
    /// plates that never meet are that body.
    ///
    /// Checked by geometry rather than by index, because two lists agreeing in
    /// length proves nothing: every triangle of run *i* has to actually lie on
    /// the surface face *i* claims to be.
    #[test]
    fn a_meshed_faces_triangles_lie_on_the_surface_the_report_describes() {
        use crate::protocol::FaceSummary;

        let plate = |x: f64| {
            let body = AdHocShape::make_box_point_point(
                DVec3::new(x - 20.0, -20.0, -4.0),
                DVec3::new(x + 20.0, 20.0, 4.0),
            )
            .0;
            let cutter = AdHocShape::make_cylinder(DVec3::new(x, 0.0, -8.0), 3.0, 16.0).0;
            body.subtract(&cutter).shape
        };
        let shape = plate(0.0).union(&plate(100.0)).shape;
        assert!(shape.single_solid().is_none(), "the plates never meet");

        let described: Vec<FaceSummary> = serde_json::from_str(&shape.faces_json()).unwrap();
        assert_eq!(described.len(), shape.faces().count(), "both plates' faces are described");
        let mesh = shape.mesh();

        for run in &mesh.faces {
            let surface = &described[run.face].surface;
            for triangle in run.start..run.start + run.count {
                for corner in 0..3 {
                    let point = mesh.vertices[mesh.indices[triangle * 3 + corner]];
                    // Tessellation sits inside a curved surface, so a vertex is
                    // allowed to be short of it by the chord error — but only
                    // ever on the surface it was meshed from.
                    // The centroid and direction the report gives are enough to
                    // place both surfaces this solid has: a plane through its
                    // own centre of mass, and a bore whose axis passes through
                    // one.
                    let centre = DVec3::from_array(described[run.face].centroid);
                    let direction =
                        DVec3::from_array(surface.direction.expect("a plane or a cylinder"));
                    let off = match surface.kind.as_str() {
                        "plane" => (point - centre).dot(direction).abs(),
                        "cylinder" => {
                            let axis = direction.normalize();
                            let radial = (point - centre) - axis * (point - centre).dot(axis);
                            (radial.length() - surface.radius.expect("a bore has a radius")).abs()
                        }
                        other => panic!("this solid has no {other} face"),
                    };
                    assert!(
                        off < 0.05,
                        "a triangle of face {} sits {off} mm off the {} it is reported to be",
                        run.face,
                        surface.kind
                    );
                }
            }
        }
    }

    /// The face runs must tile the index buffer, and name the kernel's own faces.
    ///
    /// This is the join everything face-shaped rests on: a viewer turns a
    /// raycast hit into a triangle number, the runs turn that into a face
    /// number, and anything that later describes or selects that face has to
    /// mean the same face by it. Each half fails silently on its own — a
    /// mis-tiled buffer highlights a neighbouring patch, and a run numbered by
    /// its position rather than by its face still counts to a plausible total.
    #[test]
    fn face_runs_tile_the_buffer_and_carry_the_kernels_own_face_numbers() {
        // A drilled plate: nine faces, and the bore is the curved one whose
        // triangulation the run boundaries have to survive.
        let body = AdHocShape::make_box_point_point(
            DVec3::new(-20.0, -20.0, -4.0),
            DVec3::new(20.0, 20.0, 4.0),
        )
        .0;
        let cutter = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -8.0), 3.0, 16.0).0;
        let shape = body.subtract(&cutter).shape;

        let faces = shape.faces().count();
        let mesh = shape.mesh();
        let triangles = mesh.indices.len() / 3;

        assert!(!mesh.faces.is_empty(), "a meshed solid must attribute its triangles");

        // Every triangle belongs to exactly one face: the runs start at zero,
        // meet end to end, and finish at the end of the buffer. A gap would be
        // triangles that belong to no face; an overlap, a triangle claimed by
        // two.
        let mut next = 0;
        for run in &mesh.faces {
            assert_eq!(run.start, next, "face runs must meet end to end");
            assert!(run.count > 0, "a run with no triangles is not a run");
            next += run.count;
        }
        assert_eq!(next, triangles, "the runs must cover the whole index buffer");

        // And the number each run carries is the kernel's face number, not the
        // run's own position. They coincide here — every face of this solid
        // triangulates — so what is being pinned is that they are read from the
        // right place: strictly increasing, and inside the shape's face count.
        assert_eq!(mesh.faces.len(), faces, "this solid's faces all triangulate");
        for (position, run) in mesh.faces.iter().enumerate() {
            assert!(run.face < faces, "face {} is outside the shape's {faces} faces", run.face);
            assert_eq!(run.face, position, "runs are in the shape's own face order");
        }
    }

    /// The kernel's half of `eval/sections.json`: an extrusion of each outline
    /// lowered, or, for `kernel_alone`, its face checked with nothing in front.
    #[test]
    fn agrees_with_the_shared_section_corpus() {
        use parcad_core::section::{self, SectionEntry};
        use serde_json::Value;
        let corpus: Value = serde_json::from_str(include_str!("../../../eval/sections.json")).unwrap();
        let mut wrong = Vec::new();
        let cases = corpus["cases"].as_array().unwrap();
        for case in cases {
            let expected = &case["kernel"];
            if expected.is_null() || expected.get("crashes").is_some() {
                continue;
            }
            let outline = &case["outline"];
            let got = if case["kernel_alone"] == true {
                let entries: Vec<SectionEntry> = serde_json::from_value(outline.clone()).unwrap();
                let resolved = section::resolve_unchecked(&entries, "extrude profile").unwrap();
                section_face_verdict(&resolved).map_err(|e| format!("{e:#}"))
            } else {
                let doc: Doc = serde_json::from_value(serde_json::json!({
                    "nodes": [{ "op": "extrude", "profile": outline, "height": 2.0 }],
                    "root": 0,
                }))
                .unwrap();
                build_part(&doc).map(|_| ()).map_err(|e| format!("{e:#}"))
            };
            let agrees = match (&got, expected.get("refuses").and_then(Value::as_str)) {
                (Ok(()), None) => expected["ok"] == true,
                (Err(message), Some(want)) => message.split(". ").next() == Some(want),
                _ => false,
            };
            if !agrees {
                wrong.push(format!("{} ({}):\n  expected {expected}\n  got      {got:?}", case["from"], case["why"]));
            }
        }
        assert!(
            wrong.is_empty(),
            "{} of {} kernel verdicts in eval/sections.json changed. If that was meant, rerun tools/section-fuzz.sh --keep DIR and bun tools/section-promote.ts DIR/verdicts.jsonl > eval/sections.json, and read the diff:\n{}",
            wrong.len(),
            cases.len(),
            wrong.join("\n")
        );
    }

    fn refusal_of(graph: &str) -> String {
        let doc: Doc = serde_json::from_str(graph).unwrap();
        match build_part(&doc) {
            Ok(_) => panic!("built a part the kernel's own checks should refuse: {graph}"),
            Err(e) => format!("{e:#}"),
        }
    }

    /// OpenCASCADE aborts on a primitive with no size. The DSL refuses the
    /// call; this is for a graph it did not write.
    #[test]
    fn a_primitive_with_no_size_is_refused_rather_than_built() {
        for (node, says) in [
            (r#"{"op": "cuboid", "size": {"x": 10, "y": 10, "z": 0}}"#, "a size of zero makes no solid"),
            (r#"{"op": "cylinder", "r": -2, "h": 10}"#, "both must be above zero"),
            (r#"{"op": "cylinder", "r": 5, "h": 0}"#, "both must be above zero"),
            (r#"{"op": "sphere", "r": 0}"#, "a radius must be above zero"),
        ] {
            let err = refusal_of(&format!(r#"{{"root": 0, "nodes": [{node}]}}"#));
            assert!(err.contains(says), "{err}");
        }
    }

    #[test]
    fn a_selector_that_matches_nothing_is_quoted_as_the_script_wrote_it() {
        let err = refusal_of(
            r#"{"root": 1, "nodes": [{"op": "cuboid", "size": {"x": 20, "y": 20, "z": 10}},
                {"op": "fillet", "child": 0, "radius": 1, "selector": {"curve": "circle", "role": "hole"},
                 "recipe": {"continuity": "tangent", "corner": "rollingBall"}}]}"#,
        );
        assert!(err.contains(r#"selector {"curve":"circle","role":"hole"} matched no edges"#), "{err}");
    }

    // Each of these built before, passed BRepCheck_Analyzer and closed its
    // mesh; docs/VALIDITY_CHECKS.md has the measurements.

    #[test]
    fn a_sweep_whose_path_crosses_itself_is_refused_where_it_does() {
        let err = refusal_of(
            r#"{"root": 0, "nodes": [{"op": "sweep", "profile": [[-3, -3], [3, -3], [3, 3], [-3, 3]],
                "path": [{"x": 0, "y": 0, "z": 0}, {"x": 40, "y": 0, "z": 0}, {"x": 40, "y": 30, "z": 0},
                         {"x": 20, "y": 30, "z": 0}, {"x": 20, "y": -20, "z": 0}], "bend": 5}]}"#,
        );
        assert!(err.contains("runs into itself near ("), "{err}");
        assert!(err.contains("The path passes (20.") && err.contains("further along"), "{err}");
    }

    /// A ruled loft's facet sag, asked side by side, is what one lookup asked
    /// point after point reads, to the bit: nothing a query finds is left for
    /// the next.
    #[test]
    fn a_facet_sag_reads_the_same_on_every_thread() {
        let section = |z: f64, turn: f64| {
            let points: Vec<DVec3> = (0..6)
                .map(|k| {
                    let a = turn + k as f64 * std::f64::consts::TAU / 6.0;
                    let r = if k % 2 == 0 { 20.0 } else { 14.0 };
                    DVec3::new(r * a.cos(), r * a.sin(), z)
                })
                .collect();
            let mid = |a: DVec3, b: DVec3| {
                let half = (a + b) / 2.0;
                half + DVec3::new(half.x, half.y, 0.0).normalize() * 3.0
            };
            let edges: Vec<Edge> = (0..6).map(|k| Edge::arc(points[k], mid(points[k], points[(k + 1) % 6]), points[(k + 1) % 6])).collect();
            Wire::from_edges(&edges)
        };
        let wires = [section(0.0, 0.0), section(15.0, 0.3), section(30.0, 0.7)];
        let profiles: Vec<LoftProfile> = wires.iter().map(LoftProfile::Wire).collect();
        let ruled = Shape::loft_through(&profiles, true).unwrap();
        let smooth = Shape::loft_through(&profiles, false).unwrap();
        for (from, to) in [(&ruled, &smooth), (&smooth, &ruled)] {
            let points = from.face_grid(FACET_GRID);
            let mut one = to.nearest_boundary();
            let in_turn: Vec<Option<u64>> = points.iter().map(|&p| one.nearest_within(p, f64::INFINITY).map(|hit| hit.distance.to_bits())).collect();
            let side_by_side: Vec<Option<u64>> = boundary_distances(&points, to).into_iter().map(|d| d.map(f64::to_bits)).collect();
            assert!(points.len() > 4 * FACET_RUN, "{} points make no runs to compare", points.len());
            assert_eq!(in_turn, side_by_side);
        }
    }

    #[test]
    fn a_curved_loft_whose_walls_cross_is_refused() {
        let err = refusal_of(
            r#"{"root": 0, "nodes": [{"op": "loft", "sections": [
                {"z": 0, "outline": [[-10, -10], [10, -10], {"through": [14, 0]}, [10, 10], [-10, 10]]},
                {"z": 20, "outline": [[10, 10], [-10, 10], {"through": [-14, 0]}, [-10, -10], [10, -10]]}]}]}"#,
        );
        assert!(err.contains("lofts through 2 sections") && err.contains("runs into itself"), "{err}");
    }

    /// A bed relief in one call: 1.2 mm across the underside, 0.4 mm up the
    /// walls, round a plate whose corners are rounded, so the bevel runs one
    /// chain of lines and arcs. Removed is b·((50 + 5π)·a − π·a²/3) off a
    /// plate of (1200 − (4 − π)·25)·10 mm³; the same legs the other way
    /// round would leave 11,754.06, 0.40 mm³ less.
    #[test]
    fn an_unequal_chamfer_puts_its_distance_on_the_named_face() {
        let relief = |legs: &str| {
            build(&serde_json::from_str(&format!(
                r#"{{"units":"mm","root":2,"nodes":[
                    {{"op":"cuboid","size":{{"x":40,"y":30,"z":10}}}},
                    {{"op":"fillet","child":0,"radius":5,"selector":"|Z"}},
                    {{"op":"chamfer","child":1,"distance":1.2,"selector":"<Z","unequal":{legs}}}]}}"#
            ))
            .unwrap())
        };
        let (a, b) = (1.2, 0.4);
        let plate = (1200.0 - (4.0 - std::f64::consts::PI) * 25.0) * 10.0;
        let removed = |a: f64, b: f64| b * ((50.0 + 5.0 * std::f64::consts::PI) * a - std::f64::consts::PI * a * a / 3.0);
        let built = relief(r#"{"face":"-z","other":0.4}"#).unwrap().signed_volume();
        assert!((built - (plate - removed(a, b))).abs() < 1e-6, "{built}");
        // 1.2 mm at atan(0.4 / 1.2) to the underside is the same bevel.
        let angled = relief(&format!(r#"{{"face":"-z","angle":{}}}"#, (b / a).atan().to_degrees())).unwrap().signed_volume();
        assert!((angled - built).abs() < 1e-6, "{angled} against {built}");
        // The walls face sideways: with the distance on them the legs trade places.
        let err = relief(r#"{"face":"+z","other":0.4}"#).err().expect("no selected edge has a face facing up").to_string();
        assert!(err.contains("has no face facing \"+z\"") && err.contains("adjacentTo: { faceNormal: \"+z\" }"), "{err}");
    }

    /// The legs a gate reads are the ones built: a bevel measured with its
    /// legs traded, or at another angle, is named with both numbers, and one
    /// within a micron passes.
    #[test]
    fn an_unequal_chamfer_built_with_other_legs_is_named() {
        let legs = |other: Option<f64>, angle: Option<f64>| {
            UnequalLegs::of(&ChamferLegs { face: ChamferFace::Normal(AxisDirection::NegZ), other, angle }, 1.2)
        };
        let built = |on: f64, across: f64, angle_deg: f64| {
            vec![MeasuredLegs { at: DVec3::new(20.0, 0.0, -5.0), on: Some(on), across: Some(across), angle_deg: Some(angle_deg) }]
        };
        let two = legs(Some(0.4), None);
        assert_eq!(two.fault(1.2, &built(1.2, 0.4000004, 18.43)), None);
        let traded = two.fault(1.2, &built(0.4, 1.2, 71.57)).expect("traded legs are a fault");
        assert!(traded.contains("measures 0.4000 mm on that face and 1.2000 mm across the edge, where 1.2 and 0.4 were asked"), "{traded}");
        // A probe at half the size is held to half of both legs.
        assert_eq!(two.fault(0.6, &built(0.6, 0.2, 18.43)), None);
        let angled = legs(None, Some(30.0));
        assert_eq!(angled.fault(1.2, &built(1.2, 0.6928, 30.0)), None);
        let steep = angled.fault(1.2, &built(1.2, 2.0785, 60.0)).expect("another angle is a fault");
        assert!(steep.contains("at 60.000° to it, where 1.2 mm at 30° were asked"), "{steep}");
        let unmeasured = vec![MeasuredLegs { at: DVec3::ZERO, on: None, across: None, angle_deg: None }];
        assert!(two.fault(1.2, &unmeasured).expect("no rail is a fault").contains("cannot be measured"));
    }

    /// Written cut-then-chamfer, built chamfer-then-cut: the chamfer's reach
    /// meets the pocket, so the box is chamfered first and the pocket cut
    /// through it. The kernel's own chamfer of the cut tray is the self-
    /// crossing solid the test below refuses.
    #[test]
    fn a_chamfer_through_the_wall_behind_it_is_built_before_the_pocket() {
        let doc: Doc = serde_json::from_str(
            r#"{"root": 4, "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 40, "z": 20}},
                {"op": "cuboid", "size": {"x": 32.45, "y": 34.35, "z": 20}},
                {"op": "translate", "child": 1, "by": {"x": 0, "y": 0, "z": 1.63}},
                {"op": "difference", "base": 0, "tools": [2], "blend": 0},
                {"op": "chamfer", "child": 3, "distance": 5.41, "selector": "<Z"}]}"#,
        )
        .unwrap();
        let part = build_part(&doc).unwrap();
        let report = part.treatment_edges.get(&4).expect("the chamfer reports");
        assert_eq!(report.before_cuts, vec![3]);
        assert_eq!(report.edges, 4);
        part.shape.check_validity(true).unwrap();
        assert!(part.shape.signed_volume() > 0.0);
    }

    /// The kernel on its own: a tray chamfered deeper than its walls comes
    /// back closed with its chamfer faces through the pocket, and the self-
    /// intersection check refuses it with a size measured to build.
    #[test]
    fn a_chamfer_through_the_wall_behind_it_is_refused_with_a_size_that_builds() {
        let block = AdHocShape::make_box_point_point(DVec3::new(-20.0, -20.0, 0.0), DVec3::new(20.0, 20.0, 20.0)).0;
        let pocket = AdHocShape::make_box_point_point(
            DVec3::new(-16.225, -17.175, 1.63),
            DVec3::new(16.225, 17.175, 21.63),
        )
        .0;
        let tray = unified(block.subtract(&pocket).shape);
        let target = EdgeTarget::Edges { selector: EdgeSelector::Directional("<Z".to_owned()), expect: None };
        let selected = select_edge_target(&tray, &target, &EdgeLineage::default(), 4, "tray").unwrap();
        assert_eq!(selected.report.edges, 4);
        let err = apply_treatment(None, 4, "tray", TreatmentKind::Chamfer(5.41, None), BuiltShape::untracked(tray), &selected)
            .err()
            .map(|e| format!("{e:#}"))
            .expect("the kernel's own chamfer is refused");
        assert!(err.contains("chamfers 4 edge(s) by 5.41 mm") && err.contains("runs into itself"), "{err}");
        assert!(err.contains("Largest distance measured to build on these edges"), "{err}");
    }

    #[test]
    fn a_blend_corner_that_folds_over_is_refused_by_its_own_face() {
        let err = refusal_of(
            r#"{"root": 5, "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}},
                {"op": "cuboid", "size": {"x": 3.26, "y": 40, "z": 11.21}},
                {"op": "translate", "child": 1, "by": {"x": 3.82, "y": 0, "z": 10}},
                {"op": "cylinder", "r": 3.67, "h": 30},
                {"op": "translate", "child": 3, "by": {"x": 1.11, "y": -0.36, "z": 0}},
                {"op": "difference", "base": 0, "tools": [2, 4], "blend": 0.4}]}"#,
        );
        assert!(err.contains("a face crosses itself"), "{err}");
    }

    /// Sixteen beads on a sphere, every rim rounded: each round is one
    /// B-spline face closed by a seam, and the kernel's check of a face
    /// against itself read that seam as a crossing at some radii — 0.1 and
    /// 0.15 on arm64, 0.2 on x86_64 Windows (docs/GOTCHAS.md, "A closed fillet
    /// ring was reported as crossing itself at its seam"). The volumes are the
    /// bare union's 2152.326 mm³ plus what sixteen concave rounds fill.
    #[test]
    fn a_fillet_ring_closed_by_a_seam_does_not_cross_itself() {
        for (radius, volume) in [(0.1, 2152.350), (0.15, 2152.375), (0.2, 2152.408)] {
            let mut nodes = vec![serde_json::json!({"op": "sphere", "r": 8}), serde_json::json!({"op": "sphere", "r": 1})];
            for i in 0..16 {
                let angle = f64::from(i) * std::f64::consts::TAU / 16.0;
                nodes.push(serde_json::json!({"op": "translate", "child": 1,
                    "by": {"x": 7.4 * angle.cos(), "y": 7.4 * angle.sin(), "z": 0}}));
            }
            nodes.push(serde_json::json!({"op": "union", "children": (2..18).collect::<Vec<_>>(), "blend": 0}));
            nodes.push(serde_json::json!({"op": "union", "children": [0, 18], "blend": 0}));
            nodes.push(serde_json::json!({"op": "fillet", "child": 19, "radius": radius,
                "selector": {"dihedral": "concave"}, "expect": {"count": 16}}));
            let doc: Doc = serde_json::from_value(serde_json::json!({"units": "mm", "root": 20, "nodes": nodes})).unwrap();
            let part = build_part(&doc).unwrap_or_else(|e| panic!("fillet {radius}: {e:#}"));
            assert!(part.shape.self_interference(0.0, 1).is_none(), "fillet {radius}: the whole-shape check");
            let measured = part.shape.signed_volume();
            assert!((measured - volume).abs() < 2e-3, "fillet {radius}: {measured} mm³");
        }
    }

    #[test]
    fn a_treatment_attempt_leaves_the_shape_it_was_given_as_it_was() {
        // Two cylinders crossing: blends of their seam that build and fail
        // BRepCheck used to leave a vertex of the input at 42 mm tolerance
        // for every later attempt to inherit.
        let run = Shape::from(AdHocShape::make_cylinder(DVec3::new(-50.0, 0.0, 0.0), 21.0, 100.0).0)
            .rotated(DVec3::new(-50.0, 0.0, 0.0), DVec3::Y, std::f64::consts::FRAC_PI_2);
        let branch = AdHocShape::make_cylinder(DVec3::new(0.0, 0.0, -10.0), 21.0, 60.0).0;
        let joined = BooleanShape::fuse_all(&run, [&branch]);
        let seam: Vec<Edge> = joined.new_edges().cloned().collect();
        let before = joined.shape.topology_report();
        let bounds = bbox(&joined.shape);
        // The sequence a refused 2 mm blend probes.
        for size in [2.0, 1.0, 1.5, 1.25] {
            let _ = attempt_treatment(&joined.shape, &seam, size, Treat::Fillet(BlendContinuity::Tangent), bounds);
            assert!(joined.shape.topology_report() == before, "the {size} mm attempt changed its input");
        }
    }

    #[test]
    fn a_shell_of_a_treated_solid_is_hollow_by_exactly_its_cavity() {
        let doc: Doc = serde_json::from_str(
            r#"{"root": 2, "nodes": [{"op": "cuboid", "size": {"x": 40, "y": 30, "z": 20}},
                {"op": "fillet", "child": 0, "radius": 5, "selector": "|Z"},
                {"op": "shell", "child": 1, "thickness": 2}]}"#,
        )
        .unwrap();
        let part = build_part(&doc).unwrap_or_else(|e| panic!("{e:#}"));
        let pi = std::f64::consts::PI;
        let expected = (1200.0 - (4.0 - pi) * 25.0) * 20.0 - (936.0 - (4.0 - pi) * 9.0) * 16.0;
        let measured = part.shape.signed_volume();
        assert!((measured - expected).abs() < 1e-5 * expected, "{measured} against {expected}");
    }

    #[test]
    fn an_inside_out_solid_is_measured_and_turned_shell_by_shell() {
        // A box with a sealed cavity, reversed whole: the outside reads as
        // material, the outer shell encloses a negative volume and the void a
        // positive one. Each shell is turned on its own.
        let block = Shape::from(AdHocShape::make_box_point_point(DVec3::splat(-10.0), DVec3::splat(10.0)).0);
        let cavity = Shape::from(AdHocShape::make_box_point_point(DVec3::splat(-4.0), DVec3::splat(4.0)).0);
        let hollow = block.subtract(&cavity).shape;
        assert!(hollow.orientation_faults().is_empty(), "{:?}", hollow.orientation_faults());
        let inside_out = hollow.reversed();
        let faults = inside_out.orientation_faults();
        assert!(faults.len() == 1 && faults[0].contains("is inside its outer surface") && faults[0].contains("1 of its 1 inner shell"), "{faults:?}");
        let turned = facing_outward(inside_out, &|| "the test block".to_string()).unwrap_or_else(|e| panic!("{e:#}"));
        assert!((turned.signed_volume() - (8000.0 - 512.0)).abs() < 1e-6, "{}", turned.signed_volume());
        assert!(check_finished(&hollow.reversed(), "part").is_err());
    }

    #[test]
    fn an_offset_of_a_filleted_body_comes_back_facing_outward() {
        let doc: Doc = serde_json::from_str(
            r#"{"root": 2, "nodes": [{"op": "cuboid", "size": {"x": 50, "y": 30, "z": 20}},
                {"op": "fillet", "child": 0, "radius": 5, "selector": "|Z"},
                {"op": "offset", "child": 1, "distance": 1}]}"#,
        )
        .unwrap();
        let part = build_part(&doc).unwrap_or_else(|e| panic!("{e:#}"));
        assert!(part.shape.orientation_faults().is_empty());
        assert!(part.shape.signed_volume() > 0.0);
    }

    /// What kind of surface each face of a one-solid part is, beside the
    /// chains of nodes that made it.
    fn made_by(part: &BuiltPart) -> Vec<(String, Vec<Vec<u32>>)> {
        let faces = crate::perceive::describe_faces(&part.shape);
        assert_eq!(faces.len(), part.names[0].made_by.len(), "one record per face");
        faces.into_iter().map(|face| face.surface.kind).zip(part.names[0].made_by.iter().cloned()).collect()
    }

    fn graph(json: serde_json::Value) -> Doc {
        serde_json::from_value(json).unwrap()
    }

    /// A 40 × 40 × 10 plate (node 0) less a cylinder (1) moved 5 mm along x (2).
    fn drilled_plate() -> Doc {
        graph(serde_json::json!({"units":"mm","root":3,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
            {"op":"cylinder","r":3,"h":20},
            {"op":"translate","child":1,"by":{"x":5,"y":0,"z":0}},
            {"op":"difference","base":0,"tools":[2],"blend":0}
        ]}))
    }

    #[test]
    fn a_hole_wall_is_made_by_the_cylinder_its_move_and_the_cut() {
        let made = made_by(&build_part(&drilled_plate()).unwrap());
        assert_eq!(made.len(), 7);
        for (kind, chains) in made {
            let expected: &[u32] = if kind == "cylinder" { &[1, 2, 3] } else { &[0, 3] };
            assert_eq!(chains, [expected.to_vec()], "a {kind} face");
        }
    }

    #[test]
    fn a_chain_runs_through_a_rotation_and_names_the_fillet_that_made_a_blend() {
        let doc = graph(serde_json::json!({"units":"mm","root":2,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":10,"z":10}},
            {"op":"rotate","child":0,"axis":{"x":0,"y":0,"z":1},"degrees":30},
            {"op":"fillet","child":1,"radius":2,"selector":"|Z"}
        ]}));
        let made = made_by(&build_part(&doc).unwrap());
        let blends = made.iter().filter(|(kind, _)| kind == "cylinder").count();
        assert_eq!((made.len(), blends), (10, 4));
        for (kind, chains) in made {
            let expected: &[u32] = if kind == "cylinder" { &[2] } else { &[0, 1, 2] };
            assert_eq!(chains, [expected.to_vec()], "a {kind} face");
        }
    }

    /// The part a tag run first lost faces on: an extrusion turned twice and
    /// intersected with a box. The intersection used to keep no history.
    #[test]
    fn a_chain_runs_through_two_rotations_and_an_intersection() {
        let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"extrude","profile":[[-10,-10],[10,-10],[0,10]],"height":40,"draft":0,"tag":"glass"},
            {"op":"rotate","child":0,"axis":{"x":0,"y":1,"z":0},"degrees":90},
            {"op":"rotate","child":1,"axis":{"x":1,"y":0,"z":0},"degrees":90},
            {"op":"cuboid","size":{"x":20,"y":60,"z":60}},
            {"op":"intersection","children":[2,3],"blend":0}
        ]}));
        let part = build_part(&doc).unwrap();
        let made = part.names[0].made_by.clone();
        assert_eq!(made.len(), 5);
        assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 1, 2, 4]]).count(), 3, "the prism's three sides");
        assert_eq!(made.iter().filter(|chains| **chains == [vec![3, 4]]).count(), 2, "the box's two faces across it");
        let (_, glass) = part.names[0].tags.iter().find(|(tag, _)| tag == "glass").unwrap();
        assert_eq!(glass.len(), 3, "and the tag on the extrusion still names those sides");
    }

    /// Two boxes side by side with flush tops: the unify pass makes one top
    /// face of the two, and it has two makers.
    #[test]
    fn a_face_merged_from_two_solids_names_both_makers() {
        let doc = graph(serde_json::json!({"units":"mm","root":3,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"cuboid","size":{"x":10,"y":10,"z":10}},
            {"op":"translate","child":1,"by":{"x":5,"y":0,"z":0}},
            {"op":"union","children":[0,2],"blend":0}
        ]}));
        let made = build_part(&doc).unwrap().names[0].made_by.clone();
        assert_eq!(made.len(), 6);
        assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 3], vec![1, 2, 3]]).count(), 4, "top, bottom and both sides");
        assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 3]]).count(), 1);
        assert_eq!(made.iter().filter(|chains| **chains == [vec![1, 2, 3]]).count(), 1);
    }

    /// A shell's cavity comes from an offset that keeps no history, so the
    /// shell made it; the outside is still the box's.
    #[test]
    fn a_shell_keeps_the_outside_and_makes_the_cavity() {
        let doc = graph(serde_json::json!({"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":20}},
            {"op":"shell","child":0,"thickness":2}
        ]}));
        let made = build_part(&doc).unwrap().names[0].made_by.clone();
        assert_eq!(made.len(), 12);
        assert_eq!(made.iter().filter(|chains| **chains == [vec![0, 1]]).count(), 6);
        assert_eq!(made.iter().filter(|chains| **chains == [vec![1]]).count(), 6);
    }

    /// The chamfer is built before the pocket it runs through and the pocket
    /// cut again, and a chain still reads in the graph's order.
    #[test]
    fn a_treatment_built_before_its_cuts_still_comes_after_them_in_a_chain() {
        let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":40,"z":20}},
            {"op":"cuboid","size":{"x":32.45,"y":34.35,"z":20}},
            {"op":"translate","child":1,"by":{"x":0,"y":0,"z":1.63}},
            {"op":"difference","base":0,"tools":[2],"blend":0},
            {"op":"chamfer","child":3,"distance":5.41,"selector":"<Z"}
        ]}));
        let part = build_part(&doc).unwrap();
        assert_eq!(part.treatment_edges[&4].before_cuts, vec![3]);
        let made = part.names[0].made_by.clone();
        let count = |chain: &[u32]| made.iter().filter(|chains| **chains == [chain.to_vec()]).count();
        assert_eq!(
            (count(&[4]), count(&[0, 3, 4]), count(&[1, 2, 3, 4]), made.len()),
            (8, 6, 5, 19),
            "the chamfer's faces, each cut in two by the pocket, the block's, the pocket's, and no others"
        );
    }

    #[test]
    fn a_chain_ends_at_its_own_bodys_root() {
        let part = build_part(&two_body_doc(false)).unwrap();
        assert!(part.names[0].made_by.iter().all(|chains| *chains == [vec![0]]));
        assert!(part.names[1].made_by.iter().all(|chains| *chains == [vec![1, 2]]));
        assert_eq!((part.names[0].made_by.len(), part.names[1].made_by.len()), (6, 6));
    }

    /// The cache serves a subtree whatever its nodes are numbered, and the
    /// chains it kept are in the numbers of the document that built it.
    #[test]
    fn a_reused_subtree_reports_its_makers_under_their_new_node_ids() {
        let renumbered = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"sphere","r":1},
            {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
            {"op":"cylinder","r":3,"h":20},
            {"op":"translate","child":2,"by":{"x":5,"y":0,"z":0}},
            {"op":"difference","base":1,"tools":[3],"blend":0}
        ]}));
        let first = drilled_plate();
        let mut cache = BuildCache::default();
        with_reuse(&mut cache, &first, || build_part(&first).unwrap());
        let kept = cache.len();
        let made = with_reuse(&mut cache, &renumbered, || made_by(&build_part(&renumbered).unwrap()));
        assert_eq!(cache.len(), kept, "nothing was built again");
        for (kind, chains) in made {
            let expected: &[u32] = if kind == "cylinder" { &[2, 3, 4] } else { &[1, 4] };
            assert_eq!(chains, [expected.to_vec()], "a {kind} face");
        }
    }

    /// One peg drilled in two places, then the same part with a peg of its
    /// own for each hole: one cache key, and each hole's chain has to come
    /// out on its own peg, which only the path through the moves can say.
    #[test]
    fn a_node_shared_when_cached_is_renumbered_along_each_path_to_it() {
        let shared = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cylinder","r":3,"h":20},
            {"op":"translate","child":0,"by":{"x":-8,"y":0,"z":0}},
            {"op":"translate","child":0,"by":{"x":8,"y":0,"z":0}},
            {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
            {"op":"difference","base":3,"tools":[1,2],"blend":0}
        ]}));
        let apart = graph(serde_json::json!({"units":"mm","root":5,"nodes":[
            {"op":"cylinder","r":3,"h":20},
            {"op":"cylinder","r":3,"h":20},
            {"op":"translate","child":0,"by":{"x":-8,"y":0,"z":0}},
            {"op":"translate","child":1,"by":{"x":8,"y":0,"z":0}},
            {"op":"cuboid","size":{"x":40,"y":40,"z":10}},
            {"op":"difference","base":4,"tools":[2,3],"blend":0}
        ]}));
        let walls = |part: &BuiltPart| -> Vec<(bool, Vec<Vec<u32>>)> {
            crate::perceive::describe_faces(&part.shape)
                .into_iter()
                .zip(&part.names[0].made_by)
                .filter(|(face, _)| face.surface.kind == "cylinder")
                .map(|(face, chains)| (face.centroid[0] < 0.0, chains.clone()))
                .collect()
        };
        let mut cache = BuildCache::default();
        let mut before = with_reuse(&mut cache, &shared, || walls(&build_part(&shared).unwrap()));
        before.sort();
        assert_eq!(before, [(false, vec![vec![0, 2, 4]]), (true, vec![vec![0, 1, 4]])]);
        let kept = cache.len();
        let mut after = with_reuse(&mut cache, &apart, || walls(&build_part(&apart).unwrap()));
        after.sort();
        assert_eq!(cache.len(), kept, "nothing was built again");
        assert_eq!(after, [(false, vec![vec![1, 3, 5]]), (true, vec![vec![0, 2, 5]])]);
    }

    /// `FaceMakers::moved_onto` pairs a moved shape's faces with the
    /// original's by position. Measured here on every transform the backend
    /// applies: each face of the copy is the original's face in that place,
    /// moved alone.
    #[test]
    fn a_moved_copy_lists_its_faces_in_the_originals_order() {
        let doc = graph(serde_json::json!({"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":40,"y":30,"z":10}},
            {"op":"cylinder","r":3,"h":20},
            {"op":"translate","child":1,"by":{"x":5,"y":2,"z":0}},
            {"op":"difference","base":0,"tools":[2],"blend":0},
            {"op":"fillet","child":3,"radius":2,"selector":"|Z"}
        ]}));
        let part = build(&doc).unwrap();
        let originals = unique_faces(part.faces().collect());
        let moves: [(&str, &dyn Fn(&Shape) -> Shape); 5] = [
            ("move", &|shape| shape.translated(DVec3::new(3.0, -4.0, 5.0))),
            ("turn", &|shape| shape.rotated(DVec3::ZERO, DVec3::new(1.0, 2.0, 3.0).normalize(), 0.7)),
            ("mirror", &|shape| shape.scaled_uniform(DVec3::ZERO, -1.0).rotated(DVec3::ZERO, DVec3::X, std::f64::consts::PI)),
            ("scale", &|shape| shape.scaled_uniform(DVec3::ZERO, 2.5)),
            ("stretch", &|shape| shape.scaled_axes(DVec3::new(1.0, 2.0, 0.5)).unwrap()),
        ];
        for (name, moved) in moves {
            let copies = unique_faces(moved(&part).faces().collect());
            assert_eq!(copies.len(), originals.len(), "{name}");
            for (i, (original, copy)) in originals.iter().zip(&copies).enumerate() {
                let alone = Face::from_shape(&moved(&Shape::from(original.clone())));
                assert_eq!(face_key(copy), face_key(&alone), "{name}: face {i}");
            }
        }
    }

    /// Two 10 × 10 × 3 pieces 10 mm apart (node 4) less `tool`, a box at
    /// `at` intersected with a longer one: a compound, as every intersection is.
    fn two_pieces_less_a_compound(tool: [f64; 3], at: [f64; 3]) -> Doc {
        let [x, y, z] = tool;
        graph(serde_json::json!({"units":"mm","root":10,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":3}},
            {"op":"translate","child":0,"by":{"x":-10,"y":0,"z":1.5}},
            {"op":"cuboid","size":{"x":10,"y":10,"z":3}},
            {"op":"translate","child":2,"by":{"x":10,"y":0,"z":1.5}},
            {"op":"union","children":[1,3],"blend":0},
            {"op":"cuboid","size":{"x":x,"y":y,"z":z}},
            {"op":"translate","child":5,"by":{"x":at[0],"y":at[1],"z":at[2]}},
            {"op":"cuboid","size":{"x":x,"y":2.0 * y,"z":z}},
            {"op":"translate","child":7,"by":{"x":at[0],"y":at[1],"z":at[2]}},
            {"op":"intersection","children":[6,8],"blend":0},
            {"op":"difference","base":4,"tools":[9],"blend":0}
        ]}))
    }

    /// A tool holding one whole piece of a body leaves no seam and no face,
    /// with its skin 3.5 mm from the piece: the cut is right, 300 mm³, and
    /// was refused as a miss because the distance from a compound is from
    /// its skin.
    #[test]
    fn a_tool_that_holds_a_whole_piece_removes_it() {
        let doc = two_pieces_less_a_compound([40.0, 40.0, 10.0], [-20.0, 0.0, 1.5]);
        let material = build_node(&doc, 4, DVec3::ZERO).unwrap().shape;
        let tool = build_node(&doc, 9, DVec3::ZERO).unwrap().shape;
        use opencascade::primitives::ShapeType::Compound;
        assert_eq!((material.shape_type(), tool.shape_type()), (Compound, Compound));
        let (gap, _, _) = tool.least_distance_to(&material).unwrap();
        assert!((gap - 3.5).abs() < 1e-9, "the skins are {gap} mm apart");
        assert!(!clear_of_material(&tool, &material));

        let part = build(&doc).unwrap();
        assert!((part.signed_volume() - 300.0).abs() < 1e-9, "{}", part.signed_volume());
        let (lo, hi) = bbox(&part);
        assert!(lo.distance(DVec3::new(5.0, -5.0, 0.0)) < 1e-9 && hi.distance(DVec3::new(15.0, 5.0, 3.0)) < 1e-9, "{lo:?}..{hi:?}");
    }

    /// The same compound tool where it holds nothing: in the gap between the
    /// pieces, inside the body's box, and well off the part.
    #[test]
    fn a_compound_tool_that_holds_no_piece_is_still_a_miss() {
        for (at, apart) in [([0.0, 0.0, 1.5], "3.000 mm apart"), ([0.0, 40.0, 1.5], "33.136 mm apart")] {
            let error = match build(&two_pieces_less_a_compound([4.0, 4.0, 2.0], at)) {
                Ok(_) => panic!("a tool at {at:?} touches neither piece and must be refused"),
                Err(e) => e.to_string(),
            };
            assert!(
                error.contains("removed nothing") && error.contains("meet nowhere") && error.contains(apart),
                "got: {error}"
            );
        }
    }

    /// A tool inside the pocket another tool of the same cut makes lies in
    /// the material, which the distance says only of a body in one piece.
    #[test]
    fn a_tool_inside_another_tools_pocket_is_no_miss_in_a_body_of_two_pieces() {
        let doc = graph(serde_json::json!({"units":"mm","root":9,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":6}},
            {"op":"translate","child":0,"by":{"x":-20,"y":0,"z":3}},
            {"op":"cuboid","size":{"x":20,"y":20,"z":6}},
            {"op":"translate","child":2,"by":{"x":20,"y":0,"z":3}},
            {"op":"union","children":[1,3],"blend":0},
            {"op":"cuboid","size":{"x":10,"y":10,"z":20}},
            {"op":"translate","child":5,"by":{"x":-20,"y":0,"z":3}},
            {"op":"cuboid","size":{"x":2,"y":2,"z":2}},
            {"op":"translate","child":7,"by":{"x":-20,"y":0,"z":3}},
            {"op":"difference","base":4,"tools":[6,8],"blend":0}
        ]}));
        let part = build(&doc).unwrap();
        assert!((part.signed_volume() - 4200.0).abs() < 1e-9, "{}", part.signed_volume());
    }
}
