use super::*;
use std::collections::BTreeSet;

/// One maker of a face and every op applied to it since, topmost first,
/// sharing its tail with the chain it grew from.
pub(in crate::backend) struct Link {
    pub(in crate::backend) node: NodeId,
    pub(in crate::backend) below: Option<Chain>,
}

pub(in crate::backend) type Chain = Rc<Link>;

impl Link {
    /// The node at the foot of the chain: the one that made what it carries.
    pub(in crate::backend) fn maker(&self) -> NodeId {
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
pub(in crate::backend) fn chain_through(
    chain: &Chain,
    nodes: &[NodeId],
    above: &mut HashMap<(*const Link, NodeId), Chain>,
) -> Chain {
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

/// One live face tracked by [`FaceMakers`]: its OCCT handle, the maker chains
/// that produced it, and any extra inherited tags (for generated blend faces,
/// thickened side walls, and print-trick cuts) that belong to the face without
/// changing its `made_by` maker chain.
#[derive(Clone)]
pub(in crate::backend) struct FaceRecord {
    pub(in crate::backend) face: Face,
    pub(in crate::backend) chains: Vec<Chain>,
    pub(in crate::backend) extra_tags: Vec<String>,
}

fn push_unique_chain(target: &mut Vec<Chain>, chain: Chain) {
    if !target.iter().any(|existing| Rc::ptr_eq(existing, &chain)) {
        target.push(chain);
    }
}

fn push_unique_tag(target: &mut Vec<String>, tag: String) {
    if !target.iter().any(|existing| existing == &tag) {
        target.push(tag);
    }
}

/// Every distinct tag carried by `record`, derived from its `chains` via `doc`
/// plus any inherited `extra_tags`.
pub(in crate::backend) fn record_tags(doc: &Doc, record: &FaceRecord) -> Vec<String> {
    let mut out = Vec::new();
    for chain in &record.chains {
        for link in std::iter::successors(Some(chain.as_ref()), |l| l.below.as_deref()) {
            if let Some(tag) = doc.nodes.get(link.node).and_then(|n| n.tag.as_deref()) {
                if !out.iter().any(|existing| existing == tag) {
                    out.push(tag.to_owned());
                }
            }
        }
    }
    for tag in &record.extra_tags {
        if !out.iter().any(|existing| existing == tag) {
            out.push(tag.clone());
        }
    }
    out
}

/// Single face-lineage engine: which graph nodes made each face of a shape,
/// and (by joining with [`Doc`]) which tags each face carries.
///
/// Carried through every operation once per face using OCCT `Face::identity()`
/// (`IsSame`), never per tag and never via micron-rounded polyline keys.
/// [`build_node_afresh`] seals the record at every node; sealed, it lists the
/// shape's faces in canonical order, each with a chain ending at that node.
#[derive(Clone, Default)]
pub(in crate::backend) struct FaceMakers {
    pub(in crate::backend) faces: Rc<Vec<FaceRecord>>,
}

impl FaceMakers {
    /// Merge records that share the same OCCT `Face::identity()` (`IsSame`),
    /// preserving first-seen order and deduplicating `chains` and `extra_tags`.
    pub(in crate::backend) fn from_records(records: Vec<FaceRecord>) -> Self {
        Self::merged(records)
    }

    fn merged(records: Vec<FaceRecord>) -> Self {
        let first: Vec<usize> = {
            let mut seen: HashMap<Identity, usize> = HashMap::new();
            records
                .iter()
                .enumerate()
                .map(|(i, rec)| *seen.entry(rec.face.identity()).or_insert(i))
                .collect()
        };
        let mut slots: Vec<Option<FaceRecord>> = records.into_iter().map(Some).collect();
        for (i, &first_idx) in first.iter().enumerate() {
            if first_idx == i {
                continue;
            }
            let Some(rec) = slots[i].take() else { continue };
            let Some(kept) = &mut slots[first_idx] else { continue };
            for chain in rec.chains {
                push_unique_chain(&mut kept.chains, chain);
            }
            for tag in rec.extra_tags {
                push_unique_tag(&mut kept.extra_tags, tag);
            }
        }
        Self { faces: Rc::new(slots.into_iter().flatten().collect()) }
    }

    /// The records of `records` evolved onto what `became` says each face
    /// turned into. A face several turned into carries every chain and extra
    /// tag of theirs.
    pub(in crate::backend) fn through<'a>(
        records: impl IntoIterator<Item = &'a Self>,
        mut became: impl FnMut(&Face) -> Vec<Face>,
    ) -> Self {
        let mut images: Vec<FaceRecord> = Vec::new();
        for record in records {
            for entry in record.faces.iter() {
                images.extend(became(&entry.face).into_iter().map(|image| FaceRecord {
                    face: image,
                    chains: entry.chains.clone(),
                    extra_tags: entry.extra_tags.clone(),
                }));
            }
        }
        Self::merged(images)
    }

    /// Records carrying only `extra_tags` (empty `chains`, so sealing assigns
    /// the owning op as their maker while keeping the tags).
    pub(in crate::backend) fn with_extra_tags(
        faces: impl IntoIterator<Item = (Face, Vec<String>)>,
    ) -> Self {
        let records = faces
            .into_iter()
            .filter(|(_, tags)| !tags.is_empty())
            .map(|(face, extra_tags)| FaceRecord { face, chains: Vec::new(), extra_tags })
            .collect();
        Self::merged(records)
    }

    /// Merge inherited `extra_tags` onto faces (by `Face::identity()`), without
    /// altering any existing record's `chains`.
    pub(in crate::backend) fn merge_extra_tags(
        &self,
        extras: impl IntoIterator<Item = (Face, Vec<String>)>,
    ) -> Self {
        let mut records: Vec<FaceRecord> = self.faces.as_ref().clone();
        let start = records.len();
        for (face, extra_tags) in extras {
            if !extra_tags.is_empty() {
                records.push(FaceRecord { face, chains: Vec::new(), extra_tags });
            }
        }
        if records.len() == start {
            return self.clone();
        }
        Self::merged(records)
    }

    /// A sealed record moved with its shape: a rigid motion, a scale or a
    /// mirror copies every face, in the order it found them.
    pub(in crate::backend) fn moved_onto(&self, moved: &Shape) -> Self {
        let faces = unique_faces(moved.faces().collect());
        if faces.len() != self.faces.len() {
            return Self::default();
        }
        Self {
            faces: Rc::new(
                faces
                    .into_iter()
                    .zip(self.faces.iter())
                    .map(|(face, rec)| FaceRecord {
                        face,
                        chains: rec.chains.clone(),
                        extra_tags: rec.extra_tags.clone(),
                    })
                    .collect(),
            ),
        }
    }

    /// Keep only the records whose faces belong to `subset` (via `IsSame`),
    /// ordered as `subset`'s own faces. Used when extracting one solid from a
    /// multi-solid compound (`Op::Piece`).
    pub(in crate::backend) fn restricted_to(&self, subset: &Shape) -> Self {
        let carried: HashMap<Identity, &FaceRecord> =
            self.faces.iter().map(|rec| (rec.face.identity(), rec)).collect();
        let faces = unique_faces(subset.faces().collect())
            .into_iter()
            .filter_map(|face| {
                let (chains, extra_tags) = {
                    let rec = carried.get(&face.identity())?;
                    (rec.chains.clone(), rec.extra_tags.clone())
                };
                Some(FaceRecord { face, chains, extra_tags })
            })
            .collect();
        Self { faces: Rc::new(faces) }
    }

    /// Every face of `shape`, in its own numbering: with the chains and extra
    /// tags this record carries for it, or made by `node` where it carries no
    /// maker chain yet.
    pub(in crate::backend) fn completed_by(&self, node: NodeId, shape: &Shape) -> Self {
        let carried: HashMap<Identity, &FaceRecord> =
            self.faces.iter().map(|rec| (rec.face.identity(), rec)).collect();
        let made = Rc::new(Link { node, below: None });
        let faces = unique_faces(shape.faces().collect())
            .into_iter()
            .map(|face| {
                let (chains, extra_tags) = match carried.get(&face.identity()) {
                    Some(rec) => (
                        if rec.chains.is_empty() { vec![made.clone()] } else { rec.chains.clone() },
                        rec.extra_tags.clone(),
                    ),
                    None => (vec![made.clone()], Vec::new()),
                };
                FaceRecord { face, chains, extra_tags }
            })
            .collect();
        Self { faces: Rc::new(faces) }
    }

    /// Every chain taken up through `nodes` in turn, by [`chain_through`].
    pub(in crate::backend) fn extended(&self, nodes: &[NodeId]) -> Self {
        let mut above = HashMap::new();
        let faces = self
            .faces
            .iter()
            .map(|rec| FaceRecord {
                face: rec.face.clone(),
                chains: rec.chains.iter().map(|chain| chain_through(chain, nodes, &mut above)).collect(),
                extra_tags: rec.extra_tags.clone(),
            })
            .collect();
        Self { faces: Rc::new(faces) }
    }

    /// This record once `node` has built `shape`.
    pub(in crate::backend) fn sealed(&self, node: NodeId, shape: &Shape) -> Self {
        self.completed_by(node, shape).extended(&[node])
    }

    /// A cached subtree's record in the ids of the document that hit it, or
    /// `None` where a chain leaves the subtree.
    pub(in crate::backend) fn renumbered(&self, renumbering: &mut Renumbering) -> Option<Self> {
        let faces = self
            .faces
            .iter()
            .map(|rec| {
                let chains = rec
                    .chains
                    .iter()
                    .map(|chain| Some(renumbering.chain(chain)?.0))
                    .collect::<Option<_>>()?;
                Some(FaceRecord {
                    face: rec.face.clone(),
                    chains,
                    extra_tags: rec.extra_tags.clone(),
                })
            })
            .collect::<Option<_>>()?;
        Some(Self { faces: Rc::new(faces) })
    }

    /// Per face, each maker's chain from the node that made it to the last
    /// that sealed it, each distinct chain once.
    pub(in crate::backend) fn chains(&self) -> Vec<Vec<Vec<u32>>> {
        self.faces
            .iter()
            .map(|rec| {
                let mut distinct: Vec<Vec<u32>> = Vec::new();
                for chain in &rec.chains {
                    let mut nodes: Vec<u32> = std::iter::successors(Some(chain), |link| link.below.as_ref())
                        .map(|link| link.node as u32)
                        .collect();
                    nodes.reverse();
                    if !distinct.contains(&nodes) {
                        distinct.push(nodes);
                    }
                }
                distinct
            })
            .collect()
    }

    /// Every live tag mapped to the live faces that carry it, derived directly
    /// from `FaceMakers` + `Doc`.
    pub(in crate::backend) fn faces_by_tag(&self, doc: &Doc) -> HashMap<String, Vec<Face>> {
        let mut by_tag: HashMap<String, Vec<Face>> = HashMap::new();
        for rec in self.faces.iter() {
            for tag in record_tags(doc, rec) {
                by_tag.entry(tag).or_default().push(rec.face.clone());
            }
        }
        by_tag
    }

    /// Every face's tags indexed by `shape.face_map()` (0-based via `IsSame`),
    /// plus the sorted set of all live tag names on `shape`.
    pub(in crate::backend) fn face_tags_by_index(
        &self,
        doc: &Doc,
        shape: &Shape,
    ) -> (Vec<Vec<String>>, BTreeSet<String>) {
        let map = shape.face_map();
        let mut by_index: Vec<Vec<String>> = vec![Vec::new(); map.len()];
        let mut live: BTreeSet<String> = BTreeSet::new();
        for rec in self.faces.iter() {
            let Some(idx) = map.index_of(&rec.face) else {
                continue;
            };
            let tags = record_tags(doc, rec);
            for tag in &tags {
                live.insert(tag.clone());
                if !by_index[idx].iter().any(|t| t == tag) {
                    by_index[idx].push(tag.clone());
                }
            }
        }
        (by_index, live)
    }

    /// Sorted set of all live tag names carried by any face in this record.
    pub(in crate::backend) fn live_tag_names(&self, doc: &Doc) -> BTreeSet<String> {
        let mut live = BTreeSet::new();
        for rec in self.faces.iter() {
            for tag in record_tags(doc, rec) {
                live.insert(tag);
            }
        }
        live
    }
}

/// Live topology provenance surviving exact operations evaluated so far.
///
/// Face lineage and face tags live solely in [`FaceMakers`] (keyed by OCCT
/// `Face::identity()` / `IsSame`); boolean-created and treatment-created edge
/// provenance for `generatedBy` lives in `by_source` (keyed by OCCT
/// `Edge::identity()` / `IsSame`).
#[derive(Default, Clone)]
pub(in crate::backend) struct EdgeLineage {
    pub(in crate::backend) by_source: BTreeMap<String, Vec<Edge>>,
    /// The solid each tag named when it was written, moved with every
    /// transform since and never cut: what a later cut is measured against
    /// to say which features it took material from (`cut_collisions`). A
    /// cutter's solid is a void and is not carried.
    pub(in crate::backend) solids_by_source: BTreeMap<String, Shape>,
    /// Single unified face-maker and tag lineage, keyed by OCCT `IsSame`.
    pub(in crate::backend) makers: FaceMakers,
}

impl EdgeLineage {
    pub(in crate::backend) fn primitive(shape: &Shape, tag: Option<&str>) -> Self {
        let mut lineage = Self::default();
        if let Some(tag) = tag {
            lineage.by_source.insert(tag.to_owned(), kernel_edges(shape));
            lineage.solids_by_source.insert(tag.to_owned(), shape.clone());
        }
        lineage
    }

    #[cfg(test)]
    pub(in crate::backend) fn through_boolean(
        self,
        other: Self,
        result: &BooleanShape,
        tag: Option<&str>,
    ) -> Self {
        self.through_boolean_all(vec![other], result, tag, true)
    }

    /// [`Self::through_boolean`] for a boolean with several tools. The tools'
    /// solids are carried only for a fuse (`keep_solids`): a cutter's solid
    /// is the void it left, not a feature a later cut can take material from.
    pub(in crate::backend) fn through_boolean_all(
        self,
        others: Vec<Self>,
        result: &BooleanShape,
        tag: Option<&str>,
        keep_solids: bool,
    ) -> Self {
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
        let makers = FaceMakers::through(
            std::iter::once(&self.makers).chain(others.iter().map(|o| &o.makers)),
            |face| evolved_face(face, result),
        );
        let mut by_source = BTreeMap::new();
        for (source, edges) in self
            .by_source
            .into_iter()
            .chain(others.into_iter().flat_map(|o| o.by_source))
        {
            let evolved = evolve_edges(edges, result);
            if !evolved.is_empty() {
                by_source.entry(source).or_insert_with(Vec::new).extend(evolved);
            }
        }
        if let Some(tag) = tag {
            by_source
                .entry(tag.to_owned())
                .or_insert_with(Vec::new)
                .extend(result.new_edges().cloned());
        }
        Self { by_source, solids_by_source, makers }.unique()
    }

    /// Carry every name through a fillet or chamfer. Faces and edges the
    /// treatment trimmed follow its history; the faces it made from an edge
    /// inherit the tags of the faces that edge lay between (looked up on
    /// `input` via `TopExp::MapShapesAndAncestors` and `IsSame`), so a blend
    /// along the seam of `arm` and `hub` is part of both while its `made_by`
    /// remains the treatment node itself.
    pub(in crate::backend) fn through_treatment(
        self,
        doc: &Doc,
        input: &Shape,
        treatment: &mut Treatment,
        result: &Shape,
        tag: Option<&str>,
    ) -> Self {
        let mut solids_by_source = self.solids_by_source;
        if let Some(tag) = tag {
            solids_by_source.insert(tag.to_owned(), result.clone());
        }

        let input_edge_faces = input.edge_face_map();
        let (input_face_tags, _) = self.makers.face_tags_by_index(doc, input);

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
        let mut makers = FaceMakers::through([&self.makers], &mut became);
        let mut generated_extras: Vec<(Face, Vec<String>)> = Vec::new();
        for (edge, made) in &treatment.generated {
            let mut owners: Vec<String> = Vec::new();
            for fi in input_edge_faces.face_indices(edge) {
                if let Some(tags) = input_face_tags.get(fi) {
                    for t in tags {
                        push_unique_tag(&mut owners, t.clone());
                    }
                }
            }
            if owners.is_empty() {
                continue;
            }
            for shape in made {
                if shape.shape_type() == opencascade::primitives::ShapeType::Face {
                    generated_extras.push((Face::from_shape(shape), owners.clone()));
                }
            }
        }
        if !generated_extras.is_empty() {
            makers = makers.merge_extra_tags(generated_extras);
        }
        if let Some(tag) = tag {
            by_source.entry(tag.to_owned()).or_default().extend(
                treatment
                    .generated
                    .iter()
                    .flat_map(|(_, made)| made.iter().flat_map(|shape| shape.edges())),
            );
        }
        Self { by_source, solids_by_source, makers }.unique()
    }

    /// Carry every name through the same-domain merge after a boolean.
    pub(in crate::backend) fn through_unify(self, unification: &Unification) -> Self {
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
        Self { by_source, solids_by_source, makers }.unique()
    }

    /// Carry every name through a rigid motion or scale: faces pair 1-to-1
    /// via [`FaceMakers::moved_onto`], and tracked edges pair 1-to-1 via
    /// traversal order (falling back to exact `curve_info` midpoint matching
    /// only if edge counts ever diverge).
    pub(in crate::backend) fn through_transform(
        self,
        input: &Shape,
        result: &Shape,
        transform: impl Fn(Shape) -> Shape,
    ) -> Self {
        let makers = self.makers.moved_onto(result);
        let by_source = if self.by_source.is_empty() {
            BTreeMap::new()
        } else {
            let input_edges = kernel_edges(input);
            let result_edges = kernel_edges(result);
            if input_edges.len() == result_edges.len() {
                let index_of: HashMap<Identity, usize> = input_edges
                    .iter()
                    .enumerate()
                    .map(|(i, e)| (e.identity(), i))
                    .collect();
                self.by_source
                    .into_iter()
                    .filter_map(|(source, edges)| {
                        let rebound: Vec<Edge> = edges
                            .iter()
                            .filter_map(|edge| {
                                index_of.get(&edge.identity()).map(|&i| result_edges[i].clone())
                            })
                            .collect();
                        (!rebound.is_empty()).then_some((source, rebound))
                    })
                    .collect()
            } else {
                let target_info: Vec<(Edge, DVec3, f64)> = result_edges
                    .into_iter()
                    .filter_map(|e| {
                        let info = e.curve_info()?;
                        Some((e, info.midpoint, info.length))
                    })
                    .collect();
                self.by_source
                    .into_iter()
                    .filter_map(|(source, edges)| {
                        let rebound: Vec<Edge> = edges
                            .into_iter()
                            .filter_map(|edge| {
                                let moved = Edge::from_shape(&transform(Shape::from(edge)));
                                let info = moved.curve_info()?;
                                target_info
                                    .iter()
                                    .find(|(_, mid, len)| {
                                        mid.distance(info.midpoint) <= 1e-4
                                            && (*len - info.length).abs() <= 1e-4 * info.length.max(1.0)
                                    })
                                    .map(|(e, _, _)| e.clone())
                            })
                            .collect();
                        (!rebound.is_empty()).then_some((source, rebound))
                    })
                    .collect()
            }
        };
        let solids_by_source = self
            .solids_by_source
            .into_iter()
            .map(|(source, solid)| (source, transform(solid)))
            .collect();
        Self { by_source, solids_by_source, makers }.unique()
    }

    /// Keep only faces and tracked edges that belong to `subset` (via exact
    /// OCCT `IsSame` identity). Used by `Op::Piece`.
    pub(in crate::backend) fn restricted_to(self, subset: &Shape) -> Self {
        let makers = self.makers.restricted_to(subset);
        let kept_edges = kernel_edges(subset);
        let kept_ids: HashSet<Identity> = kept_edges.iter().map(Edge::identity).collect();
        let by_source = self
            .by_source
            .into_iter()
            .filter_map(|(source, edges)| {
                let kept: Vec<Edge> = edges
                    .into_iter()
                    .filter(|edge| kept_ids.contains(&edge.identity()))
                    .collect();
                (!kept.is_empty()).then_some((source, kept))
            })
            .collect();
        Self {
            by_source,
            solids_by_source: self.solids_by_source,
            makers,
        }
        .unique()
    }

    /// Each name's edges once by OCCT `Edge::identity()` (`IsSame`), in the
    /// order first seen.
    pub(in crate::backend) fn unique(mut self) -> Self {
        for edges in self.by_source.values_mut() {
            *edges = unique_edges(std::mem::take(edges));
        }
        self
    }

    /// Live edges tracked for `generatedBy: source`, matched by OCCT
    /// `Edge::identity()` (`IsSame`).
    pub(in crate::backend) fn edges_of(&self, source: &str) -> Result<&[Edge]> {
        self.by_source.get(source).map(Vec::as_slice).ok_or_else(|| {
            anyhow::anyhow!(
                "generatedBy {source:?} has no live tracked edges. It may name no Boolean-created edge, \
                 or a later operation without history changed that feature"
            )
        })
    }

    /// Tags whose live edge set is *exactly* `selected` (by OCCT `Edge::identity()`).
    pub(in crate::backend) fn equivalent_sources(&self, selected: &[Edge]) -> Vec<String> {
        let wanted: HashSet<Identity> = selected.iter().map(Edge::identity).collect();
        if wanted.is_empty() {
            return Vec::new();
        }
        self.by_source
            .iter()
            .filter(|(_, edges)| {
                let ids: HashSet<Identity> = edges.iter().map(Edge::identity).collect();
                ids == wanted
            })
            .map(|(source, _)| source.clone())
            .collect()
    }
}

/// What a boolean made of one input face: its pieces, itself where the
/// boolean left it alone, nothing where it removed it.
pub(in crate::backend) fn evolved_face(face: &Face, result: &BooleanShape) -> Vec<Face> {
    let modified = result.modified_face(face);
    if modified.is_empty() && !result.is_deleted_face(face) {
        vec![face.clone()]
    } else {
        modified
    }
}

pub(in crate::backend) fn evolve_edges(edges: Vec<Edge>, result: &BooleanShape) -> Vec<Edge> {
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
