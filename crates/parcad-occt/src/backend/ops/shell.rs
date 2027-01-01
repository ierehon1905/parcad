use super::*;
use opencascade::primitives::{BoundaryPoint, Compound, NearestBoundary};
use parcad_core::selectors::FaceTarget;

pub(in crate::backend) fn lower_shell(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    offset: DVec3,
    child: &NodeId,
    thickness: &f64,
    corners: &ShellCorners,
    open: &Option<FaceTarget>,
) -> Result<BuiltShape> {
    if !thickness.is_finite() || *thickness <= 0.0 {
        bail!("node {id} ({label}) shells to {thickness} mm, which is not a wall");
    }
    let solid = build_node(doc, *child, offset)?;
    surfaces::require_solid(doc, id, label, "shells", *child, &solid)?;
    let what = op_phrase(&doc.node(*child)?.op);
    let join = match corners {
        ShellCorners::Round => OffsetJoin::Arc,
        ShellCorners::Sharp => OffsetJoin::Intersection,
    };
    if let Some(open_target) = open {
        return lower_shell_open(doc, node, id, label, &what, solid, *thickness, *corners, join, open_target);
    }
    lower_shell_closed(node, id, label, &what, solid, *thickness, *corners, join)
}

fn lower_shell_closed(
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    what: &str,
    solid: BuiltShape,
    thickness: f64,
    corners: ShellCorners,
    join: OffsetJoin,
) -> Result<BuiltShape> {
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
    // The kernel hands back the inward offset of a boolean result as a
    // bare shell, which a boolean reads as nothing.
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
    let mut nearest = solid.shape.nearest_boundary();
    let hits: Vec<Option<BoundaryPoint>> = samples.iter().map(|p| nearest.nearest_within(*p, reach)).collect();
    let normals: Vec<_> = hits.iter().map(|hit| with_normal(&mut nearest, (*hit)?)).collect();
    let states = states_beside(&solid.shape, &samples, &normals);
    let mut thinnest: Option<(f64, DVec3)> = None;
    let mut beyond: Option<DVec3> = None;
    for ((p, hit), state) in samples.iter().zip(&hits).zip(states) {
        let depth = match state {
            PointState::Inside => hit.map(|b| b.distance),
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
    // Outer faces keep their makers (and tags) through the subtraction;
    // newly created cavity faces have no prior maker, so sealing at `id`
    // attributes them solely to this shell node (and its own tag).
    let makers = FaceMakers::through([&solid.lineage.makers], |face| evolved_face(face, &hollowed));
    let by_source = solid
        .lineage
        .by_source
        .into_iter()
        .filter_map(|(source, edges)| {
            let evolved = evolve_edges(edges, &hollowed);
            (!evolved.is_empty()).then_some((source, evolved))
        })
        .collect();
    let hollow = hollowed.shape;
    // The cavity lies inside the part, so the hollow part holds the
    // difference of the two volumes, to the volume integral's own noise:
    // 2e-6 of the part on a revolved B-spline wall (docs/DEV_GOTCHAS.md,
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
    Ok(BuiltShape {
        shape: hollow,
        lineage: EdgeLineage {
            by_source,
            solids_by_source: BTreeMap::new(),
            makers,
        }
        .unique(),
        features: solid.features,
        collisions: solid.collisions,
        frame: solid.frame,
        anchors: solid.anchors,
        group: None,
    }
    .named(node.tag.as_deref()))
}

#[allow(clippy::too_many_arguments)]
fn lower_shell_open(
    doc: &Doc,
    node: &parcad_core::graph::Node,
    id: NodeId,
    label: &str,
    what: &str,
    solid: BuiltShape,
    thickness: f64,
    corners: ShellCorners,
    join: OffsetJoin,
    open_target: &FaceTarget,
) -> Result<BuiltShape> {
    let Some(input) = solid.shape.single_solid() else {
        let count = solid.shape.solids().len();
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and the \
             part has {count} disconnected solids; shell each solid before combining them"
        );
    };

    let open_faces: Vec<Face> = select_face_target(doc, &input, open_target, &solid.lineage, id, label)?
        .into_iter()
        .map(|f| f.face)
        .collect();
    let removed_ids: HashSet<Identity> = open_faces.iter().map(Face::identity).collect();
    let input_faces = unique_faces(input.faces().collect());
    if removed_ids.len() >= input_faces.len() {
        bail!(
            "node {id} ({label}) opens all {} faces of {what}, leaving nothing behind",
            input_faces.len()
        );
    }

    breadcrumb(&format!(
        "open-shell node {id} ({label}) by {thickness} mm removing {} face(s)",
        open_faces.len()
    ));
    let before = bbox(&input);
    let Some(raw) = input.hollow_joined(-thickness, &open_faces, join) else {
        let corner = match corners {
            ShellCorners::Round => " (or try corners: \"sharp\" at tight inside steps)",
            ShellCorners::Sharp => "",
        };
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with {} open face(s), and \
             the kernel could not build the thick solid. That happens where the part is \
             thinner than twice the wall or a round on it is tighter than the wall{corner}",
            open_faces.len()
        );
    };
    let Some(closed) = raw.closed_solid() else {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with {} open face(s), and \
             the result did not close into a single solid. Thin the wall, or shell the pieces \
             before combining them",
            open_faces.len()
        );
    };
    let hollow = facing_outward(closed, &|| format!("node {id} ({label})'s open shell"))?;
    if let Some(crossing) = self_crossing(&hollow, None) {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and the \
             resulting wall is invalid: {crossing}. Thin the wall, or thicken the part there"
        );
    }

    // An inward open shell cannot grow outward past the input's bounding box.
    let after = bbox(&hollow);
    let growth = [
        before.0.x - after.0.x,
        before.0.y - after.0.y,
        before.0.z - after.0.z,
        after.1.x - before.1.x,
        after.1.y - before.1.y,
        after.1.z - before.1.z,
    ]
    .into_iter()
    .fold(0.0_f64, f64::max);
    if growth > SLIP_TOLERANCE_MM {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and the \
             result expanded outward by {growth:.2} mm instead of hollowing inward"
        );
    }

    let outer_vol = input.signed_volume();
    let left_vol = hollow.signed_volume();
    if !(left_vol > 0.0) || left_vol >= outer_vol - 1e-6 {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and the \
             result holds {left_vol:.3} mm³ against the input's {outer_vol:.3} mm³: the \
             kernel did not remove a cavity"
        );
    }

    // Partition result faces into:
    // - KeptOuter: every sample lies on a non-removed input face with matching outward normal -> preserves FaceRecord lineage.
    // - Rim: every sample lies on a removed input face with matching outward normal -> sealed to this shell node.
    // - InnerCavity: everything else -> measured for wall thickness against kept outer faces, sealed to this shell node.
    let lineage_by_id: HashMap<Identity, &FaceRecord> = solid
        .lineage
        .makers
        .faces
        .iter()
        .map(|rec| (rec.face.identity(), rec))
        .collect();
    let kept_input_faces: Vec<Face> = input_faces
        .iter()
        .filter(|face| !removed_ids.contains(&face.identity()))
        .cloned()
        .collect();
    let kept_outer = Shape::from(Compound::from_shapes(kept_input_faces.iter().cloned().map(Shape::from)));
    let removed_compound = Shape::from(Compound::from_shapes(open_faces.iter().cloned().map(Shape::from)));
    let kept_infos: Vec<Option<opencascade::inspect::SurfaceInfo>> =
        kept_input_faces.iter().map(Face::surface_info).collect();
    let removed_infos: Vec<Option<opencascade::inspect::SurfaceInfo>> =
        open_faces.iter().map(Face::surface_info).collect();
    let kept_map = kept_outer.face_map();
    let mut kept_slots: Vec<Option<(&Face, Option<&FaceRecord>)>> = vec![None; kept_map.len()];
    for face in &kept_input_faces {
        if let Some(idx) = kept_map.index_of(face) {
            kept_slots[idx] = Some((face, lineage_by_id.get(&face.identity()).copied()));
        }
    }
    let removed_map = removed_compound.face_map();
    let mut removed_slots: Vec<Option<&Face>> = vec![None; removed_map.len()];
    for face in &open_faces {
        if let Some(idx) = removed_map.index_of(face) {
            removed_slots[idx] = Some(face);
        }
    }

    let surface_tol = (1e-3_f64).min(thickness * 0.25);
    let mut kept_nearest = kept_outer.nearest_boundary();
    let mut removed_nearest = removed_compound.nearest_boundary();
    let mut kept_records: Vec<FaceRecord> = Vec::new();
    let mut inner_faces: Vec<Face> = Vec::new();

    for res_face in unique_faces(hollow.faces().collect()) {
        if !removed_ids.contains(&res_face.identity()) {
            if let Some((chains, extra_tags)) = lineage_by_id
                .get(&res_face.identity())
                .map(|rec| (rec.chains.clone(), rec.extra_tags.clone()))
            {
                kept_records.push(FaceRecord { face: res_face, chains, extra_tags });
                continue;
            }
        }
        let mut pts = Shape::from(res_face.clone()).face_grid(6);
        if pts.is_empty() {
            pts.push(res_face.center_of_mass());
        }
        let res_info = res_face.surface_info();

        // Analytic fast match against kept outer faces: same oriented surface +
        // at least one sample overlapping `kept_outer`. Avoids boundary-edge
        // projection misses on thin strips or circular rims.
        if let Some(info) = res_info {
            if let Some((idx, _)) = kept_input_faces.iter().enumerate().find(|(i, src)| {
                kept_infos[*i].is_some_and(|si| same_oriented_analytic(info, si, &res_face, src, &pts, surface_tol))
                    && pts.iter().any(|p| kept_nearest.nearest_within(*p, surface_tol).is_some())
            }) {
                if let Some(rec) = lineage_by_id.get(&kept_input_faces[idx].identity()) {
                    kept_records.push(FaceRecord {
                        face: res_face,
                        chains: rec.chains.clone(),
                        extra_tags: rec.extra_tags.clone(),
                    });
                }
                continue;
            }
            if open_faces.iter().enumerate().any(|(i, src)| {
                removed_infos[i].is_some_and(|si| same_oriented_analytic(info, si, &res_face, src, &pts, surface_tol))
                    && pts.iter().any(|p| removed_nearest.nearest_within(*p, surface_tol).is_some())
            }) {
                // Rim face lying on a removed analytic face: sealed solely to this shell node.
                continue;
            }
        }

        // General fallback (B-spline / non-analytic surfaces): every grid point lies on
        // `kept_outer` (or `removed_compound`) with matching outward normal.
        let mut all_on_kept = true;
        let mut best_kept_aligned: Option<(bool, Option<&FaceRecord>)> = None;
        for p in &pts {
            let Some(hit) = kept_nearest.nearest_within(*p, surface_tol) else {
                all_on_kept = false;
                break;
            };
            let Some((src_face, rec)) = kept_slots.get(hit.face).copied().flatten() else {
                continue;
            };
            let n_res = res_face.normal_at(*p).normalize_or_zero();
            let n_in = src_face.normal_at(*p).normalize_or_zero();
            if n_res.length_squared() > 0.25 && n_in.length_squared() > 0.25 && n_res.dot(n_in) >= PARALLEL_TOLERANCE {
                let away_from_rim = removed_nearest.nearest_within(*p, surface_tol).is_none();
                if best_kept_aligned.is_none() || (away_from_rim && !best_kept_aligned.unwrap().0) {
                    best_kept_aligned = Some((away_from_rim, rec));
                }
            }
        }
        if all_on_kept {
            if let Some((_, rec)) = best_kept_aligned {
                if let Some(rec) = rec {
                    kept_records.push(FaceRecord {
                        face: res_face,
                        chains: rec.chains.clone(),
                        extra_tags: rec.extra_tags.clone(),
                    });
                }
                continue;
            }
        }

        let mut all_on_removed = true;
        let mut any_removed_aligned = false;
        for p in &pts {
            let Some(hit) = removed_nearest.nearest_within(*p, surface_tol) else {
                all_on_removed = false;
                break;
            };
            if !any_removed_aligned {
                let n_res = res_face.normal_at(*p).normalize_or_zero();
                if n_res.length_squared() > 0.25 {
                    let hit_aligned = removed_slots
                        .get(hit.face)
                        .copied()
                        .flatten()
                        .is_some_and(|f| {
                            let n_in = f.normal_at(*p).normalize_or_zero();
                            n_in.length_squared() > 0.25 && n_res.dot(n_in) >= PARALLEL_TOLERANCE
                        });
                    any_removed_aligned = hit_aligned
                        || open_faces.iter().any(|f| {
                            let n_in = f.normal_at(*p).normalize_or_zero();
                            n_in.length_squared() > 0.25 && n_res.dot(n_in) >= PARALLEL_TOLERANCE
                        });
                }
            }
        }
        if all_on_removed && any_removed_aligned {
            continue;
        }

        inner_faces.push(res_face);
    }

    if inner_faces.is_empty() {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and no \
             inner cavity faces formed"
        );
    }

    // Measure wall thickness from the inner cavity faces to the kept outer faces
    // (NOT the removed faces, since inner walls run right up to the open rim).
    let inner_compound = Shape::from(Compound::from_shapes(inner_faces.iter().cloned().map(Shape::from)));

    let reach = thickness + 2.0 * SLIP_TOLERANCE_MM;
    let samples = inner_compound.face_grid(8);
    let kept: Vec<Option<BoundaryPoint>> = samples.iter().map(|p| kept_nearest.nearest_within(*p, reach)).collect();
    let removed: Vec<Option<BoundaryPoint>> = samples.iter().map(|p| removed_nearest.nearest_within(*p, reach)).collect();
    let normals: Vec<_> = kept
        .iter()
        .zip(&removed)
        .map(|(kept, removed)| match (*kept, *removed) {
            (Some(k), Some(r)) if r.distance < k.distance => with_normal(&mut removed_nearest, r),
            (Some(k), _) => with_normal(&mut kept_nearest, k),
            (None, removed) => with_normal(&mut removed_nearest, removed?),
        })
        .collect();
    let states = states_beside(&input, &samples, &normals);
    let mut thinnest: Option<(f64, DVec3)> = None;
    let mut beyond: Option<DVec3> = None;

    for (((p, kept), removed), state) in samples.iter().zip(&kept).zip(&removed).zip(states) {
        let on_open_rim =
            matches!(state, PointState::OnBoundary) && removed.is_some_and(|b| b.distance < 1e-3);
        let depth = match state {
            PointState::Inside => kept.map(|b| b.distance),
            PointState::OnBoundary if on_open_rim => kept.map(|b| b.distance),
            _ => Some(0.0),
        };
        match depth {
            Some(d) if thinnest.is_none_or(|(t, _)| d < t) => thinnest = Some((d, *p)),
            None if beyond.is_none() && removed.is_none() => {
                beyond = Some(*p);
            }
            _ => {}
        }
    }
    if let Some((d, at)) = thinnest.filter(|(d, _)| *d < thickness - SLIP_TOLERANCE_MM) {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and the \
             wall measures {d:.3} mm near ({:.1}, {:.1}, {:.1}), thinner than asked. Thin \
             the wall, or thicken the part there",
            at.x,
            at.y,
            at.z
        );
    }
    if let (ShellCorners::Round, Some(at)) = (corners, beyond) {
        bail!(
            "node {id} ({label}) shells {what} by {thickness} mm with open faces, and the \
             inner wall lies more than {reach:.2} mm inside the part near ({:.1}, {:.1}, {:.1}), \
             where the wall is {thickness} mm. Shell the pieces before combining them",
            at.x,
            at.y,
            at.z
        );
    }

    let hollow_edges = kernel_edges(&hollow);
    let live_edges: HashSet<Identity> = hollow_edges.iter().map(Edge::identity).collect();
    let by_source = solid
        .lineage
        .by_source
        .into_iter()
        .filter_map(|(source, edges)| {
            let kept: Vec<Edge> = edges
                .into_iter()
                .filter(|e| live_edges.contains(&e.identity()))
                .collect();
            (!kept.is_empty()).then_some((source, kept))
        })
        .collect();
    let makers = FaceMakers::from_records(kept_records);

    Ok(BuiltShape {
        shape: hollow,
        lineage: EdgeLineage {
            by_source,
            solids_by_source: BTreeMap::new(),
            makers,
        }
        .unique(),
        features: solid.features,
        collisions: solid.collisions,
        frame: solid.frame,
        anchors: solid.anchors,
        group: None,
    }
    .named(node.tag.as_deref()))
}

/// [`Shape::classify_points`] for points whose nearest boundary point is known,
/// as `nearest`, with the outward normal there. The segment between the two
/// crosses no other face, so the side it leaves that one on is the answer; only
/// a point that settles nothing is asked of the kernel, which can take a
/// millisecond over one.
fn states_beside(solid: &Shape, points: &[DVec3], nearest: &[Option<(BoundaryPoint, DVec3)>]) -> Vec<PointState> {
    let read: Vec<Option<PointState>> =
        points.iter().zip(nearest).map(|(p, hit)| hit.and_then(|(at, normal)| side_of(*p, at, normal))).collect();
    let unsettled: Vec<DVec3> =
        points.iter().zip(&read).filter(|(_, state)| state.is_none()).map(|(p, _)| *p).collect();
    let mut asked = solid.classify_points(&unsettled, POINT_TOLERANCE_MM).into_iter();
    read.into_iter().map(|state| state.or_else(|| asked.next()).unwrap_or(PointState::Unknown)).collect()
}

/// `hit`, with the outward normal of its face there.
fn with_normal(faces: &mut NearestBoundary, hit: BoundaryPoint) -> Option<(BoundaryPoint, DVec3)> {
    faces.project(hit.face, hit.point).map(|(_, normal)| (hit, normal))
}

/// How near the boundary a point counts as on it.
const POINT_TOLERANCE_MM: f64 = 1e-7;

/// Which side of the boundary `p` is on, from the boundary point nearest it
/// and the outward normal there. `None` beside an edge, where `p` lies between
/// the normals of two faces, and too near the boundary to have a direction.
fn side_of(p: DVec3, nearest: BoundaryPoint, normal: DVec3) -> Option<PointState> {
    if nearest.distance <= POINT_TOLERANCE_MM {
        return Some(PointState::OnBoundary);
    }
    if nearest.distance < 100.0 * POINT_TOLERANCE_MM {
        return None;
    }
    let along = (p - nearest.point).normalize_or_zero().dot(normal);
    match along {
        _ if along > 1.0 - 1e-6 => Some(PointState::Outside),
        _ if along < 1e-6 - 1.0 => Some(PointState::Inside),
        _ => None,
    }
}

/// Whether two analytic faces lie on the exact same oriented geometric surface
/// (plane, cylinder, cone, sphere, or torus) within `tol`.
fn same_oriented_analytic(
    a: opencascade::inspect::SurfaceInfo,
    b: opencascade::inspect::SurfaceInfo,
    face_a: &Face,
    face_b: &Face,
    pts_a: &[DVec3],
    tol: f64,
) -> bool {
    use opencascade::inspect::SurfaceType;
    if a.kind != b.kind {
        return false;
    }
    let normals_match = || {
        pts_a.iter().any(|p| {
            let na = face_a.normal_at(*p).normalize_or_zero();
            let nb = face_b.normal_at(*p).normalize_or_zero();
            na.length_squared() > 0.25 && nb.length_squared() > 0.25 && na.dot(nb) >= PARALLEL_TOLERANCE
        })
    };
    let same_axis = |oa: DVec3, aa: DVec3, ob: DVec3, ab: DVec3| {
        aa.dot(ab).abs() >= PARALLEL_TOLERANCE && (oa - ob).cross(ab).length() <= tol
    };
    match a.kind {
        SurfaceType::Plane => {
            let (Some(na), Some(nb), Some(oa), Some(ob)) = (a.normal, b.normal, a.origin, b.origin) else {
                return false;
            };
            na.dot(nb) >= PARALLEL_TOLERANCE && (oa - ob).dot(nb).abs() <= tol
        }
        SurfaceType::Cylinder => {
            let (Some(oa), Some(ob), Some(aa), Some(ab), Some(ra), Some(rb)) =
                (a.origin, b.origin, a.axis, b.axis, a.radius, b.radius)
            else {
                return false;
            };
            (ra - rb).abs() <= tol && same_axis(oa, aa, ob, ab) && normals_match()
        }
        SurfaceType::Cone => {
            let (Some(oa), Some(ob), Some(aa), Some(ab), Some(ra), Some(rb), Some(sa), Some(sb)) =
                (a.origin, b.origin, a.axis, b.axis, a.radius, b.radius, a.semi_angle, b.semi_angle)
            else {
                return false;
            };
            if (sa - sb).abs() > 1e-4 || !same_axis(oa, aa, ob, ab) {
                return false;
            }
            let along = (oa - ob).dot(ab);
            let r_at_oa = rb + along * sb.tan();
            (ra - r_at_oa).abs() <= tol && normals_match()
        }
        SurfaceType::Sphere => {
            let (Some(oa), Some(ob), Some(ra), Some(rb)) = (a.origin, b.origin, a.radius, b.radius) else {
                return false;
            };
            (ra - rb).abs() <= tol && oa.distance(ob) <= tol && normals_match()
        }
        SurfaceType::Torus => {
            let (Some(oa), Some(ob), Some(aa), Some(ab), Some(ra), Some(rb), Some(ma), Some(mb)) = (
                a.origin,
                b.origin,
                a.axis,
                b.axis,
                a.radius,
                b.radius,
                a.minor_radius,
                b.minor_radius,
            ) else {
                return false;
            };
            (ra - rb).abs() <= tol
                && (ma - mb).abs() <= tol
                && oa.distance(ob) <= tol
                && aa.dot(ab).abs() >= PARALLEL_TOLERANCE
                && normals_match()
        }
        SurfaceType::BSpline | SurfaceType::Other => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::dvec3;

    /// A cube with a round boss: flat, round, convex and concave, and edges
    /// where a point lies between the normals of two faces.
    #[test]
    fn a_side_read_from_the_nearest_face_is_the_one_the_kernel_reads() {
        let doc: Doc = serde_json::from_value(serde_json::json!({"units":"mm","root":3,"nodes":[
            {"op":"cuboid","size":{"x":20,"y":20,"z":10}},
            {"op":"cylinder","r":5,"h":12},
            {"op":"translate","child":1,"by":{"x":0,"y":0,"z":8}},
            {"op":"union","children":[0,2],"blend":0}
        ]}))
        .unwrap();
        let solid = build_node(&doc, doc.root, DVec3::ZERO).unwrap().shape;
        let steps = |low: i32, high: i32| (low..=high).map(|i| f64::from(i) * 1.7);
        let mut points: Vec<DVec3> =
            steps(-7, 7).flat_map(|x| steps(-7, 7).flat_map(move |y| steps(-4, 9).map(move |z| dvec3(x, y, z)))).collect();
        points.extend([dvec3(10.0, 0.0, 0.0), dvec3(3.0, 4.0, 9.0), dvec3(10.0, 10.0, 5.0), dvec3(10.0 + 1e-6, 0.0, 0.0)]);
        let mut faces = solid.nearest_boundary();
        let nearest: Vec<_> = points.iter().map(|p| faces.nearest_within(*p, 100.0).and_then(|hit| with_normal(&mut faces, hit))).collect();
        assert!(nearest.iter().filter(|hit| hit.is_some()).count() * 2 > points.len());
        let read = states_beside(&solid, &points, &nearest);
        assert_eq!(read, solid.classify_points(&points, POINT_TOLERANCE_MM));
        for state in [PointState::Inside, PointState::Outside, PointState::OnBoundary] {
            assert!(read.contains(&state), "{state:?} was never the answer");
        }
    }
}
