use super::*;

/// Build one node, or take it from the installed cache when the same subtree
/// at the same offset was built before.
pub(in crate::backend) fn build_node(doc: &Doc, id: NodeId, offset: DVec3) -> Result<BuiltShape> {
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
                note(&format!("node {id}: a chain in its cached build leaves the subtree, so it is built again"));
                return None;
            };
            built.features = features;
            built.lineage.makers = makers;
            if let Some(ref mut members) = built.group {
                for (_, member) in members.iter_mut() {
                    let Some((mf, mm)) = member
                        .features
                        .renumbered(&mut renumbering)
                        .zip(member.lineage.makers.renumbered(&mut renumbering))
                    else {
                        note(&format!("node {id}: a group member chain in its cached build leaves the subtree, so it is built again"));
                        return None;
                    };
                    member.features = mf;
                    member.lineage.makers = mm;
                }
            }
        }
        record(entry.measured);
        touch(&mut reuse.cache, &key);
        if let Some(frame) = reuse.under.last_mut() {
            frame.push(key.clone());
        }
        Some(built)
    });
    if let Some(built) = hit {
        note(&format!("node {id} reused from the last build"));
        return Ok(built);
    }
    super::ahead::still_wanted()?;
    if let Some(refusal) = REUSE.with(|slot| slot.borrow_mut().as_mut().and_then(|reuse| reuse.cache.refused.remove(&key))) {
        return Err(refusal);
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
            if let Some(built) = built.as_ref().ok().filter(|_| !reuse.excused_from_outside(&ids)) {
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
pub(in crate::backend) const MISS_GAP_MM: f64 = 1e-6;

/// How much further apart than [`MISS_GAP_MM`] two enclosing boxes must be to
/// settle that the tight ones are: `BoxOptimal` grows each face's box by
/// `Precision::Confusion()`, 1e-7 mm.
pub(in crate::backend) const ENCLOSING_SLACK_MM: f64 = 1e-5;

pub(in crate::backend) fn boxes_apart(a: Option<(DVec3, DVec3)>, b: Option<(DVec3, DVec3)>, gap: f64) -> bool {
    match (a, b) {
        (Some((a0, a1)), Some((b0, b1))) => a1.cmplt(b0 - gap).any() || b1.cmplt(a0 - gap).any(),
        _ => false,
    }
}

/// Where a shape reaches, for asking whether two are clear of each other. The
/// tight box of a spline surface is an optimisation over it — 5 s of a 14 s
/// build went there — so the enclosing box answers when it can and the tight
/// one is computed only for a pair it leaves open, once.
/// docs/DEV_GOTCHAS.md, "`BRepBndLib::Add` does not enclose the shape".
pub(in crate::backend) struct Reach {
    pub(in crate::backend) shape: Shape,
    pub(in crate::backend) enclosing: Option<(DVec3, DVec3)>,
    pub(in crate::backend) tight: std::cell::OnceCell<Option<(DVec3, DVec3)>>,
}

impl Reach {
    pub(in crate::backend) fn of(shape: &Shape) -> Self {
        Self { shape: shape.clone(), enclosing: shape.bounds_enclosing(), tight: std::cell::OnceCell::new() }
    }

    pub(in crate::backend) fn tight(&self) -> Option<(DVec3, DVec3)> {
        *self.tight.get_or_init(|| self.shape.bounds_optimal())
    }

    /// Whether the tight boxes are more than [`MISS_GAP_MM`] apart; a shape
    /// with no extent is clear of nothing.
    pub(in crate::backend) fn clear_of(&self, other: &Reach) -> bool {
        self.apart_from(other) || boxes_apart(self.tight(), other.tight(), MISS_GAP_MM)
    }

    /// Whether the enclosing boxes alone put the two apart: no point of one
    /// is within [`MISS_GAP_MM`] of the other.
    pub(in crate::backend) fn apart_from(&self, other: &Reach) -> bool {
        boxes_apart(self.enclosing, other.enclosing, MISS_GAP_MM + ENCLOSING_SLACK_MM)
    }
}

/// A union or cut of `base` with every one of `tools`, before unification.
pub(in crate::backend) struct Combined {
    pub(in crate::backend) shape: Shape,
    /// What the last boolean was given, for [`unified_tracked`].
    pub(in crate::backend) inputs: Vec<Shape>,
    pub(in crate::backend) lineage: EdgeLineage,
    pub(in crate::backend) features: TreatmentFeatures,
    pub(in crate::backend) collisions: Vec<Collision>,
    /// Every edge the booleans created that is still on the result.
    pub(in crate::backend) seam: Vec<Edge>,
    pub(in crate::backend) tools: Vec<CombinedTool>,
    /// Every distinct error and warning the kernel raised along the way.
    pub(in crate::backend) alerts: Vec<String>,
}

pub(in crate::backend) struct CombinedTool {
    pub(in crate::backend) shape: Shape,
    pub(in crate::backend) reach: Reach,
    /// No face of this tool is on the result of the boolean it went into.
    pub(in crate::backend) vanished: bool,
}

/// Apply every tool, so that nothing about the result depends on the order
/// they were listed in; see docs/GOTCHAS.md, "A multi-tool cut is one cut".
///
/// Tools whose boxes are clear of each other go into one OCCT boolean, which
/// is many times faster than one boolean per tool. Tools that overlap go into
/// successive booleans: OCCT intersects the tools of one boolean with each
/// other too, and forty slots crossing at a centre took 70–140 s that way
/// against 2 s one at a time.
pub(in crate::backend) fn boolean_in_layers(base: BuiltShape, tools: Vec<BuiltShape>, cut: bool, tag: Option<&str>) -> Combined {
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
    let mut inputs: Vec<Shape> = Vec::new();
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
            let unification = shape.into_unified(&inputs);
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
        inputs = result.inputs;
        shape = result.shape;
    }
    Combined {
        shape,
        inputs,
        lineage,
        features,
        collisions,
        seam,
        tools: tools_out,
        alerts,
    }
}

/// Points a side each input face is sampled at to check a union kept it.
pub(in crate::backend) const KEPT_GRID: usize = 2;

/// How far outside a union's result a point of an input may read before the
/// input counts as lost: well above the kernel's tolerances, far below a solid.
pub(in crate::backend) const KEPT_TOLERANCE_MM: f64 = 1e-3;

/// Refuse a union whose result leaves out an input; see docs/GOTCHAS.md, "A union that drops solids".
pub(in crate::backend) fn require_inputs_kept(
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
    // A point of an input that is on a face of the result is within the
    // tolerance of it, whatever a classifier says: only the rest are classified.
    let mut points: Vec<DVec3> = Vec::new();
    let mut ends: Vec<usize> = Vec::with_capacity(inputs.len());
    let kept = result.hold_faces();
    for input in inputs {
        points.extend(kept.grid_off(input, KEPT_GRID));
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
            // Its ray can lie inside the B-spline face a point is on; docs/DEV_GOTCHAS.md, "A point on a B-spline wall".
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
        return require_pieces_apart(id, label, children.len(), result);
    };
    let sampled: usize = inputs.iter().map(|input| input.face_grid(KEPT_GRID).len()).sum();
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

/// Points a side each face of a piece is sampled at to find one piece inside another.
const APART_GRID: usize = 12;

/// Points that must read inside before two pieces count as overlapping: a classifier's ray can be wrong about one.
const APART_POINTS: usize = 3;

/// Refuse a union whose separate solids share material; see docs/GOTCHAS.md, "A union that leaves two pieces inside each other".
fn require_pieces_apart(id: NodeId, label: &str, inputs: usize, result: &Shape) -> Result<()> {
    let pieces: Vec<(Shape, DVec3, DVec3)> = result
        .solids()
        .into_iter()
        .filter_map(|solid| solid.bounds_enclosing().map(|(low, high)| (solid, low, high)))
        .collect();
    if pieces.len() < 2 {
        return Ok(());
    }
    let margin = DVec3::splat(KEPT_TOLERANCE_MM);
    let reach_into = |a: usize, b: usize| {
        let ((_, low, high), (_, other_low, other_high)) = (&pieces[a], &pieces[b]);
        a != b && (low.max(*other_low) + margin).cmplt(high.min(*other_high) - margin).all()
    };
    // Sampled once a piece, and only a piece whose box another's reaches into.
    let grids: Vec<Vec<DVec3>> = (0..pieces.len())
        .map(|a| if (0..pieces.len()).any(|b| reach_into(a, b)) { pieces[a].0.face_grid(APART_GRID) } else { Vec::new() })
        .collect();
    for (b, (holder, low, high)) in pieces.iter().enumerate() {
        let mut near: Vec<(usize, DVec3)> = Vec::new();
        for (a, grid) in grids.iter().enumerate().filter(|&(a, _)| reach_into(a, b)) {
            let within = grid.iter().filter(|p| p.cmpgt(*low + margin).all() && p.cmplt(*high - margin).all());
            near.extend(within.map(|p| (a, *p)));
        }
        if near.is_empty() {
            continue;
        }
        // One classifier for every piece near this one: loading the solid is most of the cost.
        let points: Vec<DVec3> = near.iter().map(|(_, p)| *p).collect();
        let states = holder.classify_points(&points, KEPT_TOLERANCE_MM);
        let mut inside: Vec<Vec<DVec3>> = vec![Vec::new(); pieces.len()];
        for ((a, p), state) in near.into_iter().zip(states) {
            let clear_of_faces = || {
                holder.faces().all(|face| {
                    Shape::from(face).distance_to_point(p).is_some_and(|(gap, _)| gap > KEPT_TOLERANCE_MM)
                })
            };
            if state == PointState::Inside && inside[a].len() < APART_POINTS && clear_of_faces() {
                inside[a].push(p);
            }
        }
        if let Some(at) = inside.iter().find(|held| held.len() >= APART_POINTS).map(|held| held[APART_POINTS / 2]) {
            bail!(
                "node {id} ({label}) unions {inputs} inputs, and OpenCASCADE left two of them as \
                 separate solids that run through each other, both holding the point \
                 [{:.3}, {:.3}, {:.3}], so the volume would count that material twice. It leaves \
                 them uncut where their surfaces touch along the line they cross on. Turn one of \
                 the two by a degree, make it a few percent larger, or stop them short of each \
                 other inside a third body",
                at.x,
                at.y,
                at.z
            );
        }
    }
    Ok(())
}

/// "node 3 (bore)", "node 3 (bore) and node 4 (untagged)": each in the form
/// the host's error locator adds a script line to.
pub(in crate::backend) fn nodes_phrase(doc: &Doc, ids: &[NodeId]) -> String {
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
/// alone does not say; see docs/DEV_GOTCHAS.md, "A shape inside another is zero
/// apart only where the holder is a bare solid".
pub(in crate::backend) fn clear_of_material(tool: &Shape, material: &Shape) -> bool {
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
pub(in crate::backend) fn cut_node(
    doc: &Doc,
    id: NodeId,
    label: &str,
    tag: Option<&str>,
    base: NodeId,
    tools: &[NodeId],
    blend: f64,
    offset: DVec3,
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
    let frame = acc.frame;
    let anchors = acc.anchors.clone();
    let voids_before = material.internal_void_count();
    let faces_before = material.faces().count();
    let mut cut = boolean_in_layers(acc, cutters, true, tag);
    let whom = nodes_phrase(doc, tools);
    let which = format!("node {id} ({label}) subtracts {whom}");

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
        require_cut_made(&which, &cut.tools, &material, &cut.shape)?;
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

    require_holes_cut(doc, id, &which, tools, offset, &material, &cut.shape)?;

    cut.collisions.extend(cut_collisions(doc, id, tools, &material, &features, &cut.tools));

    breadcrumb(&format!("node {id} ({label}): merging the cut's faces"));
    let (shape, lineage) = if blend > 0.0 {
        require_cut_made(&which, &cut.tools, &material, &cut.shape)?;
        breadcrumb(&format!(
            "fillet {blend} mm on edges created by cut at node {id} ({label})"
        ));
        let (shape, lineage) = blend_seam(
            doc,
            &cut.shape,
            &cut.seam,
            cut.lineage,
            blend,
            &which,
            &format!("cut at node {id}"),
            SeamOf::Cut,
        )?;
        unified_tracked(shape, lineage, &cut.inputs)
    } else {
        let (shape, lineage) = unified_tracked(cut.shape, cut.lineage, &cut.inputs);
        require_cut_made(&which, &cut.tools, &material, &shape)?;
        (shape, lineage)
    };
    Ok(BuiltShape {
        shape,
        lineage,
        features: cut.features,
        collisions: cut.collisions,
        frame,
        anchors,
        group: None,
    })
}

