use super::*;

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
pub(in crate::backend) fn chain_through(chain: &Chain, nodes: &[NodeId], above: &mut HashMap<(*const Link, NodeId), Chain>) -> Chain {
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
pub(in crate::backend) struct FaceMakers {
    pub(in crate::backend) faces: Rc<Vec<(Face, Vec<Chain>)>>,
}

impl FaceMakers {
    /// The chains of `records` on what `became` says each of their faces
    /// turned into. A face several turned into carries every chain of theirs.
    pub(in crate::backend) fn through<'a>(records: impl IntoIterator<Item = &'a Self>, mut became: impl FnMut(&Face) -> Vec<Face>) -> Self {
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
    pub(in crate::backend) fn moved_onto(&self, moved: &Shape) -> Self {
        let faces = unique_faces(moved.faces().collect());
        if faces.len() != self.faces.len() {
            return Self::default();
        }
        Self { faces: Rc::new(faces.into_iter().zip(self.faces.iter()).map(|(face, (_, chains))| (face, chains.clone())).collect()) }
    }

    /// Every face of `shape`, in its own numbering: with the chains this
    /// record carries for it, or made by `node` where it carries none.
    pub(in crate::backend) fn completed_by(&self, node: NodeId, shape: &Shape) -> Self {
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
    pub(in crate::backend) fn extended(&self, nodes: &[NodeId]) -> Self {
        let mut above = HashMap::new();
        let faces = self
            .faces
            .iter()
            .map(|(face, chains)| (face.clone(), chains.iter().map(|chain| chain_through(chain, nodes, &mut above)).collect()))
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
            .map(|(face, chains)| {
                let chains = chains.iter().map(|chain| Some(renumbering.chain(chain)?.0)).collect::<Option<_>>()?;
                Some((face.clone(), chains))
            })
            .collect::<Option<_>>()?;
        Some(Self { faces: Rc::new(faces) })
    }

    /// Per face, each maker's chain from the node that made it to the last
    /// that sealed it, each distinct chain once.
    pub(in crate::backend) fn chains(&self) -> Vec<Vec<Vec<u32>>> {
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
pub(in crate::backend) struct EdgeLineage {
    pub(in crate::backend) by_source: BTreeMap<String, Vec<Edge>>,
    /// The faces each tag names: every face of the tagged node's result,
    /// followed through what came after. This is what a tag *means* in the
    /// exact backend, and what an `on:` or `between:` query reads.
    pub(in crate::backend) faces_by_source: BTreeMap<String, Vec<Face>>,
    /// The solid each tag named when it was written, moved with every
    /// transform since and never cut: what a later cut is measured against
    /// to say which features it took material from (`cut_collisions`). A
    /// cutter's solid is a void and is not carried.
    pub(in crate::backend) solids_by_source: BTreeMap<String, Shape>,
    /// Which nodes made each face, whether or not anything is tagged.
    pub(in crate::backend) makers: FaceMakers,
}

impl EdgeLineage {
    pub(in crate::backend) fn primitive(shape: &Shape, tag: Option<&str>) -> Self {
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
    pub(in crate::backend) fn through_boolean(self, other: Self, result: &BooleanShape, tag: Option<&str>) -> Self {
        self.through_boolean_all(vec![other], result, tag, true)
    }

    /// [`Self::through_boolean`] for a boolean with several tools. The tools'
    /// solids are carried only for a fuse (`keep_solids`): a cutter's solid
    /// is the void it left, not a feature a later cut can take material from.
    pub(in crate::backend) fn through_boolean_all(self, others: Vec<Self>, result: &BooleanShape, tag: Option<&str>, keep_solids: bool) -> Self {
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
    pub(in crate::backend) fn through_treatment(self, treatment: &mut Treatment, result: &Shape, tag: Option<&str>) -> Self {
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
    pub(in crate::backend) fn through_transform(self, result: &Shape, transform: impl Fn(Shape) -> Shape) -> Self {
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
    pub(in crate::backend) fn unique(mut self) -> Self {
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
    pub(in crate::backend) fn face_tags(&self) -> HashMap<FaceKey, Vec<String>> {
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

    pub(in crate::backend) fn keys(&self, source: &str) -> Result<HashSet<Vec<[i64; 3]>>> {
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
    pub(in crate::backend) fn equivalent_sources(&self, selected: &[Edge]) -> Vec<String> {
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

    pub(in crate::backend) fn live_keys(edges: &[Edge]) -> HashSet<Vec<[i64; 3]>> {
        edges
            .iter()
            .filter_map(|edge| describe_edge(edge.clone()).map(|edge| edge.key))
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

