use super::*;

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

pub(in crate::backend) fn unified(mut shape: Shape) -> Shape {
    shape.clean();
    shape
}

/// `unified`, with every name followed through the merge. The faces a fuse
/// leaves coplanar are merged here, after the boolean whose history the
/// lineage already read, and a tag on one of them used to end at this line.
/// `made_from` is what the boolean that made `shape` was given: only what differs
/// from those is looked at, a blend put on since included.
pub(in crate::backend) fn unified_tracked(shape: Shape, lineage: EdgeLineage, made_from: &[Shape]) -> (Shape, EdgeLineage) {
    let unification = shape.into_unified(made_from);
    let lineage = lineage.through_unify(&unification);
    (unification.shape, lineage)
}

/// Run OpenCASCADE's healing pass over a blend result, under
/// `PARCAD_HEAL=<max_tolerance_mm>`.
///
/// A diagnostic, not a feature. Healing is allowed to move geometry, so whether
/// it is acceptable here is a question about the measured volume afterwards, not
/// about whether the validity check goes green.
pub(in crate::backend) fn heal_probe(shape: &mut Shape, what: &str) {
    let Ok(raw) = std::env::var("PARCAD_HEAL") else {
        return;
    };
    let Ok(max_tol) = raw.parse::<f64>() else {
        return;
    };
    note(&format!("healing {what} with max tolerance {max_tol} mm"));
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
pub(in crate::backend) fn validity_probe(what: &str, shape: &Shape) {
    let Ok(mode) = std::env::var("PARCAD_CHECK_VALIDITY") else {
        return;
    };
    if mode == "0" {
        return;
    }
    match shape.check_validity(mode == "exact") {
        Ok(()) => note(&format!("valid: {what}")),
        Err(report) => {
            let faults: Vec<&str> = report.lines().collect();
            note(&format!("INVALID: {what} — {} faults", faults.len()));
            for line in faults.iter().take(40) {
                note(&format!("  {line}"));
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
pub(in crate::backend) fn self_crossing(shape: &Shape, since: Option<&Shape>) -> Option<String> {
    let started = std::time::Instant::now();
    let found = match since {
        None => shape.self_interference(0.0, 1),
        Some(before) => shape.self_interference_since(before, 0.0, 1),
    };
    note(&format!(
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
pub(in crate::backend) fn facing_outward(shape: Shape, what: &dyn Fn() -> String) -> Result<Shape> {
    let faults = shape.orientation_faults();
    if faults.is_empty() {
        return Ok(shape);
    }
    note(&format!("{} came back inside out: {}; turning it", what(), faults.join("; ")));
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

/// The node that made `fails` true of the shape at `from`, and its label: each child it is also true of is followed
/// down, to one whose own children are all sound. For a part already refused; the installed cache answers for most.
/// None where `late` says so before it is found: a node half way down would be blamed for its child's work.
pub fn node_that_broke(doc: &Doc, from: NodeId, fails: impl Fn(&Shape) -> bool, late: impl Fn() -> bool) -> Option<(NodeId, String)> {
    let failing = |id: NodeId, offset: DVec3| -> Option<bool> {
        if late() {
            return None;
        }
        let built = build_node(doc, id, offset);
        breadcrumb(&format!("finding the operation that made it, at node {id}"));
        Some(built.is_ok_and(|built| fails(&built.shape)))
    };
    let (mut at, mut offset) = (from, DVec3::ZERO);
    if !failing(at, offset)? {
        return None;
    }
    'down: loop {
        let under = offset_under(&doc.nodes[at].op, offset);
        for child in doc.geometry_children_of(at).ok()? {
            if failing(child, under)? {
                (at, offset) = (child, under);
                continue 'down;
            }
        }
        return Some((at, doc.nodes[at].tag.as_deref().unwrap_or("untagged").to_owned()));
    }
}

/// Whether an edge of the solid has more than two faces round it: every mesh of it then touches itself there, however fine.
pub fn shares_an_edge(shape: &Shape) -> bool {
    shape.census().is_ok_and(|census| census.multiple_edges > 0)
}

/// Where a node at `offset` asks for its children, so the search finds them in the cache: a miss is only built again.
fn offset_under(op: &Op, offset: DVec3) -> DVec3 {
    match op {
        Op::Translate { by, .. } => offset + v(*by),
        Op::Rotate { .. } | Op::Mirror { .. } | Op::Scale { .. } | Op::Place { .. } => DVec3::ZERO,
        _ => offset,
    }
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
pub(in crate::backend) fn check_blend(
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
pub(in crate::backend) fn attempt_treatment(
    base: &Shape,
    edges: &[Edge],
    size: f64,
    kind: Treat,
    before: (DVec3, DVec3),
) -> Result<Shape, String> {
    let mut candidate = base.clone();
    let mut treatment = match kind {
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
    if let Treat::Fillet(BlendContinuity::Curvature { .. }) = kind {
        measured_smooth(&mut treatment, size)?;
    }
    Ok(candidate)
}

/// What a built `smooth()` has to measure to be one: tangent and
/// curvature-continuous along every rail, and every edge of its blends on the
/// faces it bounds. The `Err` finishes a sentence and names the fix.
pub(in crate::backend) fn measured_smooth(treatment: &mut Treatment, radius: f64) -> Result<JoinContinuity, String> {
    let join = treatment.join_continuity();
    let gap = treatment.widest_edge_gap();
    note(&format!(
        "smooth by {radius} mm: {} rail(s), {:.2e}° between normals, curvature step {:.2e}/mm, edges within {gap:.1e} mm of their faces",
        join.rails, join.angle_deg, join.curvature_jump_per_mm
    ));
    if join.rails == 0 {
        return Err("the kernel's history names no edge where a blend meets the face it was \
             rolled on, so whether it is curvature-continuous cannot be measured. This is a \
             kernel defect; fillet() these edges, and please report the script."
            .into());
    }
    if join.angle_deg > SMOOTH_TANGENT_TOLERANCE_DEG {
        return Err(format!(
            "the blend built is not even tangent to the faces it joins: their normals differ by \
             {:.3}° at worst along its {} rail(s). Reduce the radius, or select fewer edges.",
            join.angle_deg, join.rails
        ));
    }
    let allowed = SMOOTH_CURVATURE_TOLERANCE / radius;
    if join.curvature_jump_per_mm > allowed {
        return Err(format!(
            "the blend built is not curvature-continuous: its curvature steps by {:.3e}/mm where \
             it meets the part, {:.1}% of the 1/R = {:.4}/mm a fillet would step by, measured \
             along {} rail(s). A smooth() is held to {allowed:.0e}/mm here. Reduce the radius, or \
             fillet() these edges.",
            join.curvature_jump_per_mm,
            100.0 * join.curvature_jump_per_mm * radius,
            1.0 / radius,
            join.rails
        ));
    }
    if gap > SMOOTH_EDGE_GAP_MM {
        return Err(format!(
            "the blend does not meet the face at the end of its edge: one of its edges lies \
             {gap:.3} mm off. The cause known is an end face that leans along a short edge. Smooth \
             these edges while the body is still longer and cut the leaning face after, or reduce \
             the radius."
        ));
    }
    Ok(join)
}

/// What a bounded search below a failed treatment size measured.
pub(in crate::backend) struct ProbedRepair {
    /// The largest size that actually built and passed [`attempt_treatment`]'s
    /// checks. Never interpolated: this exact value was constructed.
    pub(in crate::backend) built: Option<f64>,
    /// The smallest size measured to fail — the failed request, or a probe.
    pub(in crate::backend) ceiling: f64,
    /// How far down the probes reached.
    pub(in crate::backend) floor: f64,
    pub(in crate::backend) tried: usize,
}

/// Bisect below a failed fillet or chamfer size for the largest one that
/// builds, so the refusal can name a value instead of leaving the caller to
/// rediscover it by whole evaluations. Runs only on the failure path, which
/// has already cost more than these probes will; five probes bound it, and the
/// worker's deadline still covers a probe that spins. The breadcrumb carries
/// the original failure so a probe that dies keeps it named.
/// Which edge treatment a probe rebuilds: the one that failed.
#[derive(Clone, Copy)]
pub(in crate::backend) enum Treat<'a> {
    Fillet(BlendContinuity),
    Chamfer,
    /// A chamfer with unequal legs, on the sides its distance was resolved to.
    Unequal(&'a ChamferSides, UnequalLegs),
}

pub(in crate::backend) fn probe_below(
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
                note(&format!("{stage}: {size} mm refused: {why}"));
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
pub(in crate::backend) fn repair_sentence(probe: &ProbedRepair, place: &str, noun: &str, write: &str) -> String {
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
pub(in crate::backend) fn seam_observation(reason: &str, seam: &[Edge]) -> String {
    if reason.contains("no suitable edges") {
        return " The solids meet face-on along this seam, which leaves no corner for a \
                 fillet to roll along — overlap them by a few millimetres instead of \
                 letting them touch exactly, or drop the blend and treat selected edges. \
                 See docs/GOTCHAS.md."
            .into();
    }
    let mut incident: BTreeMap<[i64; 3], (usize, DVec3)> = BTreeMap::new();
    for edge in unique_edges(seam.to_vec()) {
        let Some(info) = edge.curve_info() else {
            continue;
        };
        let (start, end) = (info.start, info.end);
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
pub(in crate::backend) enum SeamOf {
    Union,
    Cut,
}

/// The seam's closed loops, each as the bounding box of its sampled points.
///
/// Edges are joined into loops by shared endpoints; a closed edge such as a
/// full circle is a loop of its own. The explorer can hand the same edge over
/// twice, and the endpoint join folds the copy into its loop.
pub(in crate::backend) fn seam_loops(seam: &[Edge]) -> Vec<(DVec3, DVec3)> {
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
pub(in crate::backend) fn through_observation(seam: &[Edge]) -> String {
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
pub(in crate::backend) fn blend_seam(
    doc: &Doc,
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
    let lineage = lineage.through_treatment(doc, joined, &mut treatment, &built, None);
    Ok((built, lineage))
}

