//! Single unified evaluator for [`SelectorExpr`] over Faces, Edges, and Vertices.
//!
//! Every authored selector (legacy compact string, v1/v2 query object,
//! face-to-edge traversal, or raw AST) lowers via `parcad_core::compat` into
//! [`SelectorExpr`] and executes exclusively through [`eval_selector_expr`].

use super::*;
use opencascade::inspect::EdgeFaceMap;

pub(in crate::backend) struct SelectorContext<'a> {
    doc: &'a Doc,
    shape: &'a Shape,
    lineage: &'a EdgeLineage,
    edge_face_map: EdgeFaceMap,
    faces: Option<Vec<SelectableFace>>,
    edges: Option<Vec<SelectableEdge>>,
    vertices: Option<Vec<SelectableVertex>>,
    face_tags: Option<Vec<Vec<String>>>,
    generated_by: HashMap<String, HashSet<Identity<'a>>>,
    id: NodeId,
    label: &'a str,
}

impl<'a> SelectorContext<'a> {
    pub(in crate::backend) fn new(
        doc: &'a Doc,
        shape: &'a Shape,
        lineage: &'a EdgeLineage,
        id: NodeId,
        label: &'a str,
    ) -> Self {
        Self {
            doc,
            shape,
            lineage,
            edge_face_map: shape.edge_face_map(),
            faces: None,
            edges: None,
            vertices: None,
            face_tags: None,
            generated_by: HashMap::new(),
            id,
            label,
        }
    }

    /// Pre-validate every feature tag (`on`, `between`) and `generatedBy` tag
    /// referenced anywhere in `expr` before evaluating predicates.
    pub(in crate::backend) fn preflight(&mut self, expr: &SelectorExpr) -> Result<()> {
        expr.validate()
            .map_err(|e| anyhow::anyhow!("node {} ({}) {e}", self.id, self.label))?;

        for tag in expr.generated_by_tags() {
            if !self.generated_by.contains_key(tag) {
                let ids: HashSet<Identity<'a>> = self
                    .lineage
                    .edges_of(tag)
                    .map_err(|e| anyhow::anyhow!("node {} ({}) {e}", self.id, self.label))?
                    .iter()
                    .map(Edge::identity)
                    .collect();
                self.generated_by.insert(tag.to_owned(), ids);
            }
        }

        let named = expr.named_features();
        if !named.is_empty() {
            let (tags, live) = self.lineage.makers.face_tags_by_index(self.doc, self.shape);
            for name in &named {
                if !live.contains(*name) {
                    let known: Vec<&str> = live.iter().map(String::as_str).collect();
                    bail!(
                        "node {} ({}) selector names the feature {name:?}, which has no \
                         live faces here. A tag names the faces of the node it is on; they \
                         survive booleans, fillets, chamfers, shells (outer faces) and rigid \
                         motions, and a name carried into an offset is lost there, \
                         though that node's own tag still names its result. Features with \
                         faces at this point: {}",
                        self.id,
                        self.label,
                        if known.is_empty() { "none".to_owned() } else { known.join(", ") }
                    );
                }
            }
            self.face_tags = Some(tags);
        }
        Ok(())
    }

    pub(in crate::backend) fn ensure_faces(&mut self) -> &[SelectableFace] {
        if self.faces.is_none() {
            self.faces = Some(selectable_faces_of(&self.edge_face_map));
        }
        self.faces.as_deref().unwrap()
    }

    pub(in crate::backend) fn ensure_edges(&mut self) -> Result<&[SelectableEdge]> {
        if self.edges.is_none() {
            let logical = logical_edges(self.shape)?;
            let (shown, _) = edges_with_faces(&self.edge_face_map, false, &logical)?;
            self.edges = Some(shown);
        }
        Ok(self.edges.as_deref().unwrap())
    }

    pub(in crate::backend) fn ensure_vertices(&mut self) -> Result<&[SelectableVertex]> {
        if self.vertices.is_none() {
            let edges = self.ensure_edges()?;
            self.vertices = Some(selectable_vertices_of(edges));
        }
        Ok(self.vertices.as_deref().unwrap())
    }

    pub(in crate::backend) fn take_faces(mut self, mask: &[bool]) -> Vec<SelectableFace> {
        let faces = self.faces.take().unwrap_or_else(|| selectable_faces_of(&self.edge_face_map));
        faces
            .into_iter()
            .zip(mask.iter().copied())
            .filter_map(|(f, keep)| keep.then_some(f))
            .collect()
    }

    pub(in crate::backend) fn take_edges(mut self, mask: &[bool]) -> Result<Vec<SelectableEdge>> {
        let edges = match self.edges.take() {
            Some(edges) => edges,
            None => {
                let logical = logical_edges(self.shape)?;
                edges_with_faces(&self.edge_face_map, false, &logical)?.0
            }
        };
        Ok(edges
            .into_iter()
            .zip(mask.iter().copied())
            .filter_map(|(e, keep)| keep.then_some(e))
            .collect())
    }

    pub(in crate::backend) fn take_vertices(mut self, mask: &[bool]) -> Result<Vec<SelectableVertex>> {
        let vertices = match self.vertices.take() {
            Some(v) => v,
            None => {
                let edges = self.ensure_edges()?;
                selectable_vertices_of(edges)
            }
        };
        Ok(vertices
            .into_iter()
            .zip(mask.iter().copied())
            .filter_map(|(v, keep)| keep.then_some(v))
            .collect())
    }

    fn entity_count(&mut self, kind: EntityKind) -> Result<usize> {
        Ok(match kind {
            EntityKind::Face => self.ensure_faces().len(),
            EntityKind::Edge => self.ensure_edges()?.len(),
            EntityKind::Vertex => self.ensure_vertices()?.len(),
        })
    }

    fn entity_centres(&mut self, kind: EntityKind) -> Result<Vec<DVec3>> {
        Ok(match kind {
            EntityKind::Face => self.ensure_faces().iter().map(|f| f.centre).collect(),
            EntityKind::Edge => self.ensure_edges()?.iter().map(|e| e.centre).collect(),
            EntityKind::Vertex => self.ensure_vertices()?.iter().map(|v| v.point).collect(),
        })
    }

    fn face_tags_at(&self, face_idx: usize) -> &[String] {
        self.face_tags
            .as_deref()
            .and_then(|tags| tags.get(face_idx))
            .map_or(&[], Vec::as_slice)
    }

    /// Evaluate `expr` to a boolean selection mask over entities of `kind`.
    pub(in crate::backend) fn eval_mask(
        &mut self,
        expr: &SelectorExpr,
        kind: EntityKind,
    ) -> Result<Vec<bool>> {
        match expr {
            SelectorExpr::All => Ok(vec![true; self.entity_count(kind)?]),
            SelectorExpr::Where { predicate } => self.eval_predicate(predicate, kind),
            SelectorExpr::And { items } => {
                let n = self.entity_count(kind)?;
                let mut acc = vec![true; n];
                for item in items {
                    let m = self.eval_mask(item, kind)?;
                    for (keep, sub) in acc.iter_mut().zip(m) {
                        *keep &= sub;
                    }
                }
                Ok(acc)
            }
            SelectorExpr::Any { items } => {
                let n = self.entity_count(kind)?;
                let mut acc = vec![false; n];
                for item in items {
                    let m = self.eval_mask(item, kind)?;
                    for (keep, sub) in acc.iter_mut().zip(m) {
                        *keep |= sub;
                    }
                }
                Ok(acc)
            }
            SelectorExpr::Not { expr } => {
                let m = self.eval_mask(expr, kind)?;
                Ok(m.into_iter().map(|keep| !keep).collect())
            }
            SelectorExpr::Reduce { input, reduce } => {
                let mut mask = self.eval_mask(input, kind)?;
                if !mask.iter().any(|&k| k) {
                    return Ok(mask);
                }
                let centres = self.entity_centres(kind)?;
                apply_reduce(self.doc, &mut mask, &centres, reduce, self.id, self.label)?;
                Ok(mask)
            }
            SelectorExpr::Traverse {
                from,
                expect_from,
                step,
            } => self.eval_traverse(from, *expect_from, *step, kind),
        }
    }

    fn eval_predicate(&mut self, predicate: &Predicate, kind: EntityKind) -> Result<Vec<bool>> {
        match kind {
            EntityKind::Face => {
                self.ensure_faces();
                let faces = self.faces.as_deref().unwrap();
                match predicate {
                    Predicate::Surface { surface } => {
                        Ok(faces.iter().map(|f| f.surface_kind == Some(*surface)).collect())
                    }
                    Predicate::Facing { direction } => {
                        let wanted = resolve_direction_ref(self.doc, direction, self.id, self.label)?;
                        Ok(faces
                            .iter()
                            .map(|f| f.normal.is_some_and(|n| n.dot(wanted) >= PARALLEL_TOLERANCE))
                            .collect())
                    }
                    Predicate::Parallel { direction } => {
                        let wanted = resolve_direction_ref(self.doc, direction, self.id, self.label)?;
                        Ok(faces
                            .iter()
                            .map(|f| {
                                f.axis
                                    .is_some_and(|a| a.dot(wanted).abs() >= PARALLEL_TOLERANCE)
                            })
                            .collect())
                    }
                    Predicate::On { tags } => Ok(faces
                        .iter()
                        .map(|f| {
                            let carried = self.face_tags_at(f.index);
                            tags.iter().any(|wanted| carried.iter().any(|t| t == wanted))
                        })
                        .collect()),
                    other => bail!(
                        "node {} ({}) face selector cannot evaluate edge predicate {other:?}",
                        self.id,
                        self.label
                    ),
                }
            }
            EntityKind::Edge => {
                self.ensure_edges()?;
                let edges = self.edges.as_deref().unwrap();
                match predicate {
                    Predicate::GeneratedBy { tag } => {
                        let ids = self.generated_by.get(tag.as_str());
                        Ok(edges
                            .iter()
                            .map(|e| {
                                ids.is_some_and(|set| {
                                    e.edges.iter().all(|piece| set.contains(&piece.identity()))
                                })
                            })
                            .collect())
                    }
                    Predicate::Curve { curve } => Ok(edges
                        .iter()
                        .map(|e| match curve {
                            CurveKind::Line => e.curve == EdgeCurveKind::Line,
                            CurveKind::Circle => e.curve == EdgeCurveKind::Circle,
                            CurveKind::Spline => e.curve == EdgeCurveKind::Other,
                        })
                        .collect()),
                    Predicate::Role { role } => Ok(edges
                        .iter()
                        .map(|e| match role {
                            EdgeRole::Hole => is_hole_rim(e),
                            EdgeRole::Boundary => e.free,
                        })
                        .collect()),
                    Predicate::Facing { direction } => {
                        let wanted = resolve_direction_ref(self.doc, direction, self.id, self.label)?;
                        Ok(edges
                            .iter()
                            .map(|e| {
                                e.adjacent_faces
                                    .iter()
                                    .any(|face| face.normal.dot(wanted) >= PARALLEL_TOLERANCE)
                            })
                            .collect())
                    }
                    Predicate::Dihedral { dihedral } => {
                        Ok(edges.iter().map(|e| e.dihedral == Some(*dihedral)).collect())
                    }
                    Predicate::Parallel { direction } => {
                        let wanted = resolve_direction_ref(self.doc, direction, self.id, self.label)?;
                        Ok(edges
                            .iter()
                            .map(|e| {
                                e.direction
                                    .is_some_and(|d| d.dot(wanted).abs() >= PARALLEL_TOLERANCE)
                            })
                            .collect())
                    }
                    Predicate::LongerThan { min_mm } => {
                        Ok(edges.iter().map(|e| e.length >= *min_mm).collect())
                    }
                    Predicate::On { tags } => Ok(edges
                        .iter()
                        .map(|e| {
                            e.adjacent_faces.iter().any(|af| {
                                let carried = self.face_tags_at(af.face);
                                tags.iter().any(|wanted| carried.iter().any(|t| t == wanted))
                            })
                        })
                        .collect()),
                    Predicate::Between { tags: [a, b] } => Ok(edges
                        .iter()
                        .map(|e| {
                            let has = |af: &AdjacentFaceInfo, name: &str| {
                                self.face_tags_at(af.face).iter().any(|t| t == name)
                            };
                            e.adjacent_faces.iter().enumerate().any(|(i, first)| {
                                e.adjacent_faces
                                    .iter()
                                    .enumerate()
                                    .any(|(j, second)| i != j && has(first, a) && has(second, b))
                            })
                        })
                        .collect()),
                    Predicate::Surface { .. } => bail!(
                        "node {} ({}) edge selector cannot evaluate face surface predicate directly; use shape.faces({{ surface }}).edges()",
                        self.id,
                        self.label
                    ),
                }
            }
            EntityKind::Vertex => {
                self.ensure_vertices()?;
                let vertices = self.vertices.as_deref().unwrap();
                match predicate {
                    Predicate::On { tags } => Ok(vertices
                        .iter()
                        .map(|v| {
                            v.incident.iter().any(|edge| {
                                self.edge_face_map.face_indices(edge).into_iter().any(|fi| {
                                    let carried = self.face_tags_at(fi);
                                    tags.iter().any(|wanted| carried.iter().any(|t| t == wanted))
                                })
                            })
                        })
                        .collect()),
                    other => bail!(
                        "node {} ({}) vertex selector cannot evaluate predicate {other:?}",
                        self.id,
                        self.label
                    ),
                }
            }
        }
    }

    fn eval_traverse(
        &mut self,
        from: &SelectorExpr,
        expect_from: Option<EdgeExpectation>,
        step: Traversal,
        target_kind: EntityKind,
    ) -> Result<Vec<bool>> {
        let (source_kind, dest_kind, noun) = match step {
            Traversal::FaceEdges => (EntityKind::Face, EntityKind::Edge, "face"),
            Traversal::EdgeFaces => (EntityKind::Edge, EntityKind::Face, "edge"),
            Traversal::FaceVertices => (EntityKind::Face, EntityKind::Vertex, "face"),
            Traversal::VertexEdges => (EntityKind::Vertex, EntityKind::Edge, "vertex"),
        };
        if dest_kind != target_kind {
            bail!(
                "node {} ({}) selector traversal {step:?} produces {dest_kind:?}, not {target_kind:?}",
                self.id,
                self.label
            );
        }
        let source_mask = self.eval_mask(from, source_kind)?;
        let source_count = source_mask.iter().filter(|&&k| k).count();
        if source_count == 0 {
            bail!(
                "node {} ({}) face/entity selector in traversal matched no {noun}s. \
                 Inspect the part's topology and refine the selector.",
                self.id,
                self.label
            );
        }
        if let Some(expect) = expect_from {
            if let Some(failure) = expect.failure(source_count, noun) {
                let listing = match source_kind {
                    EntityKind::Face => {
                        let matched: Vec<&SelectableFace> = self
                            .ensure_faces()
                            .iter()
                            .zip(&source_mask)
                            .filter_map(|(f, &k)| k.then_some(f))
                            .collect();
                        let owned: Vec<SelectableFace> = matched
                            .into_iter()
                            .map(|f| SelectableFace {
                                index: f.index,
                                face: f.face.clone(),
                                centre: f.centre,
                                surface_kind: f.surface_kind,
                                normal: f.normal,
                                axis: f.axis,
                            })
                            .collect();
                        format!(" The faces matched:{}", list_faces(&owned, 12))
                    }
                    EntityKind::Edge => {
                        let edges = self.ensure_edges()?;
                        let mut out = String::from(" The edges matched, shortest first:");
                        let mut matched: Vec<&SelectableEdge> = edges
                            .iter()
                            .zip(&source_mask)
                            .filter_map(|(e, &k)| k.then_some(e))
                            .collect();
                        matched.sort_by(|a, b| a.length.total_cmp(&b.length));
                        for edge in matched.iter().take(12) {
                            out.push_str(&format!(
                                "\n  {:.2} mm at ({:.2}, {:.2}, {:.2})",
                                edge.length, edge.centre.x, edge.centre.y, edge.centre.z
                            ));
                        }
                        out
                    }
                    EntityKind::Vertex => String::new(),
                };
                bail!(
                    "node {} ({}) traversal selector {failure}. \
                     The model's topology changed; inspect the current geometry and update the selector or expectation.{listing}",
                    self.id,
                    self.label
                );
            }
        }

        match step {
            Traversal::FaceEdges => {
                let edges = self.ensure_edges()?;
                Ok(edges
                    .iter()
                    .map(|e| {
                        e.adjacent_faces
                            .iter()
                            .any(|af| source_mask.get(af.face).copied().unwrap_or(false))
                    })
                    .collect())
            }
            Traversal::EdgeFaces => {
                let face_count = self.ensure_faces().len();
                let edges = self.ensure_edges()?;
                let mut dest = vec![false; face_count];
                for (edge, &kept) in edges.iter().zip(&source_mask) {
                    if !kept {
                        continue;
                    }
                    for af in &edge.adjacent_faces {
                        if let Some(slot) = dest.get_mut(af.face) {
                            *slot = true;
                        }
                    }
                }
                Ok(dest)
            }
            Traversal::FaceVertices => {
                self.ensure_vertices()?;
                let vertices = self.vertices.as_deref().unwrap();
                Ok(vertices
                    .iter()
                    .map(|v| {
                        v.incident.iter().any(|edge| {
                            self.edge_face_map
                                .face_indices(edge)
                                .into_iter()
                                .any(|fi| source_mask.get(fi).copied().unwrap_or(false))
                        })
                    })
                    .collect())
            }
            Traversal::VertexEdges => {
                self.ensure_vertices()?;
                self.ensure_edges()?;
                let vertices = self.vertices.as_deref().unwrap();
                let edges = self.edges.as_deref().unwrap();
                let incident_ids: HashSet<Identity<'_>> = vertices
                    .iter()
                    .zip(&source_mask)
                    .filter(|(_, &k)| k)
                    .flat_map(|(v, _)| v.incident.iter().map(Edge::identity))
                    .collect();
                Ok(edges
                    .iter()
                    .map(|e| e.edges.iter().any(|p| incident_ids.contains(&p.identity())))
                    .collect())
            }
        }
    }
}

fn apply_reduce(
    doc: &Doc,
    mask: &mut [bool],
    centres: &[DVec3],
    reduce: &ReduceOp,
    id: NodeId,
    label: &str,
) -> Result<()> {
    match reduce {
        ReduceOp::Band {
            direction,
            origin,
            origin_frame,
            min,
            max,
        } => {
            let dir = resolve_direction_ref(doc, direction, id, label)?;
            let orig = match origin_frame {
                Some(fref) => resolve_frame(doc, fref, id, label)?.origin,
                None => DVec3::from_array(*origin),
            };
            for (keep, centre) in mask.iter_mut().zip(centres) {
                if !*keep {
                    continue;
                }
                let coord = (*centre - orig).dot(dir);
                *keep = coord >= *min - EXTREME_TOLERANCE_MM && coord <= *max + EXTREME_TOLERANCE_MM;
            }
        }
        ReduceOp::At { axes } => {
            let mut targets: Vec<(DVec3, f64)> = Vec::with_capacity(axes.len());
            for AxisExtreme { direction, extreme } in axes {
                let dir = resolve_direction_ref(doc, direction, id, label)?;
                let mut best = match extreme {
                    Extreme::Max => f64::NEG_INFINITY,
                    Extreme::Min => f64::INFINITY,
                };
                for (&keep, centre) in mask.iter().zip(centres) {
                    if !keep {
                        continue;
                    }
                    let proj = centre.dot(dir);
                    best = match extreme {
                        Extreme::Max => best.max(proj),
                        Extreme::Min => best.min(proj),
                    };
                }
                targets.push((dir, best));
            }
            for (keep, centre) in mask.iter_mut().zip(centres) {
                if !*keep {
                    continue;
                }
                *keep = targets
                    .iter()
                    .all(|&(dir, best)| (centre.dot(dir) - best).abs() <= EXTREME_TOLERANCE_MM);
            }
        }
        ReduceOp::Nearest { point, frame } => {
            let target = match frame {
                Some(fref) => {
                    let rf = resolve_frame(doc, fref, id, label)?;
                    rf.origin + rf.x * point[0] + rf.y * point[1] + rf.z * point[2]
                }
                None => DVec3::from_array(*point),
            };
            let mut best = f64::INFINITY;
            for (&keep, centre) in mask.iter().zip(centres) {
                if keep {
                    best = best.min(centre.distance(target));
                }
            }
            for (keep, centre) in mask.iter_mut().zip(centres) {
                if !*keep {
                    continue;
                }
                *keep = centre.distance(target) <= best + EXTREME_TOLERANCE_MM;
            }
        }
    }
    Ok(())
}
