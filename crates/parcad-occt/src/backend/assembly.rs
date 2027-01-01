use super::*;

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
    /// Valid kernel-propagated anchors on the finished part / bodies.
    pub anchors: Vec<parcad_core::graph::Anchor>,
}

/// One named body of a [`BuiltPart`], built on its own.
pub struct BuiltBody {
    pub name: String,
    pub shape: Shape,
    /// See `parcad_core::graph::NamedBody::reference`: measured against the
    /// part and drawn, never part of `BuiltPart::shape`.
    pub reference: bool,
    /// See `NamedBody::printed_together`: the object it is a part of.
    pub together: Option<String>,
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
    pub(in crate::backend) fn of(doc: &Doc, lineage: &EdgeLineage) -> Self {
        let mut by_tag = lineage.makers.faces_by_tag(doc);
        let mut seen = HashSet::new();
        let tags = doc
            .tags()
            .into_iter()
            .filter(|(_, name)| seen.insert(name.to_string()))
            .map(|(_, name)| (name.to_owned(), by_tag.remove(name).unwrap_or_default()))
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
pub(in crate::backend) fn copy_names(doc: &Doc) -> HashMap<String, HashSet<String>> {
    let mut outranked_by: HashMap<String, HashSet<String>> = HashMap::new();
    for (id, node) in doc.nodes.iter().enumerate() {
        let Some(copy) = node.tag.as_deref() else {
            continue;
        };
        let (Op::Translate { child, .. }
        | Op::Rotate { child, .. }
        | Op::Scale { child, .. }
        | Op::Mirror { child, .. }
        | Op::Place { child, .. }) = &node.op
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
            stack.extend(doc.geometry_children_of(inner).unwrap_or_default());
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
        if let Some(members) = built.group {
            let meta = parcad_core::group::underlying_group(doc, doc.root);
            let mut features = TreatmentFeatures::default();
            let mut bodies: Vec<BuiltBody> = Vec::with_capacity(members.len());
            let mut names = Vec::with_capacity(members.len());
            let mut collisions = Vec::new();
            let mut anchors = Vec::new();
            for (name, body) in members {
                validity_probe(&format!("body {name}"), &body.shape);
                let found = meta.and_then(|list| list.iter().find(|b| b.name == name));
                features.extend(body.features);
                names.push(NamedFaces::of(doc, &body.lineage));
                collisions.extend(body.collisions.into_iter().map(|mut c| {
                    c.body = Some(name.clone());
                    c
                }));
                anchors.extend(body.anchors.to_measured_anchors(Some(&name)));
                bodies.push(BuiltBody {
                    name,
                    shape: body.shape,
                    reference: found.is_some_and(|b| b.reference),
                    together: found.and_then(|b| b.printed_together.clone()),
                });
            }
            let keys = bodies.iter().map(|_| None).collect();
            return Ok(BuiltPart {
                shape: compound_of(bodies.iter().filter(|b| !b.reference).map(|b| &b.shape)),
                treatment_owners: features.edge_owners(),
                treatment_edges: features.treatment_edges(),
                bodies,
                names,
                keys,
                collisions,
                anchors,
            });
        }
        validity_probe("final shape", &built.shape);
        return Ok(BuiltPart {
            names: vec![NamedFaces::of(doc, &built.lineage)],
            keys: vec![build_key(doc, doc.root)],
            shape: built.shape,
            treatment_owners: built.features.edge_owners(),
            treatment_edges: built.features.treatment_edges(),
            bodies: Vec::new(),
            collisions: built.collisions,
            anchors: built.anchors.to_measured_anchors(None),
        });
    };
    let built = build_bodies(doc, named, DVec3::ZERO)?;
    let mut features = TreatmentFeatures::default();
    let mut bodies: Vec<BuiltBody> = Vec::with_capacity(built.len());
    let mut names = Vec::with_capacity(built.len());
    let mut collisions = Vec::new();
    let mut anchors = Vec::new();
    for ((name, body), named) in built.into_iter().zip(named) {
        validity_probe(&format!("body {name}"), &body.shape);
        features.extend(body.features);
        names.push(NamedFaces::of(doc, &body.lineage));
        collisions.extend(body.collisions.into_iter().map(|mut c| {
            c.body = Some(name.clone());
            c
        }));
        anchors.extend(body.anchors.to_measured_anchors(Some(&name)));
        bodies.push(BuiltBody { name, shape: body.shape, reference: named.reference, together: named.printed_together.clone() });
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
        anchors,
    })
}

pub fn build_with_treatment_edges(doc: &Doc) -> Result<(Shape, BTreeMap<Vec<[i64; 3]>, NodeId>)> {
    let part = build_part(doc)?;
    Ok((part.shape, part.treatment_owners))
}

/// Each body of an [`Op::Bodies`] root built on its own. Bodies share
/// nothing at build time: a tag in one is not a name the other can select by,
/// and an extremum in one is measured without the other in the frame.
pub(in crate::backend) fn build_bodies(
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
pub(in crate::backend) fn compound_of<'a>(shapes: impl IntoIterator<Item = &'a Shape>) -> Shape {
    opencascade::primitives::Compound::from_shapes(shapes).into()
}

#[derive(Clone)]
pub(in crate::backend) struct BuiltShape {
    pub(in crate::backend) shape: Shape,
    pub(in crate::backend) lineage: EdgeLineage,
    pub(in crate::backend) features: TreatmentFeatures,
    /// Every cut under this node that took material from a feature besides
    /// its target, in this node's frame; see [`cut_collisions`].
    pub(in crate::backend) collisions: Vec<Collision>,
    /// The shape's own coordinate frame in world mm (used by `FrameRef::ShapeFrame`).
    pub(in crate::backend) frame: KernelAnchor,
    /// Named anchors carried on this shape in world mm (used by `FrameRef::Anchor`).
    pub(in crate::backend) anchors: KernelAnchors,
    /// When this node is a composable multi-body group (`Op::Group` or a rigid
    /// transform / anchor wrapper over one), each named member kept unfused.
    pub(in crate::backend) group: Option<Vec<(String, BuiltShape)>>,
}

impl BuiltShape {
    pub(in crate::backend) fn untracked(shape: Shape) -> Self {
        Self {
            shape,
            lineage: EdgeLineage::default(),
            features: TreatmentFeatures::default(),
            collisions: Vec::new(),
            frame: KernelAnchor::IDENTITY,
            anchors: KernelAnchors::default(),
            group: None,
        }
    }

    pub(in crate::backend) fn primitive(shape: Shape, tag: Option<&str>) -> Self {
        let lineage = EdgeLineage::primitive(&shape, tag);
        Self {
            shape,
            lineage,
            features: TreatmentFeatures::default(),
            collisions: Vec::new(),
            frame: KernelAnchor::IDENTITY,
            anchors: KernelAnchors::default(),
            group: None,
        }
    }

    pub(in crate::backend) fn with_frame(mut self, frame: KernelAnchor) -> Self {
        self.frame = frame;
        self
    }

    /// Give this node's result its own tag, on top of whatever names it
    /// carried in. A tag lands on the outermost node of a chain —
    /// `box(...).at(...).tag("low")` tags the translation — so a transform
    /// that only passed its child through lost every name authored that way.
    pub(in crate::backend) fn named(mut self, tag: Option<&str>) -> Self {
        if let Some(tag) = tag {
            self.lineage
                .by_source
                .entry(tag.to_owned())
                .or_default()
                .extend(kernel_edges(&self.shape));
            self.lineage.solids_by_source.insert(tag.to_owned(), self.shape.clone());
            self.lineage = std::mem::take(&mut self.lineage).unique();
        }
        self
    }
}

impl BuiltShape {
    /// A cutter a print trick made for a hole, named by the hole's tags, so
    /// what it cuts is still that hole's.
    pub(in crate::backend) fn tool(shape: Shape, tags: &[String]) -> Self {
        let mut built = Self::primitive(shape, None);
        if !tags.is_empty() {
            let owned = tags.to_vec();
            built.lineage.makers = FaceMakers::with_extra_tags(
                unique_faces(built.shape.faces().collect())
                    .into_iter()
                    .map(|face| (face, owned.clone())),
            );
            for tag in tags {
                built = built.named(Some(tag));
            }
        }
        built
    }
}

/// Every face's tags, in the shape's own face order and nearest first;
/// empty when nothing is tagged.
pub(in crate::backend) fn face_tags_in_order(doc: &Doc, built: &BuiltShape) -> Vec<Vec<String>> {
    if built.lineage.makers.live_tag_names(doc).is_empty() {
        return Vec::new();
    }
    crate::perceive::face_tags(&built.shape, &NamedFaces::of(doc, &built.lineage))
}

/// Refuses a print trick's `on` naming a tag no face carries, listing those that do.
pub(in crate::backend) fn refuse_unknown_trick_tags(
    doc: &Doc,
    id: NodeId,
    label: &str,
    call: &str,
    on: &[String],
    solid: &BuiltShape,
) -> Result<()> {
    if on.is_empty() {
        return Ok(());
    }
    let live = solid.lineage.makers.live_tag_names(doc);
    for tag in on {
        if tag.is_empty() {
            bail!("node {id} ({label}) {call} names a tag with no name; on names the tags on the holes' cutters");
        }
        if !live.contains(tag) {
            let known: Vec<&str> = live.iter().map(String::as_str).collect();
            bail!(
                "node {id} ({label}) {call} names {}, and no face here carries that tag. A tag names the faces of \
                 the node it is on; they survive booleans, fillets, chamfers, shells (outer faces) and rigid motions, \
                 not an offset. Tags with faces at this point: {}. Tag the hole's cutter where it is made: \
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
pub(in crate::backend) fn moved_collisions(collisions: Vec<Collision>, transform: &dyn Fn(DVec3) -> DVec3) -> Vec<Collision> {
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
pub(in crate::backend) fn tag_subtrees(doc: &Doc) -> HashMap<String, HashSet<NodeId>> {
    let mut subtrees: HashMap<String, HashSet<NodeId>> = HashMap::new();
    for (id, tag) in doc.tags() {
        let under = subtrees.entry(tag.to_owned()).or_default();
        let mut stack = vec![id];
        while let Some(n) = stack.pop() {
            if under.insert(n) {
                stack.extend(doc.geometry_children_of(n).unwrap_or_default());
            }
        }
    }
    subtrees
}

/// What a cut is called in a collision: its tool's tag, or the first tag
/// under the tool through its placements — `hole.tag("grille").at(..)` tags
/// the cylinder and cuts by the translation — then the cut's own tag, then
/// the tool's shape and node.
pub(in crate::backend) fn cut_name(doc: &Doc, cut: NodeId, tool: NodeId) -> String {
    let mut id = tool;
    loop {
        let Some(node) = doc.nodes.get(id) else { break };
        if let Some(tag) = &node.tag {
            return tag.clone();
        }
        match &node.op {
            Op::Translate { child, .. }
            | Op::Rotate { child, .. }
            | Op::Scale { child, .. }
            | Op::Mirror { child, .. }
            | Op::Place { child, .. }
            | Op::DefineAnchor { child, .. } => {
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
pub(in crate::backend) fn cut_collisions(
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
pub(in crate::backend) struct TreatmentFeatures {
    pub(in crate::backend) generated: Vec<(Chain, Shape)>,
    /// What each treatment's selector resolved to: the count a reply
    /// reports beside the treatment, so `.expect({ count })` has a number to
    /// be written from, and the corners it spans.
    pub(in crate::backend) resolved: Vec<(Chain, TreatmentEdges)>,
}

impl TreatmentFeatures {
    pub(in crate::backend) fn extend(&mut self, other: Self) {
        self.generated.extend(other.generated);
        self.resolved.extend(other.resolved);
    }

    pub(in crate::backend) fn treatment_edges(&self) -> BTreeMap<NodeId, TreatmentEdges> {
        self.resolved.iter().map(|(_, resolved)| (resolved.node, resolved.clone())).collect()
    }

    /// Every record taken up through `nodes` in turn, by [`chain_through`].
    pub(in crate::backend) fn extended(self, nodes: &[NodeId]) -> Self {
        let mut above = HashMap::new();
        Self {
            generated: self.generated.into_iter().map(|(chain, shape)| (chain_through(&chain, nodes, &mut above), shape)).collect(),
            resolved: self.resolved.into_iter().map(|(chain, report)| (chain_through(&chain, nodes, &mut above), report)).collect(),
        }
    }

    /// A cached subtree's records in the ids of the document that hit it, or
    /// `None` where a chain or a cut a treatment was built before leaves the
    /// subtree.
    pub(in crate::backend) fn renumbered(&self, renumbering: &mut Renumbering) -> Option<Self> {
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

    pub(in crate::backend) fn add_resolved(&mut self, report: TreatmentEdges) {
        self.resolved.push((Rc::new(Link { node: report.node, below: None }), report));
    }

    pub(in crate::backend) fn add_generated(&mut self, node: NodeId, shapes: Vec<Shape>) {
        let made = Rc::new(Link { node, below: None });
        self.generated.extend(shapes.into_iter().map(|shape| (made.clone(), shape)));
    }

    pub(in crate::backend) fn rotated(self, origin: DVec3, axis: DVec3, radians: f64) -> Self {
        Self {
            generated: self
                .generated
                .into_iter()
                .map(|(chain, shape)| (chain, shape.rotated(origin, axis, radians)))
                .collect(),
            resolved: self.resolved,
        }
    }

    pub(in crate::backend) fn scaled_uniform(self, origin: DVec3, factor: f64) -> Self {
        Self {
            generated: self
                .generated
                .into_iter()
                .map(|(chain, shape)| (chain, shape.scaled_uniform(origin, factor)))
                .collect(),
            resolved: self.resolved,
        }
    }

    pub(in crate::backend) fn translated(self, by: DVec3) -> Self {
        Self {
            generated: self
                .generated
                .into_iter()
                .map(|(chain, shape)| (chain, shape.translated(by)))
                .collect(),
            resolved: self.resolved,
        }
    }

    pub(in crate::backend) fn edge_owners(&self) -> BTreeMap<Vec<[i64; 3]>, NodeId> {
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

