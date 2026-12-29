//! Overhang, per body, in the orientation it prints: which faces face down
//! under the threshold angle, how much of the body is unsupported,
//! which ceilings are bridges, and what a support prism to the bed would
//! hold. The open half of printability in docs/PERCEPTION.md §6, asked for
//! by docs/COIN_HOLDER_REVIEW.md (mechanical §2.1, workflow §3).
//!
//! Measured on the mesh the kernel just laid on the exact solid, face by
//! face: a plane's angle is one number and is exact; anything curved leans
//! as its surface does at each triangle's corners and is cut where that
//! crosses the threshold, its area the triangles' own, to the mesher's
//! deflection, and the reply says so. Report the geometry, never a verdict
//! about a printer.
//!
//! A split is measured piece by piece: docs/GOTCHAS.md, "A split is measured piece by
//! piece".

use crate::perceive::Body;
use crate::protocol::{Bridge, CutThin, FaceSummary, Overhang, OverhangFace, Split, Teardrop, TeardropOn, Turned};
use crate::teardrop::{Fate, Hole};
use crate::stepped::outward;
use glam::DVec3;
use opencascade::mesh::Mesh;
use opencascade::adhoc::AdHocShape;
use opencascade::primitives::{BooleanShape, Crossing, Edge, Face, NearestBoundary, PointState, RayCaster, Shape, SolidProbe, Wire};
use parcad_core::planar_supports;

/// A lean this near the threshold lies on it. A plane's is exact; a curved
/// face's comes from normals the mesher keeps in single precision, good to
/// about 1e-6°.
const THRESHOLD_TIE_DEG: f64 = 1e-4;

/// How far the surface leans from the bed at each corner of a triangle,
/// degrees, facing down: 90 is a wall, past it faces up. A plane's is the
/// triangle's own; a curved face's is read from the mesher's `normals`, since
/// its triangle is a chord (docs/GOTCHAS.md, "A cone on the angle read half
/// overhanging"). A corner with no normal, a cone's apex, takes the chord's.
fn leans(chord: DVec3, normals: [DVec3; 3], up: DVec3) -> [f64; 3] {
    let lean = |n: DVec3| (-n.dot(up)).clamp(-1.0, 1.0).acos().to_degrees();
    let unit = normals.map(|normal| normal.try_normalize().filter(|n| n.dot(chord) > 0.5));
    match unit {
        [Some(a), Some(b), Some(c)] if a.dot(b) > 1.0 - 1e-12 && a.dot(c) > 1.0 - 1e-12 => [lean(chord); 3],
        _ => unit.map(|n| lean(n.unwrap_or(chord))),
    }
}

/// Up to four points in a plane, and how many of them there are.
type Outline = ([DVec3; 4], usize);

/// The part of a triangle that leans under `threshold_deg`, the lean running
/// evenly from corner to corner: its outline, with no points when nothing
/// does. A lean on the threshold is not under it.
fn under(corners: [DVec3; 3], leans: [f64; 3], threshold_deg: f64) -> Outline {
    let over = leans.map(|lean| if (lean - threshold_deg).abs() <= THRESHOLD_TIE_DEG { 0.0 } else { lean - threshold_deg });
    let mut outline = ([DVec3::ZERO; 4], 0);
    if over.iter().all(|d| *d >= 0.0) {
        return outline;
    }
    for at in 0..3 {
        let (before, next) = ((at + 2) % 3, (at + 1) % 3);
        // A corner on the threshold bounds what is under it, when a neighbour is.
        if over[at] < 0.0 || over[at] == 0.0 && (over[before] < 0.0 || over[next] < 0.0) {
            outline.0[outline.1] = corners[at];
            outline.1 += 1;
        }
        if over[at] * over[next] < 0.0 {
            outline.0[outline.1] = corners[at].lerp(corners[next], over[at] / (over[at] - over[next]));
            outline.1 += 1;
        }
    }
    outline
}

/// What of a mesh triangle hangs under the threshold with `up` up, and the
/// least its surface leans; `cross` is its two sides crossed.
fn hanging(corners: [DVec3; 3], cross: DVec3, normals: [DVec3; 3], up: DVec3, threshold_deg: f64) -> Option<(Outline, f64)> {
    // The mesher's own normals say which way is out.
    let out = normals[0] + normals[1] + normals[2];
    let chord = cross.normalize() * if cross.dot(out) < 0.0 { -1.0 } else { 1.0 };
    let leans = leans(chord, normals, up);
    let outline = under(corners, leans, threshold_deg);
    (outline.1 > 0).then(|| (outline, leans.into_iter().fold(f64::INFINITY, f64::min)))
}

/// An outline's area, and its centroid times that area.
fn area_and_moment((points, count): &Outline) -> (f64, DVec3) {
    (1..count.saturating_sub(1)).fold((0.0, DVec3::ZERO), |(area, moment), at| {
        let piece = 0.5 * (points[at] - points[0]).cross(points[at + 1] - points[0]).length();
        (area + piece, moment + (points[0] + points[at] + points[at + 1]) / 3.0 * piece)
    })
}
/// A face is a ceiling below this angle: a candidate bridge.
const CEILING_DEG: f64 = 1.0;
/// How near the lowest point a vertex may sit and still be on the bed.
const BED_TOLERANCE_MM: f64 = 0.01;
/// How far past a ceiling's edge a wall must reach to hold that edge up.
const PROBE_MM: f64 = 0.3;
/// And how far below it: less than any layer, so a step one layer deep holds the layer laid on it.
const PROBE_BELOW_MM: f64 = 0.05;
/// How far a support's sampled points may stray from its edge: the mesher's
/// own deflection, so a span is as good as every other number here.
const SUPPORT_DEFLECTION_MM: f64 = 0.01;
/// How many overhanging faces the reply lists; the rest are counted.
const LISTED: usize = 8;
/// How many parallel strands a ceiling is crossed by to find the ones that
/// end short of a wall: under 0.1 mm apart on a ceiling 200 mm wide.
const HANGING_STRANDS: usize = 2048;
/// The layer a step over a hole is offered at: `bridgeHoles`' own default.
const STEP_LAYER_MM: f64 = 0.2;
/// Another axis is worth naming when it leaves this much less facing down.
const TURN_GAIN_MM2: f64 = 1.0;
/// And when the body would rest on at least this much of its footprint that
/// way up: a disc on its rim leaves little facing down and stands on nothing.
const TURN_STANDS_ON: f64 = 0.1;
/// A split is offered up to this many pieces: past it the cut is taking an assembly apart (a plate off its eighteen pegs).
const SPLIT_PIECES: usize = 6;
/// And when it leaves at most this much of what faces down: a joint that still needs support under it buys little.
const SPLIT_LEAVES: f64 = 0.5;
/// How far past the body the two slabs that cut it reach, mm.
pub(crate) const SPLIT_BEYOND_MM: f64 = 1.0;
/// Past this many overhanging faces the support prism is not built: one
/// prism, fuse and cut per face is a boolean the size of the part. Nor is it
/// built when a curved face overhangs: a prism under a NURBS flank is a
/// NURBS-bounded solid, and forty of them fused took a thread past its
/// budget (the corpus's M8 pairs). Report nothing rather than something.
const SUPPORT_FACES: usize = 48;

/// Measure one body as it prints, `up` a unit vector. A face under
/// `threshold_deg` from the bed is overhang; a face on it, a 45° chamfer or a
/// teardrop's side at the default, is drawn there to print and is not. The
/// turn, the split and the support prism all measure at the same angle.
pub fn overhang(
    body: &Body,
    mesh: &Mesh,
    faces: &[FaceSummary],
    up: DVec3,
    declared: bool,
    threshold_deg: f64,
) -> Overhang {
    let height = |p: DVec3| p.dot(up);
    let bed = mesh.vertices.iter().map(|v| height(*v)).fold(f64::INFINITY, f64::min);
    // A frame on the bed plane, for spans.
    let seed = if up.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    let u = up.cross(seed).normalize();
    let v = up.cross(u);

    struct Hit {
        face: usize,
        area: f64,
        angle: f64,
        exact: bool,
        moment: DVec3,
        lo: (f64, f64),
        hi: (f64, f64),
        top: f64,
        bottom: f64,
    }
    let mut hits: Vec<Hit> = Vec::new();
    let mut bed_area = 0.0;
    let mut foot_lo = (f64::INFINITY, f64::INFINITY);
    let mut foot_hi = (f64::NEG_INFINITY, f64::NEG_INFINITY);
    for vertex in &mesh.vertices {
        let (a, b) = (vertex.dot(u), vertex.dot(v));
        foot_lo = (foot_lo.0.min(a), foot_lo.1.min(b));
        foot_hi = (foot_hi.0.max(a), foot_hi.1.max(b));
    }
    for run in &mesh.faces {
        let exact = faces.get(run.face).is_some_and(|f| f.surface.kind == "plane");
        let mut hit: Option<Hit> = None;
        for t in run.start..run.start + run.count {
            let [i, j, k] = [mesh.indices[3 * t], mesh.indices[3 * t + 1], mesh.indices[3 * t + 2]];
            let corners = [mesh.vertices[i], mesh.vertices[j], mesh.vertices[k]];
            let cross = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
            let area = 0.5 * cross.length();
            if area <= 0.0 {
                continue;
            }
            if corners.iter().all(|p| height(*p) - bed <= BED_TOLERANCE_MM) {
                bed_area += area;
                continue;
            }
            let Some((outline, lean)) = hanging(corners, cross, [mesh.normals[i], mesh.normals[j], mesh.normals[k]], up, threshold_deg) else {
                continue;
            };
            let entry = hit.get_or_insert_with(|| Hit {
                face: run.face,
                area: 0.0,
                angle: f64::INFINITY,
                exact,
                moment: DVec3::ZERO,
                lo: (f64::INFINITY, f64::INFINITY),
                hi: (f64::NEG_INFINITY, f64::NEG_INFINITY),
                top: f64::NEG_INFINITY,
                bottom: f64::INFINITY,
            });
            let (hung, moment) = area_and_moment(&outline);
            entry.area += hung;
            entry.angle = entry.angle.min(lean);
            entry.moment += moment;
            for p in &outline.0[..outline.1] {
                let (pa, pb) = (p.dot(u), p.dot(v));
                entry.lo = (entry.lo.0.min(pa), entry.lo.1.min(pb));
                entry.hi = (entry.hi.0.max(pa), entry.hi.1.max(pb));
                entry.top = entry.top.max(height(*p));
                entry.bottom = entry.bottom.min(height(*p));
            }
        }
        hits.extend(hit);
    }
    let footprint = (foot_hi.0 - foot_lo.0).max(0.0) * (foot_hi.1 - foot_lo.1).max(0.0);
    let unsupported: f64 = hits.iter().map(|h| h.area).sum::<f64>().max(0.0);
    let face_count = hits.len();
    hits.sort_by(|a, b| b.area.total_cmp(&a.area));

    // A ceiling is a bridge when a straight line through its middle meets
    // walls going down at both ends, with walls on every side of that middle.
    // The middle may sit in a hole in the ceiling, never in a bay beside it
    // or over material. A lip hangs from one wall, however curved its root;
    // three posts round the middle hold it, but no line through it reaches
    // two. The span is the shortest such line: a bar on two towers 40 apart
    // bridges 40, whatever its width.
    let body_faces: Vec<Face> = body.shape.faces().collect();
    let on_bed = |p: DVec3| [p.dot(u), p.dot(v)];
    // Which hits are ceilings and bridges, a hit to a thread: each question is
    // answered with a classifier and ray caster loaded once per thread.
    let looked = Solid { body, faces: &body_faces };
    let found_bridges = crate::threads::map_with(
        &hits,
        || (None, None),
        |(probe, caster): &mut (Option<SolidProbe>, Option<RayCaster>), hit: &Hit| -> Option<(Bridge, bool)> {
            let (body, body_faces) = looked.parts();
            let centre = hit.moment / hit.area;
            let face = body_faces.get(hit.face)?;
            let middle = on_bed(centre);
            let ceiling = hit.exact
                && hit.angle <= CEILING_DEG
                && planar_supports::encloses(&segments(&laid_flat(face.outer_wire().edges(), on_bed)), middle)
                && probe.get_or_insert_with(|| body.shape.solid_probe()).classify_points(&[centre - up * 1e-3], 1e-4)
                    != [PointState::Inside];
            if !ceiling {
                return None;
            }
            let probe = probe.get_or_insert_with(|| body.shape.solid_probe());
            let held = held_edges(probe, face, up);
            let edges: Vec<Edge> = face.edges().collect();
            let lines = laid_flat(edges.iter().cloned(), on_bed);
            let outline_less = |left_out: &[usize]| -> Vec<([[f64; 2]; 2], bool)> {
                lines
                    .iter()
                    .enumerate()
                    .filter(|(at, _)| !left_out.contains(at))
                    .flat_map(|(at, line)| {
                        let support = held.contains(&at);
                        line.windows(2).map(move |w| ([w[0], w[1]], support))
                    })
                    .collect()
            };
            let outline = outline_less(&[]);
            let walls: Vec<[[f64; 2]; 2]> = outline.iter().filter(|(_, support)| *support).map(|(segment, _)| *segment).collect();
            let hull = planar_supports::convex_hull(&walls.iter().flatten().copied().collect::<Vec<_>>());
            let span_mm = planar_supports::contains(&hull, middle, SUPPORT_DEFLECTION_MM)
                .then(|| planar_supports::shortest_crossing(middle, &walls))
                .flatten()?;
            let start = centre - up * 1e-3;
            let below = caster
                .get_or_insert_with(|| body.shape.ray_caster(1e-4))
                .cast(start, -up)
                .into_iter()
                .filter(|h| h.distance > 1e-3 && h.crossing == Crossing::Entering)
                .map(|h| h.distance + 1e-3)
                .next();
            let (hanging, _) = planar_supports::least_hanging(&outline, HANGING_STRANDS);
            let stepped_mm2 = (hanging.area > 0.0)
                .then(|| crate::stepped::stepped_edges(probe, face, up, STEP_LAYER_MM))
                .filter(|round| !round.is_empty())
                .map(|round| planar_supports::least_hanging(&outline_less(&round), HANGING_STRANDS).0.area);
            let tags = faces.get(hit.face).map(|f| f.tags.clone()).unwrap_or_default();
            Some((
                Bridge {
                    tag: tags.first().cloned(),
                    span_mm,
                    drop_mm: below.unwrap_or(hit.bottom - bed),
                    at: centre.to_array(),
                    sides: held.len(),
                    tags,
                    hanging_mm2: hanging.area,
                    hanging_reach_mm: hanging.reach,
                    stepped_mm2,
                },
                hanging.area <= 0.0,
            ))
        },
    );
    let largest_bridges_whole = found_bridges.first().and_then(Option::as_ref).is_some_and(|(_, whole)| *whole);
    let bridges: Vec<Bridge> = found_bridges.into_iter().flatten().map(|(bridge, _)| bridge).collect();
    let listed: Vec<OverhangFace> = hits
        .iter()
        .take(LISTED)
        .map(|hit| {
            let centre = hit.moment / hit.area;
            let span = (hit.hi.0 - hit.lo.0).max(hit.hi.1 - hit.lo.1).max(0.0);
            let summary = faces.get(hit.face);
            let tags = summary.map(|f| f.tags.clone()).unwrap_or_default();
            OverhangFace {
                tag: tags.first().cloned(),
                tags,
                surface: summary.map(|f| f.surface.kind.clone()).unwrap_or_else(|| "face".into()),
                angle_deg: hit.angle,
                exact: hit.exact,
                area_mm2: hit.area,
                at: centre.to_array(),
                span_mm: span,
                height_mm: hit.bottom - bed,
            }
        })
        .collect();

    // The support prism and trials below run booleans and meshes on a copy:
    // a boolean may widen tolerances on its arguments in place, and a piece
    // keeps the faces its cut missed so meshing it would re-mesh them on the
    // body. Running on a copy leaves `body.shape` read-only so bodies that
    // share topology can be measured side by side.
    // docs/DEV_GOTCHAS.md, "A kept face met a neighbour meshed finer".
    let trial = std::cell::LazyCell::new(|| body.shape.private_copy().unwrap_or_else(|_| body.shape.clone()));

    let support_mm3 = (face_count > 0 && face_count <= SUPPORT_FACES && hits.iter().all(|h| h.exact))
        .then(|| support_volume(&trial, &hits.iter().map(|h| (h.face, h.top)).collect::<Vec<_>>(), up, bed));

    // Cut at a ceiling's plane, what lies in that plane stops facing down: it is the bed of the pieces over the cut.
    let flat = |hit: &Hit| hit.exact && hit.angle <= CEILING_DEG && hit.top - hit.bottom <= BED_TOLERANCE_MM;
    let split = hits.first().filter(|hit| flat(hit) && !largest_bridges_whole).and_then(|ceiling| {
        let top = mesh.vertices.iter().map(|v| height(*v)).fold(f64::NEG_INFINITY, f64::max);
        let cut = cut_at(&trial, [u, v, up], (foot_lo, foot_hi), (bed, top), ceiling.bottom, threshold_deg)?;
        let whole = body.shape.signed_volume().abs();
        let pieces: Vec<&Piece> = cut.lower.iter().chain(&cut.upper).collect();
        let sound = cut.lost_mm3.abs() <= 1e-6 * whole + 1e-4 && !cut.lower.is_empty() && !cut.upper.is_empty();
        if !sound || pieces.len() > SPLIT_PIECES || !pieces.iter().all(|piece| piece.stands()) {
            return None;
        }
        // An empty sum of floats is -0.0, which a reply would print.
        let left = pieces.iter().map(|piece| piece.unsupported_mm2).sum::<f64>() + 0.0;
        if left > SPLIT_LEAVES * unsupported {
            return None;
        }
        let in_plane = |hit: &&Hit| flat(hit) && (hit.bottom - ceiling.bottom).abs() <= BED_TOLERANCE_MM;
        let bed_mm2: f64 = cut.upper.iter().map(|piece| piece.bed_mm2).sum();
        let mut smallest = pieces.iter().map(|piece| piece.size_mm).min_by(|a, b| (a[0] * a[1] * a[2]).total_cmp(&(b[0] * b[1] * b[2])))?;
        smallest.sort_by(|a, b| b.total_cmp(a));
        // Read last, on a cut that is otherwise offered: the one part of this that costs a search apiece.
        let diagonal = (foot_hi.0 - foot_lo.0).hypot(foot_hi.1 - foot_lo.1).hypot(top - bed);
        let spacing = (diagonal / crate::perceive::EDGE_SAMPLES_PER_DIAGONAL).max(1e-3);
        let thin: Vec<(Option<CutThin>, Option<CutThin>)> = pieces.iter().map(|piece| thinned(&piece.solid, up, ceiling.bottom, spacing)).collect();
        let thinnest = |of: Vec<&CutThin>| of.into_iter().min_by(|a, b| (a.thickness_mm, a.wedge_deg).partial_cmp(&(b.thickness_mm, b.wedge_deg)).unwrap_or(std::cmp::Ordering::Equal)).cloned();
        Some(Split {
            knife: thinnest(thin.iter().filter_map(|(knife, _)| knife.as_ref()).collect()),
            skin: thinnest(thin.iter().filter_map(|(_, skin)| skin.as_ref()).collect()),
            unsupported_mm2: left,
            bed_mm2,
            level_mm: ceiling.bottom,
            under: cut.lower.len(),
            over: cut.upper.len(),
            // What the upper pieces stand on is the ceilings in the cut's plane and the material it went through.
            joint_mm2: (bed_mm2 - hits.iter().filter(in_plane).map(|hit| hit.area).sum::<f64>()).max(0.0),
            smallest_mm: smallest,
        })
    });

    let lying = |face: &FaceSummary| face.surface.kind == "cylinder" && face.surface.direction.is_some_and(|d| DVec3::from(d).dot(up).abs() <= 1e-9);
    let roofs = hits.iter().any(|hit| faces.get(hit.face).is_some_and(lying));
    let down: Vec<(usize, f64)> = hits.iter().map(|hit| (hit.face, hit.area)).collect();
    let teardrop = roofs.then(|| teardropped(&trial, &body.face_tags, &down, up, threshold_deg)).flatten();

    Overhang {
        body: body.name.map(str::to_owned),
        up: up.to_array(),
        declared,
        threshold_deg,
        bed_mm2: bed_area,
        footprint_fraction: if footprint > 0.0 { bed_area / footprint } else { 0.0 },
        bed_level_mm: bed,
        unsupported_mm2: unsupported,
        face_count,
        faces: listed,
        down_faces: hits.iter().map(|h| h.face as u32).collect(),
        bridges,
        support_mm3,
        sampled: hits.iter().any(|h| !h.exact),
        least: (unsupported > 0.0).then(|| least_turned(mesh, up, threshold_deg, unsupported)).flatten(),
        split,
        teardrop,
    }
}

/// How many tags the teardrop offer measures one at a time: a cut and a mesh each.
const TEARDROP_TAGS: usize = 4;

/// The body with `.teardropHoles()` applied, pointed: what would face down,
/// read off the solid that op builds, and the same for `{ on }` naming each
/// tag nearest a hole, most roof facing down first. None where it finds no
/// hole to point. `tags` are each face's, nearest first; `down` is each face
/// facing down, by its place, with the area it has so.
fn teardropped(shape: &Shape, tags: &[Vec<String>], down: &[(usize, f64)], up: DVec3, threshold_deg: f64) -> Option<Teardrop> {
    let holes = crate::teardrop::holes(shape, up, false, tags);
    let pointed: Vec<&Hole> = holes.iter().filter(|hole| matches!(hole.fate, Fate::Pointed { .. })).collect();
    if pointed.is_empty() {
        return None;
    }
    let leaves = |chosen: &[&Hole]| -> Option<f64> {
        let tools: Vec<Shape> = crate::teardrop::Teardrops::of(chosen.iter().copied()).tools.into_iter().map(|(tool, _)| tool).collect();
        // Fused, then one cut: a compound of tools that cross, as two galleries' do, cuts two solids.
        let (first, rest) = tools.split_first()?;
        let tools = if rest.is_empty() { first.clone() } else { BooleanShape::fuse_all(first, rest).shape };
        let pointed = shape.subtract(&tools).shape;
        if !pointed.census().is_ok_and(|census| census.solids == 1) {
            return None;
        }
        Some(facing_down(&pointed.mesh(), up, threshold_deg).0)
    };
    let unsupported_mm2 = leaves(&pointed)?;
    let mut nearest: Vec<&str> = Vec::new();
    for hole in &pointed {
        if let Some(tag) = hole.tags.first().filter(|tag| !nearest.contains(&tag.as_str())) {
            nearest.push(tag);
        }
    }
    let roof_of = |tag: &str| -> f64 {
        let faces: Vec<usize> = pointed.iter().filter(|hole| hole.tags.iter().any(|t| t == tag)).flat_map(|hole| hole.faces.iter().copied()).collect();
        down.iter().filter(|(face, _)| faces.contains(face)).map(|(_, area)| area).sum()
    };
    let mut ranked: Vec<(&str, f64)> = nearest.iter().map(|tag| (*tag, roof_of(tag))).collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let on = ranked
        .iter()
        .map(|(tag, _)| *tag)
        .take(TEARDROP_TAGS)
        .filter_map(|tag| {
            let named: Vec<&Hole> = holes.iter().filter(|hole| hole.tags.iter().any(|t| t == tag)).collect();
            // `{ on }` refuses a named hole it cannot point, so no figure is offered for it.
            if named.iter().any(|hole| matches!(hole.fate, Fate::Thin { .. } | Fate::Open)) {
                return None;
            }
            let named: Vec<&Hole> = named.into_iter().filter(|hole| matches!(hole.fate, Fate::Pointed { .. })).collect();
            let left = if named.len() == pointed.len() { Some(unsupported_mm2) } else { leaves(&named) }?;
            Some(TeardropOn { tag: tag.to_string(), holes: named.len(), unsupported_mm2: left })
        })
        .collect();
    Some(Teardrop {
        holes: pointed.len(),
        unsupported_mm2,
        on,
        more_tags: nearest.len().saturating_sub(TEARDROP_TAGS),
        untagged: pointed.iter().filter(|hole| hole.tags.is_empty()).count(),
    })
}

/// A body cut at `level`: every solid on each side as it would print on its own bed, and the volume the cut lost.
struct Cut {
    lower: Vec<Piece>,
    upper: Vec<Piece>,
    lost_mm3: f64,
}

/// One solid a cut leaves, standing the way the body does: what faces down, what it rests on, its footprint and its extents.
struct Piece {
    solid: Shape,
    unsupported_mm2: f64,
    bed_mm2: f64,
    size_mm: [f64; 3],
}

impl Piece {
    /// On [`TURN_STANDS_ON`] of the footprint its extents across the bed give.
    fn stands(&self) -> bool {
        self.bed_mm2 > 0.0 && self.bed_mm2 >= TURN_STANDS_ON * self.size_mm[0] * self.size_mm[1]
    }
}

fn cut_at(shape: &Shape, frame: [DVec3; 3], (low, high): ((f64, f64), (f64, f64)), (bed, top): (f64, f64), level: f64, threshold_deg: f64) -> Option<Cut> {
    let up = frame[2];
    let lower = BooleanShape::common(shape, &slab(frame, (low, high), bed - SPLIT_BEYOND_MM, level)).shape;
    let upper = BooleanShape::common(shape, &slab(frame, (low, high), level, top + SPLIT_BEYOND_MM)).shape;
    let whole = shape.signed_volume().abs();
    let kept = lower.signed_volume().abs() + upper.signed_volume().abs();
    let pieces = |side: &Shape| -> Vec<Piece> {
        side.solids()
            .into_iter()
            .map(|solid| {
                let mesh = solid.mesh();
                let (unsupported_mm2, bed_mm2, _) = facing_down(&mesh, up, threshold_deg);
                let extent = |axis: DVec3| {
                    let (lo, hi) = mesh.vertices.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p.dot(axis)), hi.max(p.dot(axis))));
                    (hi - lo).max(0.0)
                };
                let size_mm = [extent(frame[0]), extent(frame[1]), extent(up)];
                Piece { solid, unsupported_mm2, bed_mm2, size_mm }
            })
            .collect()
    };
    Some(Cut { lower: pieces(&lower), upper: pieces(&upper), lost_mm3: whole - kept })
}

/// A skin is looked for this near the cut's plane: past it a wall is a wall.
const SPLIT_SKIN_MM: f64 = 1.0;

/// What a cut at `level` leaves thin on one of its pieces: the sharpest edge
/// of its cut face, where that meets another face over less than 60° of
/// material, and the thinnest skin between the cut face and a face lying
/// along it. Both are read the way `measure_wall_thickness` reads the built
/// piece, so the offer names what the check would.
fn thinned(solid: &Shape, up: DVec3, level: f64, spacing: f64) -> (Option<CutThin>, Option<CutThin>) {
    let mut nearest = solid.nearest_boundary();
    let on_plane = |p: DVec3| (p.dot(up) - level).abs() <= BED_TOLERANCE_MM;
    // The piece's face in the cut's plane at `point`, as its outward normal: along `up`, either way.
    let mut cut_face = |nearest: &mut NearestBoundary, face: usize, point: DVec3| {
        on_plane(point).then(|| nearest.project(face, point)).flatten().map(|(_, outward)| outward).filter(|outward| outward.dot(up).abs() >= 1.0 - 1e-9)
    };
    let knife = nearest
        .edge_wedges(spacing)
        .into_iter()
        .filter(|wedge| wedge.angle_deg < crate::perceive::EDGE_MIN_WEDGE_DEG && on_plane(wedge.point))
        .filter(|wedge| cut_face(&mut nearest, wedge.faces.0, wedge.point).is_some() || cut_face(&mut nearest, wedge.faces.1, wedge.point).is_some())
        .min_by(|a, b| a.angle_deg.total_cmp(&b.angle_deg))
        .map(|wedge| CutThin { thickness_mm: 0.0, wedge_deg: Some(wedge.angle_deg), at: wedge.point.to_array() });
    let skin = nearest
        .close_pairs(SPLIT_SKIN_MM)
        .into_iter()
        .filter(|pair| pair.inside && pair.distance > 1e-6 && pair.distance < SPLIT_SKIN_MM)
        .filter_map(|pair| {
            let (a, c) = pair.faces;
            let (pa, pc) = pair.points;
            // The cut face is one of the two, and the material lies between them: each faces away from the other.
            let (at, cut, other, beside) = match cut_face(&mut nearest, a, pa) {
                Some(outward) => (pa, outward, c, pc),
                None => (pc, cut_face(&mut nearest, c, pc)?, a, pa),
            };
            let (_, facing) = nearest.project(other, beside)?;
            ((beside - at).dot(cut) < 0.0 && (at - beside).dot(facing) < 0.0).then_some((pair.distance, at))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(distance, at)| CutThin { thickness_mm: distance, wedge_deg: None, at: at.to_array() });
    (knife, skin)
}

/// A slab square to `up`, from `from` to `to` along it, reaching [`SPLIT_BEYOND_MM`] past `low` and `high` in the bed plane: what a split keeps one side of.
pub(crate) fn slab([u, v, up]: [DVec3; 3], (low, high): ((f64, f64), (f64, f64)), from: f64, to: f64) -> Shape {
    let place = |a: f64, b: f64| u * a + v * b + up * from;
    let corners = [
        place(low.0 - SPLIT_BEYOND_MM, low.1 - SPLIT_BEYOND_MM),
        place(high.0 + SPLIT_BEYOND_MM, low.1 - SPLIT_BEYOND_MM),
        place(high.0 + SPLIT_BEYOND_MM, high.1 + SPLIT_BEYOND_MM),
        place(low.0 - SPLIT_BEYOND_MM, high.1 + SPLIT_BEYOND_MM),
    ];
    let sides: Vec<Edge> = (0..4).map(|k| Edge::segment(corners[k], corners[(k + 1) % 4])).collect();
    outward(Shape::from(Face::from_wire(&Wire::from_edges(sides.iter())).extrude(up * (to - from))))
}

/// What faces down under the threshold angle with `up` up, what lies on the
/// bed, and the footprint the bounds give: the sums [`overhang`] opens with,
/// for an axis or a solid it was not asked about.
fn facing_down(mesh: &Mesh, up: DVec3, threshold_deg: f64) -> (f64, f64, f64) {
    let height = |p: DVec3| p.dot(up);
    let bed = mesh.vertices.iter().map(|v| height(*v)).fold(f64::INFINITY, f64::min);
    let (u, v) = up.any_orthonormal_pair();
    let (lo, hi) = mesh.vertices.iter().fold(([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]), |(lo, hi), p| {
        let at = [p.dot(u), p.dot(v)];
        ([lo[0].min(at[0]), lo[1].min(at[1])], [hi[0].max(at[0]), hi[1].max(at[1])])
    });
    let footprint = (hi[0] - lo[0]).max(0.0) * (hi[1] - lo[1]).max(0.0);
    let (mut unsupported, mut on_bed) = (0.0, 0.0);
    for t in 0..mesh.indices.len() / 3 {
        let [i, j, k] = [mesh.indices[3 * t], mesh.indices[3 * t + 1], mesh.indices[3 * t + 2]];
        let corners = [mesh.vertices[i], mesh.vertices[j], mesh.vertices[k]];
        let cross = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        let area = 0.5 * cross.length();
        if area <= 0.0 {
            continue;
        }
        if corners.iter().all(|p| height(*p) - bed <= BED_TOLERANCE_MM) {
            on_bed += area;
            continue;
        }
        if let Some((outline, _)) = hanging(corners, cross, [mesh.normals[i], mesh.normals[j], mesh.normals[k]], up, threshold_deg) {
            unsupported += area_and_moment(&outline).0;
        }
    }
    (unsupported, on_bed, footprint)
}

/// The axis of the six that leaves the least facing down, when it beats
/// `as_printed` by `TURN_GAIN_MM2` and the body stands on `TURN_STANDS_ON`
/// of its footprint that way up.
fn least_turned(mesh: &Mesh, up: DVec3, threshold_deg: f64, as_printed: f64) -> Option<Turned> {
    [DVec3::X, DVec3::NEG_X, DVec3::Y, DVec3::NEG_Y, DVec3::Z, DVec3::NEG_Z]
        .into_iter()
        .filter(|axis| axis.dot(up) < 1.0 - 1e-9)
        .filter_map(|axis| {
            let (unsupported_mm2, bed_mm2, footprint) = facing_down(mesh, axis, threshold_deg);
            (bed_mm2 >= TURN_STANDS_ON * footprint && bed_mm2 > 0.0).then_some(Turned { up: axis.to_array(), unsupported_mm2, bed_mm2 })
        })
        .filter(|turned| turned.unsupported_mm2 + TURN_GAIN_MM2 <= as_printed)
        .min_by(|a, b| a.unsupported_mm2.total_cmp(&b.unsupported_mm2).then(b.bed_mm2.total_cmp(&a.bed_mm2)))
}

/// Each edge sampled to the support deflection and laid flat on the bed.
fn laid_flat(edges: impl Iterator<Item = Edge>, on_bed: impl Fn(DVec3) -> [f64; 2]) -> Vec<Vec<[f64; 2]>> {
    edges.map(|edge| edge.approximation_within(SUPPORT_DEFLECTION_MM).map(&on_bed).collect()).collect()
}

fn segments(lines: &[Vec<[f64; 2]>]) -> Vec<[[f64; 2]; 2]> {
    lines.iter().flat_map(|line| line.windows(2).map(|w| [w[0], w[1]])).collect()
}

/// A body and its faces, read from every thread that looks at a ceiling.
struct Solid<'a, 'b> {
    body: &'a Body<'b>,
    faces: &'a [Face],
}

// A finished shape is only read here: docs/DEV_GOTCHAS.md, "A sweep reads one shape from every core".
unsafe impl Sync for Solid<'_, '_> {}

impl<'a, 'b> Solid<'a, 'b> {
    fn parts(&self) -> (&'a Body<'b>, &'a [Face]) {
        (self.body, self.faces)
    }
}

/// The ceiling's boundary edges, by their place among its edges, with a wall going down beside them: material
/// just past the edge's middle and just below the ceiling. One probe per
/// B-rep edge, however finely the mesh cut it, classified against one loaded
/// solid.
pub(crate) fn held_edges(solid: &mut SolidProbe, ceiling: &Face, up: DVec3) -> Vec<usize> {
    let flat = |p: DVec3| p - up * p.dot(up);
    let (edges, probes): (Vec<usize>, Vec<DVec3>) = ceiling
        .edges()
        .enumerate()
        .filter_map(|(edge_at, edge)| {
            let (at, derivative) = edge.middle();
            let along = if edge.is_reversed() { -derivative } else { derivative };
            // The face's normal across its direction of travel points into the
            // face, as it does for `SelectableEdge::classify`.
            let away = flat(-ceiling.normal_at(at).cross(along));
            (away.length() > 1e-9).then(|| {
                let probe = at + away.normalize() * PROBE_MM - up * PROBE_BELOW_MM;
                (edge_at, probe)
            })
        })
        .unzip();
    edges
        .into_iter()
        .zip(solid.classify_points(&probes, 1e-4))
        .filter_map(|(edge, state)| (state == PointState::Inside).then_some(edge))
        .collect()
}

/// The material a support prism under every overhanging face would hold:
/// each face extruded down to the bed, fused, the body cut out, clipped to
/// above the bed. One boolean per face plus three; exact.
fn support_volume(shape: &Shape, faces: &[(usize, f64)], up: DVec3, bed: f64) -> f64 {
    let all: Vec<Face> = shape.faces().collect();
    let prisms: Vec<Shape> = faces
        .iter()
        .filter_map(|&(index, top)| {
            let face = all.get(index)?;
            let depth = top - bed;
            (depth > BED_TOLERANCE_MM).then(|| Shape::from(face.extrude(-up * depth)))
        })
        .collect();
    let Some((first, rest)) = prisms.split_first() else { return 0.0 };
    let fused = if rest.is_empty() { first.clone() } else { BooleanShape::fuse_all(first, rest).shape };
    let cut = fused.subtract(shape).shape;
    // Clip to the print volume: nothing below the bed counts.
    let Some((lo, hi)) = cut.bounds_optimal() else { return 0.0 };
    let reach = (hi - lo).length() + 1.0;
    let centre = (lo + hi) * 0.5;
    let bed_centre = centre - up * (centre.dot(up) - bed);
    let slab = AdHocShape::make_box_point_point(
        bed_centre - DVec3::splat(reach),
        bed_centre + DVec3::splat(reach),
    )
    .0
    .translated(up * reach);
    let mut clipped = AdHocShape(cut);
    clipped.intersect(&slab);
    clipped.0.signed_volume().abs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::build_part;
    use parcad_core::brief::OVERHANG_FROM_BED_DEG;
    use parcad_core::graph::Doc;

    /// A tee — a 20 x 20 x 2 plate on a 4 x 4 x 8 post — drawn post down.
    /// As drawn the plate's underside overhangs, 400 - 16 = 384 mm², and the
    /// post's foot is the bed, 16 mm². Declared to print up -z the same body
    /// is a plate on the bed with a post standing on it: nothing overhangs,
    /// and 400 mm² is the bed. The face is reported in the body's
    /// orientation, not the part's.
    #[test]
    fn an_overhang_is_measured_in_the_bodys_own_orientation() {
        let doc = |up: Option<[f64; 3]>| -> Doc {
            let body = match up {
                Some([x, y, z]) => format!(r#"{{"name":"tee","child":3,"printed_up":{{"x":{x},"y":{y},"z":{z}}}}}"#),
                None => r#"{"name":"tee","child":3}"#.to_string(),
            };
            serde_json::from_str(&format!(r#"{{"units":"mm","root":4,"nodes":[
                {{"op":"cuboid","size":{{"x":20,"y":20,"z":2}},"tag":"plate"}},
                {{"op":"translate","child":0,"by":{{"x":0,"y":0,"z":9}}}},
                {{"op":"cuboid","size":{{"x":4,"y":4,"z":8}},"tag":"post"}},
                {{"op":"union","children":[1,5],"blend":0}},
                {{"op":"bodies","bodies":[{body}]}},
                {{"op":"translate","child":2,"by":{{"x":0,"y":0,"z":4}}}}]}}"#))
            .unwrap()
        };
        let measure = |doc: &Doc| {
            let part = build_part(doc).unwrap();
            let body = &part.bodies[0];
            let body = Body::new(Some(&body.name), &body.shape, &part.names[0]);
            let mesh = body.shape.mesh();
            let mut faces = crate::perceive::describe_faces(body.shape);
            for (face, tags) in faces.iter_mut().zip(&body.face_tags) {
                face.tags = tags.clone();
            }
            let up = doc.bodies().unwrap()[0].up();
            let declared = doc.bodies().unwrap()[0].printed_up.is_some();
            overhang(&body, &mesh, &faces, DVec3::new(up.x, up.y, up.z), declared, OVERHANG_FROM_BED_DEG)
        };
        let drawn = measure(&doc(None));
        assert!(!drawn.declared);
        assert!((drawn.unsupported_mm2 - 384.0).abs() < 1e-6, "{}", drawn.unsupported_mm2);
        assert!((drawn.bed_mm2 - 16.0).abs() < 1e-6, "{}", drawn.bed_mm2);
        assert_eq!(drawn.face_count, 1);
        let face = &drawn.faces[0];
        assert_eq!((face.tag.as_deref(), face.exact, face.angle_deg), (Some("plate"), true, 0.0));
        assert!((face.span_mm - 20.0).abs() < 1e-6 && (face.height_mm - 8.0).abs() < 1e-6, "{face:?}");
        // A prism under the plate to the bed, less the post: 400 x 8 - 16 x 8.
        assert!((drawn.support_mm3.unwrap() - (384.0 * 8.0)).abs() < 1e-6, "{:?}", drawn.support_mm3);
        assert!(drawn.bridges.is_empty(), "a plate on one post is held on no side");
        // Post up, the plate is the bed and nothing faces down.
        let least = drawn.least.as_ref().expect("an axis that leaves less");
        assert_eq!((least.up, least.unsupported_mm2), ([0.0, 0.0, -1.0], 0.0));
        assert!((least.bed_mm2 - 400.0).abs() < 1e-6, "{least:?}");

        let flipped = measure(&doc(Some([0.0, 0.0, -1.0])));
        assert!(flipped.declared);
        assert_eq!((flipped.unsupported_mm2, flipped.face_count, flipped.support_mm3), (0.0, 0, None));
        assert!((flipped.bed_mm2 - 400.0).abs() < 1e-6, "{}", flipped.bed_mm2);
        assert!((flipped.footprint_fraction - 1.0).abs() < 1e-6);
        assert_eq!(flipped.least, None, "nothing overhangs, so nothing is to be gained");
    }

    /// A slot's ceiling is held on both sides and is a bridge; a lip on one
    /// wall is not.
    #[test]
    fn a_ceiling_on_two_walls_is_a_bridge_and_a_lip_is_not() {
        let doc: Doc = serde_json::from_str(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":30,"y":20,"z":10},"tag":"block"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cuboid","size":{"x":12,"y":30,"z":6},"tag":"slot"},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":2}},
            {"op":"cuboid","size":{"x":4,"y":20,"z":2},"tag":"lip"},
            {"op":"translate","child":4,"by":{"x":17,"y":0,"z":9}},
            {"op":"union","children":[7,5],"blend":0},
            {"op":"difference","base":1,"tools":[3],"blend":0}]}"#)
        .unwrap();
        let part = build_part(&doc).unwrap();
        let body = Body::new(None, &part.shape, &part.names[0]);
        let mesh = body.shape.mesh();
        let mut faces = crate::perceive::describe_faces(body.shape);
        for (face, tags) in faces.iter_mut().zip(&body.face_tags) {
            face.tags = tags.clone();
        }
        let o = overhang(&body, &mesh, &faces, DVec3::Z, false, OVERHANG_FROM_BED_DEG);
        // The slot's ceiling, 12 x 20 at z 5, and the lip's underside, 4 x 20 at z 8.
        assert!((o.unsupported_mm2 - 320.0).abs() < 1e-6, "{}", o.unsupported_mm2);
        assert_eq!(o.bridges.len(), 1, "{:?}", o.bridges);
        let bridge = &o.bridges[0];
        assert_eq!(bridge.tag.as_deref(), Some("slot"));
        assert!((bridge.span_mm - 12.0).abs() < 1e-6 && (bridge.drop_mm - 5.0).abs() < 1e-6, "{bridge:?}");
        assert_eq!(bridge.sides, 2, "the slot's two walls");
        assert_eq!((bridge.hanging_mm2, bridge.hanging_reach_mm), (0.0, 0.0), "every strand across it lies on both");
        assert_eq!(o.split, None, "a ceiling that bridges whole is not one to cut the body at");
        // Upside down the slot opens upwards and the lip lies on the bed.
        let least = o.least.as_ref().expect("an axis that leaves less");
        assert_eq!((least.up, least.unsupported_mm2), ([0.0, 0.0, -1.0], 0.0));
        assert!((least.bed_mm2 - 680.0).abs() < 1e-6, "{least:?}");
        let lip = o.faces.iter().find(|f| f.tag.as_deref() == Some("lip")).expect("the lip overhangs");
        assert!((lip.area_mm2 - 80.0).abs() < 1e-6 && (lip.height_mm - 8.0).abs() < 1e-6, "{lip:?}");
    }

    /// A plate tilted 40° about x: its underside leans 40° from the bed, so it
    /// is overhang at the default 45° and not at a printer's stated 30°, and
    /// at 30° there is nothing left for a turn to improve on.
    #[test]
    fn an_underside_between_two_angles_is_overhang_at_the_steeper_only() {
        let doc: Doc = serde_json::from_str(r#"{"units":"mm","root":1,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":2},"tag":"plate"},
            {"op":"rotate","child":0,"axis":{"x":1,"y":0,"z":0},"degrees":40}]}"#)
        .unwrap();
        let part = build_part(&doc).unwrap();
        let body = Body::new(None, &part.shape, &part.names[0]);
        let mesh = body.shape.mesh();
        let faces = crate::perceive::describe_faces(body.shape);
        let at = |deg: f64| overhang(&body, &mesh, &faces, DVec3::Z, false, deg);
        let steep = at(OVERHANG_FROM_BED_DEG);
        assert_eq!((steep.threshold_deg, steep.face_count), (45.0, 1), "{:?}", steep.faces);
        assert!((steep.unsupported_mm2 - 400.0).abs() < 1e-6, "{}", steep.unsupported_mm2);
        assert!((steep.faces[0].angle_deg - 40.0).abs() < 1e-9, "{:?}", steep.faces[0]);
        let laxer = at(30.0);
        assert_eq!((laxer.threshold_deg, laxer.face_count, laxer.unsupported_mm2, laxer.least), (30.0, 0, 0.0, None));
        assert_eq!(laxer.bed_mm2, steep.bed_mm2, "the bed does not move with the angle");
    }

    /// A boss on the bed whose foot is bevelled 1 mm out and `rise` up: one cone, leaning atan(rise) from the bed.
    fn bevelled_boss(rise: f64) -> Overhang {
        measure_as_drawn(&format!(r#"{{"units":"mm","root":0,"nodes":[{{"op":"revolve","profile":[[0,0],[14,0],[15,{rise}],[15,6],[0,6]]}}]}}"#))
    }

    /// A 45° chamfer is drawn at the angle to print without support, and it
    /// is the same chamfer round a boss as along a straight edge. Its
    /// triangles are chords that read 44.3° and 45.7° by turns, which used to
    /// report half the cone.
    #[test]
    fn a_cone_on_the_angle_is_no_more_overhang_than_a_plane_on_it() {
        let o = bevelled_boss(1.0);
        assert_eq!((o.face_count, o.unsupported_mm2), (0, 0.0), "{:?}", o.faces);
    }

    #[test]
    fn a_cone_under_the_angle_hangs_whole_at_its_own_lean() {
        let lean = 44.7_f64;
        let o = bevelled_boss(lean.to_radians().tan());
        let cone = std::f64::consts::PI * (14.0 + 15.0) * 1.0_f64.hypot(lean.to_radians().tan());
        assert_eq!(o.face_count, 1, "{:?}", o.faces);
        assert!((o.faces[0].angle_deg - lean).abs() < 1e-5, "{:?}", o.faces[0]);
        assert!((o.unsupported_mm2 / cone - 1.0).abs() < 2e-3, "{} of {cone}", o.unsupported_mm2);
        assert_eq!(bevelled_boss(45.3_f64.to_radians().tan()).face_count, 0, "a cone past the angle");
    }

    /// A bar lying on the bed faces down under 45° over the quarter turn
    /// round its lowest line, and the face is cut there, not at the nearest
    /// row of triangles.
    #[test]
    fn a_round_underside_is_cut_where_it_crosses_the_angle() {
        let o = measure_as_drawn(r#"{"units":"mm","root":1,"nodes":[
            {"op":"cylinder","r":5,"h":20},
            {"op":"rotate","child":0,"axis":{"x":0,"y":1,"z":0},"degrees":90}]}"#);
        let quarter = 5.0 * std::f64::consts::FRAC_PI_2 * 20.0;
        assert_eq!(o.face_count, 1, "{:?}", o.faces);
        assert!((o.unsupported_mm2 / quarter - 1.0).abs() < 2e-3, "{} of {quarter}", o.unsupported_mm2);
        assert!(o.faces[0].angle_deg < 1.0, "{:?}", o.faces[0]);
    }

    fn measure_as_drawn(json: &str) -> Overhang {
        let doc: Doc = serde_json::from_str(json).unwrap();
        let part = build_part(&doc).unwrap();
        let body = Body::new(None, &part.shape, &part.names[0]);
        let mesh = body.shape.mesh();
        let mut faces = crate::perceive::describe_faces(body.shape);
        for (face, tags) in faces.iter_mut().zip(&body.face_tags) {
            face.tags = tags.clone();
        }
        overhang(&body, &mesh, &faces, DVec3::Z, false, OVERHANG_FROM_BED_DEG)
    }

    /// A lip inside a cup's bore hangs from the one wall its root is merged
    /// into. That root is an arc, which the mesh cuts into many pieces whose
    /// ends lie either side of the lip's middle; it is still one wall.
    #[test]
    fn a_lip_on_a_curved_wall_is_not_a_bridge() {
        let o = measure_as_drawn(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cylinder","r":14,"h":14,"tag":"cup"},
            {"op":"cylinder","r":12,"h":15,"tag":"bore"},
            {"op":"translate","child":1,"by":{"x":0,"y":0,"z":1}},
            {"op":"difference","base":0,"tools":[2],"blend":0},
            {"op":"cuboid","size":{"x":2,"y":6,"z":2},"tag":"lip"},
            {"op":"translate","child":4,"by":{"x":11.5,"y":0,"z":6}},
            {"op":"union","children":[3,5],"blend":0}]}"#);
        assert_eq!(o.face_count, 1, "{:?}", o.faces);
        assert_eq!(o.faces[0].tag.as_deref(), Some("lip"));
        assert!(o.bridges.is_empty(), "{:?}", o.bridges);
    }

    /// The ceiling of a hole bored up from below is held all round by the
    /// bore, one closed edge: a bridge as wide as the hole, over the drop to
    /// the bed it opens onto.
    #[test]
    fn a_round_ceiling_held_all_round_is_bridged_across_its_diameter() {
        let o = measure_as_drawn(r#"{"units":"mm","root":4,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":10},"tag":"block"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cylinder","r":4,"h":6,"tag":"hole"},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":2}},
            {"op":"difference","base":1,"tools":[3],"blend":0}]}"#);
        assert_eq!(o.bridges.len(), 1, "{:?}", o.bridges);
        let bridge = &o.bridges[0];
        assert_eq!((bridge.tag.as_deref(), bridge.sides), (Some("hole"), 1), "{bridge:?}");
        assert!((bridge.span_mm - 8.0).abs() <= 2.0 * SUPPORT_DEFLECTION_MM, "{bridge:?}");
        assert!((bridge.drop_mm - 5.0).abs() < 1e-6, "{bridge:?}");
        assert_eq!(bridge.hanging_mm2, 0.0, "{bridge:?}");
    }

    /// The same bore with a Ø4 hole on through its ceiling, a counterbore
    /// printed mouth down: the strands that would cross the hole stop at it.
    /// What hangs is the strip the hole's width less the hole, and the longest
    /// strand is the one that grazes the hole, √12 from the wall.
    #[test]
    fn a_hole_through_a_bridged_ceiling_leaves_strands_hanging() {
        let o = measure_as_drawn(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":10},"tag":"block"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cylinder","r":4,"h":6,"tag":"counterbore"},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":2}},
            {"op":"cylinder","r":2,"h":20,"tag":"hole"},
            {"op":"translate","child":4,"by":{"x":0,"y":0,"z":5}},
            {"op":"difference","base":1,"tools":[3,5],"blend":0}]}"#);
        assert_eq!(o.bridges.len(), 1, "{:?}", o.bridges);
        let bridge = &o.bridges[0];
        assert!((bridge.span_mm - 8.0).abs() <= 2.0 * SUPPORT_DEFLECTION_MM, "{bridge:?}");
        let strip = 2.0 * (2.0 * 12f64.sqrt() + 16.0 * 0.5f64.asin());
        assert!((bridge.hanging_mm2 - (strip - std::f64::consts::PI * 4.0)).abs() < 0.1, "{bridge:?}");
        assert!(bridge.hanging_reach_mm < 12f64.sqrt() + 0.01 && bridge.hanging_reach_mm > 12f64.sqrt() - 0.2, "{bridge:?}");
    }

    /// A pocket 16 wide and 3 deep under a block, open at the block's +y face,
    /// with a slot 2.8 wide cut up through its ceiling from the middle out
    /// through the -x wall. Wall to wall the ceiling bridges 16; the strands
    /// the slot crosses reach 8 mm from the +x wall and end in the air.
    #[test]
    fn a_slot_through_a_pocket_ceiling_leaves_what_it_crosses_hanging() {
        let o = measure_as_drawn(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":30,"y":30,"z":8},"tag":"block"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":4}},
            {"op":"cuboid","size":{"x":16,"y":24,"z":4},"tag":"pocket"},
            {"op":"translate","child":2,"by":{"x":0,"y":6,"z":1}},
            {"op":"cuboid","size":{"x":12,"y":2.8,"z":8},"tag":"slot"},
            {"op":"translate","child":4,"by":{"x":-6,"y":0,"z":5.5}},
            {"op":"difference","base":1,"tools":[3,5],"blend":0}]}"#);
        let bridge = o.bridges.iter().find(|b| b.tags.iter().any(|t| t == "pocket")).expect("the pocket's ceiling bridges");
        assert!((bridge.span_mm - 16.0).abs() < 1e-6 && (bridge.drop_mm - 3.0).abs() < 1e-6, "{bridge:?}");
        assert!((bridge.hanging_mm2 - 22.4).abs() < 0.05 && (bridge.hanging_reach_mm - 8.0).abs() < 1e-6, "{bridge:?}");
        // Cut at the roof, z 3: a U of walls under it and the slotted block over it, on 900 - 12 x 2.8.
        let split = o.split.as_ref().expect("two solids, each on its own bed");
        assert!(split.unsupported_mm2.abs() < 1e-6 && (split.bed_mm2 - 866.4).abs() < 1e-6, "{split:?}");
    }

    /// A cap on a stem: nothing bridges the cap's underside, and cut there the
    /// stem and the cap each print flat. A ledge higher up still faces down.
    #[test]
    fn a_body_cut_at_its_largest_ceiling_keeps_what_hangs_elsewhere() {
        let o = measure_as_drawn(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":10},"tag":"stem"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cuboid","size":{"x":30,"y":30,"z":4},"tag":"cap"},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":12}},
            {"op":"cuboid","size":{"x":6,"y":30,"z":2},"tag":"ledge"},
            {"op":"translate","child":4,"by":{"x":15,"y":0,"z":13}},
            {"op":"union","children":[1,3,5],"blend":0}]}"#);
        // The cap's underside, 900 - 100 at z 10, and what of the ledge stands proud of it, 3 x 30 at z 12.
        assert!((o.unsupported_mm2 - 890.0).abs() < 1e-6, "{}", o.unsupported_mm2);
        let split = o.split.as_ref().expect("a stem and a cap");
        assert!((split.unsupported_mm2 - 90.0).abs() < 1e-6 && (split.bed_mm2 - 900.0).abs() < 1e-6, "{split:?}");
    }

    /// A disc with a pocket underneath, open to the rim, and a post on top.
    /// On its rim it would leave less facing down and rest on nothing; on the
    /// post's end, on a fortieth of its footprint. Neither is a way to turn it.
    #[test]
    fn an_axis_the_body_cannot_stand_on_is_not_a_way_to_turn_it() {
        let o = measure_as_drawn(r#"{"units":"mm","root":7,"nodes":[
            {"op":"cylinder","r":16,"h":6,"tag":"base"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":3}},
            {"op":"cuboid","size":{"x":24,"y":14,"z":3},"tag":"pocket"},
            {"op":"translate","child":2,"by":{"x":4,"y":0,"z":1.5}},
            {"op":"difference","base":1,"tools":[3],"blend":0},
            {"op":"cylinder","r":3,"h":14,"tag":"post"},
            {"op":"translate","child":5,"by":{"x":0,"y":0,"z":13}},
            {"op":"union","children":[4,6],"blend":0}]}"#);
        assert!(o.unsupported_mm2 > 250.0, "{o:?}");
        assert_eq!(o.least, None);
    }

    /// A bar 8 wide laid on two towers 40 apart bridges 40: the gap between
    /// the walls that hold it, not the bar's own width.
    #[test]
    fn a_bar_on_two_towers_bridges_the_gap_between_them() {
        let o = measure_as_drawn(r#"{"units":"mm","root":5,"nodes":[
            {"op":"cuboid","size":{"x":8,"y":8,"z":10},"tag":"tower"},
            {"op":"translate","child":0,"by":{"x":-24,"y":0,"z":5}},
            {"op":"translate","child":0,"by":{"x":24,"y":0,"z":5}},
            {"op":"cuboid","size":{"x":56,"y":8,"z":2},"tag":"bar"},
            {"op":"translate","child":3,"by":{"x":0,"y":0,"z":11}},
            {"op":"union","children":[1,2,4],"blend":0}]}"#);
        assert_eq!(o.bridges.len(), 1, "{:?}", o.bridges);
        let bridge = &o.bridges[0];
        assert_eq!((bridge.tag.as_deref(), bridge.sides), (Some("bar"), 2), "{bridge:?}");
        assert!((bridge.span_mm - 40.0).abs() < 1e-6 && (bridge.drop_mm - 10.0).abs() < 1e-6, "{bridge:?}");
    }

    /// A screw hole through the middle of that bar leaves its middle in the
    /// hole: still inside the ceiling's outline, still a 40 mm bridge.
    #[test]
    fn a_hole_in_the_middle_of_a_bridge_leaves_it_a_bridge() {
        let o = measure_as_drawn(r#"{"units":"mm","root":8,"nodes":[
            {"op":"cuboid","size":{"x":8,"y":8,"z":10},"tag":"tower"},
            {"op":"translate","child":0,"by":{"x":-24,"y":0,"z":5}},
            {"op":"translate","child":0,"by":{"x":24,"y":0,"z":5}},
            {"op":"cuboid","size":{"x":56,"y":8,"z":2},"tag":"bar"},
            {"op":"translate","child":3,"by":{"x":0,"y":0,"z":11}},
            {"op":"union","children":[1,2,4],"blend":0},
            {"op":"cylinder","r":1.6,"h":4},
            {"op":"translate","child":6,"by":{"x":0,"y":0,"z":11}},
            {"op":"difference","base":5,"tools":[7],"blend":0}]}"#);
        assert_eq!(o.bridges.len(), 1, "{:?}", o.bridges);
        let bridge = &o.bridges[0];
        assert_eq!((bridge.tag.as_deref(), bridge.sides), (Some("bar"), 2), "{bridge:?}");
        assert!((bridge.span_mm - 40.0).abs() < 1e-6, "{bridge:?}");
    }

    /// Three posts round a plate's middle hold it on every side, but a line
    /// through the middle that reaches one post leaves between the other two:
    /// nothing bridges it, and the plate's underside stays an overhang.
    #[test]
    fn a_plate_on_three_posts_round_its_middle_is_not_bridged_through_it() {
        let o = measure_as_drawn(r#"{"units":"mm","root":6,"nodes":[
            {"op":"cuboid","size":{"x":4,"y":4,"z":10},"tag":"post"},
            {"op":"translate","child":0,"by":{"x":15,"y":0,"z":5}},
            {"op":"translate","child":0,"by":{"x":-7.5,"y":12.990381,"z":5}},
            {"op":"translate","child":0,"by":{"x":-7.5,"y":-12.990381,"z":5}},
            {"op":"cylinder","r":22,"h":2,"tag":"plate"},
            {"op":"translate","child":4,"by":{"x":0,"y":0,"z":11}},
            {"op":"union","children":[1,2,3,5],"blend":0}]}"#);
        let plate = o.faces.iter().find(|f| f.tag.as_deref() == Some("plate")).expect("the plate overhangs");
        assert_eq!((plate.exact, plate.angle_deg), (true, 0.0), "{plate:?}");
        assert!(o.bridges.is_empty(), "{:?}", o.bridges);
        // Cut under the plate: three posts and the plate, each flat on its own bed, joined again on the posts' ends.
        let split = o.split.as_ref().expect("three posts and a plate");
        assert_eq!((split.under, split.over, split.level_mm, split.unsupported_mm2), (3, 1, 10.0, 0.0), "{split:?}");
        assert!((split.joint_mm2 - 48.0).abs() < 1e-6 && split.smallest_mm == [10.0, 4.0, 4.0], "{split:?}");
    }

    /// Posts round a plate's rim, `count` of them, 4 x 4 x 10, and the plate Ø44 on their ends.
    fn plate_on_posts(count: usize, last: &str) -> String {
        let posts: Vec<String> = (0..count)
            .map(|i| {
                let turn = std::f64::consts::TAU * i as f64 / count as f64;
                format!(r#"{{"op":"translate","child":0,"by":{{"x":{},"y":{},"z":5}}}}"#, 15.0 * turn.cos(), 15.0 * turn.sin())
            })
            .collect();
        let children: Vec<String> = (1..=count + 2).filter(|n| *n != count + 1).map(|n| n.to_string()).collect();
        format!(
            r#"{{"units":"mm","root":{},"nodes":[
            {{"op":"cuboid","size":{{"x":4,"y":4,"z":10}},"tag":"post"}},
            {},
            {{"op":"cylinder","r":22,"h":2,"tag":"plate"}},
            {{"op":"translate","child":{},"by":{{"x":0,"y":0,"z":11}}}},
            {{"op":"union","children":[{}],"blend":0}}{last}]}}"#,
            count + 3 + last.matches(r#""op""#).count(),
            posts.join(",\n"),
            count + 1,
            children.join(",")
        )
    }

    /// Seven posts under a plate are an assembly taken apart, past what a
    /// split is offered for; six are the most it names.
    #[test]
    fn a_split_is_offered_up_to_six_pieces() {
        let six = measure_as_drawn(&plate_on_posts(5, ""));
        assert_eq!(six.split.as_ref().map(|s| (s.under, s.over)), Some((5, 1)), "{:?}", six.split);
        let eight = measure_as_drawn(&plate_on_posts(7, ""));
        assert_eq!(eight.split, None);
    }

    /// Three plates up one stem, the lowest the largest: cut under it, the
    /// two above still face down, more than half of what did. Not offered.
    #[test]
    fn a_split_that_leaves_most_of_the_overhang_is_not_offered() {
        let o = measure_as_drawn(r#"{"units":"mm","root":8,"nodes":[
            {"op":"cuboid","size":{"x":10,"y":10,"z":34},"tag":"stem"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":17}},
            {"op":"cuboid","size":{"x":20,"y":20,"z":2},"tag":"low"},
            {"op":"translate","child":2,"by":{"x":0,"y":0,"z":11}},
            {"op":"cuboid","size":{"x":19,"y":19,"z":2},"tag":"high"},
            {"op":"translate","child":4,"by":{"x":0,"y":0,"z":21}},
            {"op":"translate","child":4,"by":{"x":0,"y":0,"z":31}},
            {"op":"union","children":[1,3,5,6],"blend":0},
            {"op":"translate","child":7,"by":{"x":0,"y":0,"z":0}}]}"#);
        assert!((o.unsupported_mm2 - (300.0 + 2.0 * 261.0)).abs() < 1e-6, "{}", o.unsupported_mm2);
        assert_eq!(o.split, None);
    }

    fn volume_of(json: &str) -> (f64, DVec3) {
        let doc: Doc = serde_json::from_str(json).unwrap();
        let part = build_part(&doc).unwrap();
        part.shape.check_validity(true).unwrap();
        let (low, high) = part.shape.bounds_optimal().expect("a solid has bounds");
        (part.shape.signed_volume(), (low + high) / 2.0)
    }

    fn refusal_of(json: &str) -> String {
        let doc: Doc = serde_json::from_str(json).unwrap();
        build_part(&doc).err().expect("refused").to_string()
    }

    /// The split the check offers for a plate on three posts, built: the
    /// plate over the plane, and under it the posts one at a time, in order
    /// along x and then y.
    #[test]
    fn a_split_side_in_pieces_is_taken_piece_by_piece() {
        let side = |last: &str| volume_of(&plate_on_posts(3, last));
        let plate = std::f64::consts::PI * 22.0 * 22.0 * 2.0;
        let (over, _) = side(r#",{"op":"split_at","child":6,"level":10,"over":true}"#);
        assert!((over - plate).abs() < 1e-6 * plate, "{over}");
        let (under, _) = side(r#",{"op":"split_at","child":6,"level":10}"#);
        assert!((under - 480.0).abs() < 1e-6, "{under}");
        let piece = |index: usize| side(&format!(r#",{{"op":"split_at","child":6,"level":10}},{{"op":"piece","child":7,"index":{index},"of":3}}"#));
        let centres: Vec<DVec3> = (0..3)
            .map(|index| {
                let (volume, centre) = piece(index);
                assert!((volume - 160.0).abs() < 1e-6, "{volume}");
                centre
            })
            .collect();
        assert!(centres[0].x < -7.0 && centres[0].y < -12.0, "{centres:?}");
        assert!(centres[1].x < -7.0 && centres[1].y > 12.0, "{centres:?}");
        assert!((centres[2].x - 15.0).abs() < 1e-6, "{centres:?}");
    }

    /// A cap on a stem whose side leans in at 45° to the cap's underside, with
    /// a pocket in the cap stopping 0.2 mm over the stem. Cut at the underside,
    /// the stem's top meets its leaning side over 45° of material, and the
    /// pocket's floor is 0.2 mm of cap: the offer names both. Posts under a
    /// plate are cut square and leave neither.
    #[test]
    fn a_split_names_the_knife_edge_and_the_skin_its_cut_leaves() {
        let o = measure_as_drawn(r#"{"units":"mm","root":11,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":10,"z":10},"tag":"stem"},
            {"op":"translate","child":0,"by":{"x":0,"y":0,"z":5}},
            {"op":"cuboid","size":{"x":40,"y":40,"z":40},"tag":"lean"},
            {"op":"rotate","child":2,"axis":{"x":0,"y":1,"z":0},"degrees":45},
            {"op":"translate","child":3,"by":{"x":14.142135623730951,"y":0,"z":-14.142135623730951}},
            {"op":"difference","base":1,"tools":[4],"blend":0},
            {"op":"cuboid","size":{"x":30,"y":30,"z":6},"tag":"cap"},
            {"op":"translate","child":6,"by":{"x":0,"y":0,"z":13}},
            {"op":"union","children":[5,7],"blend":0},
            {"op":"cuboid","size":{"x":6,"y":6,"z":5.8},"tag":"pocket"},
            {"op":"translate","child":9,"by":{"x":-5,"y":0,"z":13.1}},
            {"op":"difference","base":8,"tools":[10],"blend":0}]}"#);
        let split = o.split.as_ref().expect("a stem and a cap");
        assert_eq!((split.under, split.over, split.unsupported_mm2), (1, 1, 0.0), "{split:?}");
        let knife = split.knife.as_ref().expect("the stem's top meets its leaning side");
        assert!((knife.wedge_deg.unwrap() - 45.0).abs() < 1e-6 && knife.thickness_mm == 0.0, "{knife:?}");
        assert!((knife.at[0] - 10.0).abs() < 1e-6 && (knife.at[2] - 10.0).abs() < 1e-6, "{knife:?}");
        let skin = split.skin.as_ref().expect("the pocket's floor over the cut");
        assert!((skin.thickness_mm - 0.2).abs() < 1e-6 && (skin.at[2] - 10.0).abs() < 1e-6, "{skin:?}");
        assert!(skin.at[0] >= -8.0 - 1e-6 && skin.at[0] <= -2.0 + 1e-6 && skin.at[1].abs() <= 3.0 + 1e-6, "{skin:?}");

        let square = measure_as_drawn(&plate_on_posts(3, ""));
        let split = square.split.as_ref().expect("three posts and a plate");
        assert_eq!((&split.knife, &split.skin), (&None, &None));
    }

    /// The plane is square to the way the body prints: up +x, a 10 mm cube
    /// about the origin cut at 2 keeps 7 of its 10 under the plane.
    #[test]
    fn a_split_follows_the_way_the_body_prints() {
        let cube = |last: &str| {
            volume_of(&format!(r#"{{"units":"mm","root":1,"nodes":[{{"op":"cuboid","size":{{"x":10,"y":10,"z":10}}}},{last}]}}"#))
        };
        let (under, centre) = cube(r#"{"op":"split_at","child":0,"level":2,"up":{"x":1,"y":0,"z":0}}"#);
        assert!((under - 700.0).abs() < 1e-6 && (centre.x + 1.5).abs() < 1e-6, "{under} {centre}");
        let (over, centre) = cube(r#"{"op":"split_at","child":0,"level":2,"over":true,"up":{"x":1,"y":0,"z":0}}"#);
        assert!((over - 300.0).abs() < 1e-6 && (centre.x - 3.5).abs() < 1e-6, "{over} {centre}");
    }

    #[test]
    fn a_split_that_cannot_be_made_is_refused_naming_what_to_write() {
        let miss = refusal_of(&plate_on_posts(3, r#",{"op":"split_at","child":6,"level":40}"#));
        assert!(miss.contains("runs from 0.000 to 12.000") && miss.contains("the plane misses it"), "{miss}");
        let count = refusal_of(&plate_on_posts(3, r#",{"op":"split_at","child":6,"level":10},{"op":"piece","child":7,"index":0,"of":2}"#));
        assert!(count.contains("asks for 2 pieces, and the shape is in 3: write .pieces(3)"), "{count}");
        let whole =
            refusal_of(&plate_on_posts(3, r#",{"op":"split_at","child":6,"level":10,"over":true},{"op":"piece","child":7,"index":0,"of":2}"#));
        assert!(whole.contains("the shape is in 1: use the shape as it is, without .pieces()"), "{whole}");
    }

    /// A plate on two posts is held by the posts' four sides each, inside
    /// its own outline, and bridges the 30 between their facing sides.
    #[test]
    fn a_plate_on_two_posts_bridges_between_their_facing_sides() {
        let o = measure_as_drawn(r#"{"units":"mm","root":5,"nodes":[
            {"op":"cuboid","size":{"x":4,"y":4,"z":10},"tag":"post"},
            {"op":"translate","child":0,"by":{"x":-17,"y":0,"z":5}},
            {"op":"translate","child":0,"by":{"x":17,"y":0,"z":5}},
            {"op":"cuboid","size":{"x":50,"y":10,"z":2},"tag":"plate"},
            {"op":"translate","child":3,"by":{"x":0,"y":0,"z":11}},
            {"op":"union","children":[1,2,4],"blend":0}]}"#);
        assert_eq!(o.bridges.len(), 1, "{:?}", o.bridges);
        let bridge = &o.bridges[0];
        assert_eq!((bridge.tag.as_deref(), bridge.sides), (Some("plate"), 8), "{bridge:?}");
        assert!((bridge.span_mm - 30.0).abs() < 1e-6 && (bridge.drop_mm - 10.0).abs() < 1e-6, "{bridge:?}");
    }

    /// A shelf 2 deep round half a bore is held by one wall all along its
    /// curve; its middle is out in the bore, off the shelf, so it is a ledge
    /// however much of the circle the wall covers.
    #[test]
    fn a_half_ring_shelf_round_a_bore_is_not_a_bridge() {
        let o = measure_as_drawn(r#"{"units":"mm","root":11,"nodes":[
            {"op":"cylinder","r":16,"h":14,"tag":"cup"},
            {"op":"cylinder","r":12,"h":15,"tag":"bore"},
            {"op":"translate","child":1,"by":{"x":0,"y":0,"z":1}},
            {"op":"difference","base":0,"tools":[2],"blend":0},
            {"op":"cylinder","r":12.5,"h":2},
            {"op":"cylinder","r":10,"h":3},
            {"op":"difference","base":4,"tools":[5],"blend":0},
            {"op":"cuboid","size":{"x":30,"y":15,"z":4}},
            {"op":"translate","child":7,"by":{"x":0,"y":7.5,"z":0}},
            {"op":"intersection","children":[6,8],"blend":0,"tag":"shelf"},
            {"op":"translate","child":9,"by":{"x":0,"y":0,"z":4}},
            {"op":"union","children":[3,10],"blend":0}]}"#);
        let shelf = o.faces.iter().find(|f| f.tag.as_deref() == Some("shelf"));
        let shelf = shelf.unwrap_or_else(|| panic!("the shelf overhangs: {:?}", o.faces));
        assert_eq!((shelf.exact, shelf.angle_deg), (true, 0.0), "{shelf:?}");
        assert!(o.bridges.is_empty(), "{:?}", o.bridges);
    }
}
