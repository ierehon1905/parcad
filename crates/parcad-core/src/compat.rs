//! Single backward-compatibility normalization boundary for selectors.
//!
//! Legacy compact directional strings (`">Z and |X"`), legacy v1 `EdgeQuery`
//! objects (`adjacentTo: { faceNormal }`, etc.), v2 query objects (`facing`,
//! `any`, `in`, `band`, `nearest`), and face-to-edge traversals all normalize
//! here into the single unified [`SelectorExpr`] AST before `parcad-occt` ever
//! evaluates them.
//!
//! Pipeline order for every query object:
//! 1. Base set (`All`, or `Traverse(FaceEdges)` for `faces().edges(...)`)
//! 2. Atomic filter predicates (`Where`) combined via `And`
//! 3. Set algebra (`Any`, `Not`)
//! 4. Scoped reductions (`Band`, then `At`, then `Nearest`), ALWAYS computed
//!    over the surviving set — fixing the legacy `not + at` global-extrema bug.
//!
//! Legacy compact directional strings (`">Z and |X"`) keep their exact
//! historical semantics by lowering each `>`/`<` term as `Reduce(All, At)`
//! intersected with any `|` `Parallel` terms via `And`.

use anyhow::{anyhow, bail, Result};

use crate::selectors::{
    parse_edge_selector, parse_vertex_selector, AxisBands, AxisDirection, AxisExtreme,
    DirectionRef, EdgeExtrema, EdgeQuery, EdgeSelector, EdgeSelectorTerm, Extreme, FaceQuery,
    FaceSelector, Predicate, ReduceOp, SelectorExpr, SelectorFrameRef, Traversal, VertexQuery,
    VertexSelector,
};

/// Lower any authored [`EdgeSelector`] (compact string, v1/v2 query,
/// face-to-edge traversal, or direct AST) into the single [`SelectorExpr`].
pub fn lower_edge_selector(selector: &EdgeSelector) -> Result<SelectorExpr> {
    lower_edge_selector_on(selector, None, None)
}

/// Lower any authored [`FaceSelector`] into the single [`SelectorExpr`].
pub fn lower_face_selector(selector: &FaceSelector) -> Result<SelectorExpr> {
    match selector {
        FaceSelector::Expr(expr) => {
            expr.validate().map_err(|e| anyhow!(e))?;
            Ok(expr.clone())
        }
        FaceSelector::Query(query) => lower_face_query(query, None),
    }
}

/// Lower any authored [`VertexSelector`] into the single [`SelectorExpr`].
pub fn lower_vertex_selector(selector: &VertexSelector) -> Result<SelectorExpr> {
    match selector {
        VertexSelector::Directional(source) => lower_compact_vertex(source),
        VertexSelector::Expr(expr) => {
            expr.validate().map_err(|e| anyhow!(e))?;
            Ok(expr.clone())
        }
        VertexSelector::Query(query) => lower_vertex_query(query, None),
    }
}

/// Lower a compact directional edge string (`">Z and >Y and |X"`) into
/// [`SelectorExpr`], preserving legacy document-global extrema semantics.
pub fn lower_compact_edge(source: &str) -> Result<SelectorExpr> {
    let terms = parse_edge_selector(source)
        .map_err(|e| anyhow!("invalid edge selector {source:?}: {e}"))?;
    let mut extrema: Vec<AxisExtreme> = Vec::new();
    let mut parallels: Vec<SelectorExpr> = Vec::new();
    for term in terms {
        match term {
            EdgeSelectorTerm::Max(axis) => extrema.push(AxisExtreme {
                direction: DirectionRef::Cardinal(axis.positive()),
                extreme: Extreme::Max,
            }),
            EdgeSelectorTerm::Min(axis) => extrema.push(AxisExtreme {
                direction: DirectionRef::Cardinal(axis.positive()),
                extreme: Extreme::Min,
            }),
            EdgeSelectorTerm::Parallel(axis) => parallels.push(SelectorExpr::Where {
                predicate: Predicate::Parallel {
                    direction: DirectionRef::Cardinal(axis.positive()),
                },
            }),
        }
    }
    let mut items = Vec::new();
    if !extrema.is_empty() {
        items.push(SelectorExpr::Reduce {
            input: Box::new(SelectorExpr::All),
            reduce: ReduceOp::At { axes: extrema },
        });
    }
    items.extend(parallels);
    Ok(intersect_all(items))
}

/// Lower a compact directional vertex string (`">X and >Y and >Z"`) into
/// [`SelectorExpr`].
pub fn lower_compact_vertex(source: &str) -> Result<SelectorExpr> {
    let terms = parse_vertex_selector(source)
        .map_err(|e| anyhow!("invalid vertex selector {source:?}: {e}"))?;
    let axes: Vec<AxisExtreme> = terms
        .into_iter()
        .filter_map(|term| match term {
            EdgeSelectorTerm::Max(axis) => Some(AxisExtreme {
                direction: DirectionRef::Cardinal(axis.positive()),
                extreme: Extreme::Max,
            }),
            EdgeSelectorTerm::Min(axis) => Some(AxisExtreme {
                direction: DirectionRef::Cardinal(axis.positive()),
                extreme: Extreme::Min,
            }),
            EdgeSelectorTerm::Parallel(_) => None,
        })
        .collect();
    Ok(SelectorExpr::Reduce {
        input: Box::new(SelectorExpr::All),
        reduce: ReduceOp::At { axes },
    })
}

fn lower_edge_selector_on(
    selector: &EdgeSelector,
    base: Option<SelectorExpr>,
    ambient_frame: Option<&SelectorFrameRef>,
) -> Result<SelectorExpr> {
    match selector {
        EdgeSelector::Directional(source) => {
            let expr = lower_compact_edge(source)?;
            Ok(match base {
                Some(b) => intersect_all(vec![b, expr]),
                None => expr,
            })
        }
        EdgeSelector::Expr(expr) => {
            expr.validate().map_err(|e| anyhow!(e))?;
            Ok(match base {
                Some(b) => intersect_all(vec![b, expr.clone()]),
                None => expr.clone(),
            })
        }
        EdgeSelector::FromFaces {
            faces,
            expect_faces,
            edges,
        } => {
            let face_expr = lower_face_selector(faces)?;
            let traversed = SelectorExpr::Traverse {
                from: Box::new(face_expr),
                expect_from: *expect_faces,
                step: Traversal::FaceEdges,
            };
            let combined_base = match base {
                Some(b) => intersect_all(vec![b, traversed]),
                None => traversed,
            };
            match edges {
                None => Ok(combined_base),
                Some(inner) => lower_edge_selector_on(inner, Some(combined_base), ambient_frame),
            }
        }
        EdgeSelector::Query(query) => lower_edge_query(query, base, ambient_frame),
    }
}

/// Lower an [`EdgeQuery`] (v1 or v2) into [`SelectorExpr`], optionally scoped
/// to an existing `base` set (such as edges traversed from `faces()`) and an
/// inherited `ambient_frame` (from enclosing `in: frame`).
pub fn lower_edge_query(
    query: &EdgeQuery,
    base: Option<SelectorExpr>,
    ambient_frame: Option<&SelectorFrameRef>,
) -> Result<SelectorExpr> {
    if query.is_empty() {
        bail!(
            "empty edge query; specify generatedBy, curve, role, facing, adjacentTo, at, band, nearest, dihedral, parallel, longerThan, on, between, any, or not"
        );
    }
    query.validate().map_err(|e| anyhow!(e))?;
    let frame = query.in_frame.as_ref().or(ambient_frame);
    if let Some(f) = frame {
        f.validate().map_err(|e| anyhow!(e))?;
    }

    let child_base = base.as_ref().map(without_expect_from);

    // 1. Base set + atomic filter predicates.
    let mut terms: Vec<SelectorExpr> = Vec::new();
    if let Some(b) = base {
        terms.push(b);
    }
    if let Some(on) = &query.on {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::On {
                tags: on.iter().map(str::to_owned).collect(),
            },
        });
    }
    if let Some(between) = &query.between {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Between {
                tags: between.clone(),
            },
        });
    }
    if let Some(tag) = &query.generated_by {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::GeneratedBy { tag: tag.clone() },
        });
    }
    if let Some(curve) = query.curve {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Curve { curve },
        });
    }
    if let Some(role) = query.role {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Role { role },
        });
    }
    if let Some(facing) = &query.facing {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Facing {
                direction: facing.scoped_in(frame),
            },
        });
    }
    if let Some(adjacent) = query.adjacent_to {
        // Legacy v1 `adjacentTo: { faceNormal }` lowers to the exact same `Facing` predicate.
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Facing {
                direction: DirectionRef::Cardinal(adjacent.face_normal).scoped_in(frame),
            },
        });
    }
    if let Some(dihedral) = query.dihedral {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Dihedral { dihedral },
        });
    }
    if let Some(parallel) = &query.parallel {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Parallel {
                direction: parallel.to_direction_ref(frame),
            },
        });
    }
    if let Some(min_mm) = query.longer_than {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::LongerThan { min_mm },
        });
    }

    // 2. Set algebra: `any` (OR) and `not` (difference).
    if let Some(branches) = &query.any {
        let items = branches
            .iter()
            .map(|branch| lower_edge_query(branch, child_base.clone(), frame))
            .collect::<Result<Vec<_>>>()?;
        terms.push(if items.len() == 1 {
            items.into_iter().next().unwrap()
        } else {
            SelectorExpr::Any { items }
        });
    }
    if let Some(not) = &query.not {
        let excluded = lower_edge_query(not, child_base, frame)?;
        terms.push(SelectorExpr::Not {
            expr: Box::new(excluded),
        });
    }

    let mut expr = if terms.is_empty() {
        SelectorExpr::All
    } else {
        intersect_all(terms)
    };

    // 3. Scoped reductions ALWAYS run over the surviving set.
    expr = apply_reductions(expr, query.band.as_ref(), query.at.as_ref(), query.nearest, frame)?;
    expr.validate().map_err(|e| anyhow!(e))?;
    Ok(expr)
}

/// Lower a [`FaceQuery`] into [`SelectorExpr`].
pub fn lower_face_query(
    query: &FaceQuery,
    ambient_frame: Option<&SelectorFrameRef>,
) -> Result<SelectorExpr> {
    if query.is_empty() {
        bail!(
            "empty face query; specify surface, facing, parallel, on, at, band, nearest, any, or not"
        );
    }
    let frame = query.in_frame.as_ref().or(ambient_frame);
    if let Some(f) = frame {
        f.validate().map_err(|e| anyhow!(e))?;
    }

    let mut terms: Vec<SelectorExpr> = Vec::new();
    if let Some(surface) = query.surface {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Surface { surface },
        });
    }
    if let Some(facing) = &query.facing {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Facing {
                direction: facing.scoped_in(frame),
            },
        });
    }
    if let Some(parallel) = &query.parallel {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::Parallel {
                direction: parallel.to_direction_ref(frame),
            },
        });
    }
    if let Some(on) = &query.on {
        terms.push(SelectorExpr::Where {
            predicate: Predicate::On {
                tags: on.iter().map(str::to_owned).collect(),
            },
        });
    }
    if let Some(branches) = &query.any {
        if branches.is_empty() {
            bail!("a face query's any is empty; give at least one branch query");
        }
        let items = branches
            .iter()
            .map(|branch| lower_face_query(branch, frame))
            .collect::<Result<Vec<_>>>()?;
        terms.push(if items.len() == 1 {
            items.into_iter().next().unwrap()
        } else {
            SelectorExpr::Any { items }
        });
    }
    if let Some(not) = &query.not {
        if not.not.is_some() {
            bail!(
                "a face query's not holds another not; one level is all there is, and two \
                 negations are a positive term — say that instead"
            );
        }
        let excluded = lower_face_query(not, frame)?;
        terms.push(SelectorExpr::Not {
            expr: Box::new(excluded),
        });
    }

    let mut expr = if terms.is_empty() {
        SelectorExpr::All
    } else {
        intersect_all(terms)
    };
    expr = apply_reductions(expr, query.band.as_ref(), query.at.as_ref(), query.nearest, frame)?;
    expr.validate().map_err(|e| anyhow!(e))?;
    Ok(expr)
}

/// Lower a [`VertexQuery`] into [`SelectorExpr`].
pub fn lower_vertex_query(
    query: &VertexQuery,
    ambient_frame: Option<&SelectorFrameRef>,
) -> Result<SelectorExpr> {
    if query.is_empty() {
        bail!("empty vertex query; specify at, band, nearest, any, or not");
    }
    let frame = query.in_frame.as_ref().or(ambient_frame);
    if let Some(f) = frame {
        f.validate().map_err(|e| anyhow!(e))?;
    }

    let mut terms: Vec<SelectorExpr> = Vec::new();
    if let Some(branches) = &query.any {
        if branches.is_empty() {
            bail!("a vertex query's any is empty; give at least one branch query");
        }
        let items = branches
            .iter()
            .map(|branch| lower_vertex_query(branch, frame))
            .collect::<Result<Vec<_>>>()?;
        terms.push(if items.len() == 1 {
            items.into_iter().next().unwrap()
        } else {
            SelectorExpr::Any { items }
        });
    }
    if let Some(not) = &query.not {
        if not.not.is_some() {
            bail!(
                "a vertex query's not holds another not; one level is all there is, and two \
                 negations are a positive term — say that instead"
            );
        }
        let excluded = lower_vertex_query(not, frame)?;
        terms.push(SelectorExpr::Not {
            expr: Box::new(excluded),
        });
    }

    let mut expr = if terms.is_empty() {
        SelectorExpr::All
    } else {
        intersect_all(terms)
    };
    expr = apply_reductions(expr, query.band.as_ref(), query.at.as_ref(), query.nearest, frame)?;
    expr.validate().map_err(|e| anyhow!(e))?;
    Ok(expr)
}

fn apply_reductions(
    mut expr: SelectorExpr,
    band: Option<&AxisBands>,
    at: Option<&EdgeExtrema>,
    nearest: Option<[f64; 3]>,
    frame: Option<&SelectorFrameRef>,
) -> Result<SelectorExpr> {
    let literal = frame.and_then(SelectorFrameRef::as_literal);
    let symbolic = match frame {
        Some(SelectorFrameRef::Ref(f)) if f.as_selector_frame().is_none() => Some(f.clone()),
        _ => None,
    };

    // 1. Coordinate bands narrow the surviving set before extrema/nearest.
    if let Some(bands) = band {
        let origin = literal.map_or([0.0, 0.0, 0.0], |f| f.origin);
        for (axis, range) in [
            (AxisDirection::PosX, bands.x),
            (AxisDirection::PosY, bands.y),
            (AxisDirection::PosZ, bands.z),
        ] {
            if let Some([min, max]) = range {
                expr = SelectorExpr::Reduce {
                    input: Box::new(expr),
                    reduce: ReduceOp::Band {
                        direction: DirectionRef::Cardinal(axis).scoped_in(frame),
                        origin,
                        origin_frame: symbolic.clone(),
                        min,
                        max,
                    },
                };
            }
        }
    }

    // 2. Extrema (`at`) ALWAYS compute over the surviving set.
    if let Some(extrema) = at {
        let mut axes = Vec::new();
        for (axis, extreme) in [
            (AxisDirection::PosX, extrema.x),
            (AxisDirection::PosY, extrema.y),
            (AxisDirection::PosZ, extrema.z),
        ] {
            if let Some(extreme) = extreme {
                axes.push(AxisExtreme {
                    direction: DirectionRef::Cardinal(axis).scoped_in(frame),
                    extreme,
                });
            }
        }
        if !axes.is_empty() {
            expr = SelectorExpr::Reduce {
                input: Box::new(expr),
                reduce: ReduceOp::At { axes },
            };
        }
    }

    // 3. `nearest` computes minimum distance over the surviving set.
    if let Some(pt) = nearest {
        let (point, nearest_frame) = match (&literal, &symbolic) {
            (Some(f), _) => (f.world_point(pt), None),
            (None, Some(sym)) => (pt, Some(sym.clone())),
            (None, None) => (pt, None),
        };
        expr = SelectorExpr::Reduce {
            input: Box::new(expr),
            reduce: ReduceOp::Nearest {
                point,
                frame: nearest_frame,
            },
        };
    }

    Ok(expr)
}

fn intersect_all(mut items: Vec<SelectorExpr>) -> SelectorExpr {
    match items.len() {
        0 => SelectorExpr::All,
        1 => items.pop().unwrap(),
        _ => SelectorExpr::And { items },
    }
}

fn without_expect_from(expr: &SelectorExpr) -> SelectorExpr {
    match expr {
        SelectorExpr::Traverse { from, step, .. } => SelectorExpr::Traverse {
            from: from.clone(),
            expect_from: None,
            step: *step,
        },
        other => other.clone(),
    }
}
