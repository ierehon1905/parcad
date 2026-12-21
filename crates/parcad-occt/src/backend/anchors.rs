//! Propagated named anchors and shape frames carried on [`BuiltShape`],
//! plus worker-side anchor measurement merging and symbolic motion resolution.

use super::*;
use crate::protocol::{Motion, MotionSpec};
use parcad_core::graph::{Anchor, ANCHORS_MEASURED_PER_BODY};

/// An anchor or shape frame stored on a [`BuiltShape`] in its current world
/// coordinates. Axes are stored un-normalized after linear transforms so
/// non-uniform scaling reveals skew when read (matching JS `LocalAnchor`).
#[derive(Debug, Clone, Copy)]
pub(in crate::backend) struct KernelAnchor {
    pub(in crate::backend) origin: DVec3,
    pub(in crate::backend) x: DVec3,
    pub(in crate::backend) y: DVec3,
    pub(in crate::backend) z: DVec3,
}

impl KernelAnchor {
    pub(in crate::backend) const IDENTITY: Self = Self {
        origin: DVec3::ZERO,
        x: DVec3::X,
        y: DVec3::Y,
        z: DVec3::Z,
    };

    pub(in crate::backend) fn at(origin: DVec3) -> Self {
        Self { origin, ..Self::IDENTITY }
    }

    pub(in crate::backend) fn translated(self, by: DVec3) -> Self {
        Self { origin: self.origin + by, ..self }
    }

    pub(in crate::backend) fn transformed_rigid(self, rot: DMat3, shift: DVec3) -> Self {
        Self {
            origin: rot * self.origin + shift,
            x: rot * self.x,
            y: rot * self.y,
            z: rot * self.z,
        }
    }

    pub(in crate::backend) fn mirrored(self, unit_normal: DVec3, shift: DVec3) -> Self {
        let reflect = |v: DVec3| v - 2.0 * unit_normal.dot(v) * unit_normal;
        Self {
            origin: reflect(self.origin) + shift,
            x: reflect(self.x),
            y: reflect(self.y),
            z: reflect(self.z),
        }
    }

    pub(in crate::backend) fn scaled(self, factors: DVec3, shift: DVec3) -> Self {
        Self {
            origin: self.origin * factors + shift,
            x: self.x * factors,
            y: self.y * factors,
            z: self.z * factors,
        }
    }

    fn same(&self, other: &Self) -> bool {
        let eq = |a: DVec3, b: DVec3| (a - b).abs().max_element() < 1e-9;
        eq(self.origin, other.origin) && eq(self.x, other.x) && eq(self.z, other.z)
    }

    /// Normalize into a right-handed frame, refusing axes skewed by unequal scale.
    pub(in crate::backend) fn to_resolved_anchor(
        &self,
        name: &str,
        id: NodeId,
        label: &str,
    ) -> Result<ResolvedFrame> {
        let Some(x) = self.x.try_normalize() else {
            bail!("node {id} ({label}) anchor {name:?} has a degenerate x axis");
        };
        let Some(y) = self.y.try_normalize() else {
            bail!("node {id} ({label}) anchor {name:?} has a degenerate y axis");
        };
        let Some(z) = self.z.try_normalize() else {
            bail!("node {id} ({label}) anchor {name:?} has a degenerate z axis");
        };
        if x.dot(y).abs() > 1e-6 || y.dot(z).abs() > 1e-6 || z.dot(x).abs() > 1e-6 {
            bail!(
                "node {id} ({label}) anchor {name:?} was stretched by a scale with unequal factors, \
                 and its axes are no longer square to each other. Read it before the scale, or scale by one factor"
            );
        }
        Ok(ResolvedFrame {
            origin: self.origin,
            x,
            y: z.cross(x).normalize(),
            z,
            face: None,
        })
    }

    /// Gram-Schmidt right-handed frame matching `shape_frame()` in JS.
    pub(in crate::backend) fn to_shape_frame(&self) -> ResolvedFrame {
        let z = self.z.try_normalize().unwrap_or(DVec3::Z);
        let x0 = self.x - z * self.x.dot(z);
        let x = x0.try_normalize().unwrap_or_else(|| canonical_x_for_z(z));
        ResolvedFrame {
            origin: self.origin,
            x,
            y: z.cross(x).normalize(),
            z,
            face: None,
        }
    }
}

/// Propagated named anchors carried on a [`BuiltShape`], keyed by name with all
/// distinct poses encountered through unions/intersections.
#[derive(Debug, Clone, Default)]
pub(in crate::backend) struct KernelAnchors(pub(in crate::backend) BTreeMap<String, Vec<KernelAnchor>>);

impl KernelAnchors {
    pub(in crate::backend) fn transformed_rigid(self, rot: DMat3, shift: DVec3) -> Self {
        if self.0.is_empty() {
            return self;
        }
        Self(
            self.0
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().map(|a| a.transformed_rigid(rot, shift)).collect()))
                .collect(),
        )
    }

    pub(in crate::backend) fn mirrored(self, unit_normal: DVec3, shift: DVec3) -> Self {
        if self.0.is_empty() {
            return self;
        }
        Self(
            self.0
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().map(|a| a.mirrored(unit_normal, shift)).collect()))
                .collect(),
        )
    }

    pub(in crate::backend) fn scaled(self, factors: DVec3, shift: DVec3) -> Self {
        if self.0.is_empty() {
            return self;
        }
        Self(
            self.0
                .into_iter()
                .map(|(k, v)| (k, v.into_iter().map(|a| a.scaled(factors, shift)).collect()))
                .collect(),
        )
    }

    pub(in crate::backend) fn merge(&mut self, other: Self) {
        for (name, copies) in other.0 {
            let entry = self.0.entry(name).or_default();
            for copy in copies {
                if !entry.iter().any(|existing| existing.same(&copy)) {
                    entry.push(copy);
                }
            }
        }
    }

    pub(in crate::backend) fn merged(sets: impl IntoIterator<Item = Self>) -> Self {
        let mut acc = Self::default();
        for set in sets {
            acc.merge(set);
        }
        acc
    }

    pub(in crate::backend) fn define(mut self, name: String, anchor: KernelAnchor) -> Self {
        self.0.insert(name, vec![anchor]);
        self
    }

    pub(in crate::backend) fn resolve(&self, name: &str, id: NodeId, label: &str) -> Result<ResolvedFrame> {
        let Some(copies) = self.0.get(name) else {
            if self.0.is_empty() {
                bail!("node {id} ({label}) reads anchor {name:?}, and this shape carries no anchors");
            }
            let known: Vec<String> = self.0.keys().map(|k| format!("{k:?}")).collect();
            bail!(
                "node {id} ({label}) reads anchor {name:?}, which this shape does not carry; its anchors are {}",
                known.join(", ")
            );
        };
        if copies.len() > 1 {
            let locs: Vec<String> = copies
                .iter()
                .map(|c| format!("[{:.3}, {:.3}, {:.3}]", c.origin.x, c.origin.y, c.origin.z))
                .collect();
            bail!(
                "node {id} ({label}) reads anchor {name:?}, which belongs to {} shapes this one is made of, at {}; \
                 read it before combining them, or declare each under its own name",
                copies.len(),
                locs.join(", ")
            );
        }
        copies[0].to_resolved_anchor(name, id, label)
    }

    /// Valid, unambiguous, orthogonal anchors carried on a finished body, for
    /// surface-contact measurement in `serve.rs`.
    pub(in crate::backend) fn to_measured_anchors(&self, body: Option<&str>) -> Vec<Anchor> {
        self.0
            .iter()
            .filter_map(|(name, copies)| {
                if copies.len() != 1 {
                    return None;
                }
                let resolved = copies[0].to_resolved_anchor(name, 0, "").ok()?;
                Some(Anchor {
                    name: name.clone(),
                    body: body.map(str::to_owned),
                    origin: V3 { x: resolved.origin.x, y: resolved.origin.y, z: resolved.origin.z },
                    z: V3 { x: resolved.z.x, y: resolved.z.y, z: resolved.z.z },
                })
            })
            .collect()
    }
}

/// Resolve any symbolic [`FrameRef`] carried on [`MotionSpec::frame`] into
/// concrete world axis and origin before handing specs to the motion sweeper.
pub fn resolve_motion_specs(doc: &Doc, specs: &[MotionSpec]) -> Result<Vec<MotionSpec>> {
    specs
        .iter()
        .map(|spec| {
            let Some(frame_ref) = &spec.frame else {
                return Ok(spec.clone());
            };
            let rf = resolve_frame(doc, frame_ref, doc.root, "motion check")?;
            let motion = match spec.motion {
                Motion::Turn { degrees, .. } => Motion::Turn {
                    axis: rf.z.to_array(),
                    at: rf.origin.to_array(),
                    degrees,
                },
                Motion::Slide { mm, .. } => Motion::Slide {
                    direction: rf.z.to_array(),
                    mm,
                },
            };
            Ok(MotionSpec {
                body: spec.body.clone(),
                motion,
                frame: None,
                against: spec.against.clone(),
                reading: spec.reading,
            })
        })
        .collect()
}

/// Combine static document anchors with kernel-propagated anchors carried on
/// `part`, applying the per-body measurement cap ([`ANCHORS_MEASURED_PER_BODY`]).
pub fn anchors_to_measure(doc: &Doc, part: &BuiltPart) -> (Vec<Anchor>, usize) {
    let mut all: Vec<Anchor> = doc.anchors.clone();
    let mut seen: HashSet<(Option<String>, String)> = all
        .iter()
        .map(|a| (a.body.clone(), a.name.clone()))
        .collect();
    for anchor in &part.anchors {
        if seen.insert((anchor.body.clone(), anchor.name.clone())) {
            all.push(anchor.clone());
        }
    }
    let mut per_body: HashMap<Option<String>, usize> = HashMap::new();
    let mut unmeasured = 0usize;
    let measured = all
        .into_iter()
        .filter(|anchor| {
            let count = per_body.entry(anchor.body.clone()).or_default();
            *count += 1;
            let keep = *count <= ANCHORS_MEASURED_PER_BODY;
            unmeasured += usize::from(!keep);
            keep
        })
        .collect();
    (measured, unmeasured)
}
