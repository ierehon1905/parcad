//! A part's variants, compared: what tells one from another in the words an
//! author uses, whether a body is the same part in each, and whether an edit
//! moved anything in any of them.
//!
//! Two builds of a body are compared face by face and edge by edge, not by
//! their totals: four holes turned on their circle leave the size, the volume,
//! the centroid and every count as they were. docs/DEV_GOTCHAS.md, "Two bodies
//! with one volume, one size and one centroid".

use crate::{round_mm, round_point, Evaluated};
use serde::Deserialize;
use std::collections::BTreeMap;

/// A body that moves, or a face of it, by less than this is where it was, mm.
pub const UNMOVED_MM: f64 = 1e-3;
/// And a direction within this of another is the same, radians.
const ALIGNED: f64 = 1e-5;

/// What a part's `partParams` declares of its variants, worked out in the
/// script that ran. Beside the graph and never in it, as its holes are.
#[derive(Debug, Clone, Deserialize)]
pub struct Declared {
    /// The variant the part opens as.
    pub default: String,
    /// The one this script's graph is.
    pub built: String,
    /// Every one, the default first.
    pub variants: Vec<DeclaredVariant>,
    /// The bodies this variant's `sameInEvery` checks name.
    #[serde(default)]
    pub same_in_every: Vec<SameInEvery>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DeclaredVariant {
    pub name: String,
    /// The parameters that differ between the variants, worked out.
    #[serde(default)]
    pub params: serde_json::Map<String, serde_json::Value>,
}

/// One body of a `sameInEvery` check.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct SameInEvery {
    pub body: String,
    #[serde(default)]
    pub in_place: bool,
    #[serde(default)]
    pub why: Option<String>,
}

impl Declared {
    pub fn names(&self) -> Vec<String> {
        self.variants.iter().map(|variant| variant.name.clone()).collect()
    }

    /// The declared spelling of `asked`, `default` included, or why there is none.
    pub fn find(&self, asked: &str) -> Result<&DeclaredVariant, String> {
        if asked == "default" {
            return Ok(&self.variants[0]);
        }
        self.variants.iter().find(|variant| variant.name == asked).ok_or_else(|| {
            let close = self.variants.iter().find(|variant| variant.name.eq_ignore_ascii_case(asked.trim()));
            let meant = close.map(|variant| format!("; write {:?}", variant.name)).unwrap_or_default();
            format!("this part has no variant {asked:?}{meant}; its variants are {}", quoted(&self.names()))
        })
    }
}

/// Names as a sentence lists them, each quoted.
pub fn quoted<S: AsRef<str>>(names: &[S]) -> String {
    names.iter().map(|name| format!("{:?}", name.as_ref())).collect::<Vec<_>>().join(", ")
}

/// One face, as far as two builds of it are told apart.
#[derive(Debug, Clone, PartialEq)]
struct Face {
    kind: String,
    area: f64,
    at: [f64; 3],
    /// A plane's outward normal; the axis of anything turned, which either end may name.
    direction: Option<[f64; 3]>,
    radius: Option<f64>,
    /// Nearest first. They say nothing of the shape, and the checks read them.
    tags: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
struct Edge {
    length: f64,
    at: [f64; 3],
}

/// What one built body is, as far as two builds of it are compared.
#[derive(Debug, Clone)]
pub struct BodyShape {
    /// Empty for a part in one shape.
    pub name: String,
    /// A digest of the graph it was built from, where the caller has one: two
    /// bodies of one graph are one, and are not compared.
    pub key: Option<String>,
    pub size: [f64; 3],
    pub volume_mm3: Option<f64>,
    centroid: [f64; 3],
    faces: Vec<Face>,
    edges: Vec<Edge>,
}

/// A rigid move that takes every face and edge of one body onto another's.
#[derive(Debug, Clone, PartialEq)]
pub struct Motion {
    /// How far its centroid went.
    pub by_mm: [f64; 3],
    /// How far it turned, degrees, and about which direction; 0 for a slide.
    pub turned_deg: f64,
    pub about: [f64; 3],
}

/// How one build of a body differs from another.
#[derive(Debug, Clone, PartialEq)]
pub enum Difference {
    /// Every face and edge is where it was, within [`UNMOVED_MM`].
    Same,
    /// One body somewhere else: see [`Motion`].
    Moved(Motion),
    /// Another shape.
    Reshaped(Reshaped),
}

/// What of a body is not as it was.
#[derive(Debug, Clone, PartialEq)]
pub struct Reshaped {
    /// Faces of the second build with no counterpart in the first, of how many.
    pub faces: usize,
    pub of: usize,
    /// The largest of them, or of the first build's where the second only lost some: where and on which tag.
    pub at: Option<[f64; 3]>,
    pub tag: Option<String>,
    pub size: Option<[[f64; 3]; 2]>,
    pub volume_mm3: Option<[f64; 2]>,
}

/// The bodies of an evaluated part, references included, as two builds compare them.
pub fn shapes(evaluated: &Evaluated) -> Vec<BodyShape> {
    let snapshot = &evaluated.snapshot;
    let mut shapes: Vec<BodyShape> = if snapshot.named_bodies.is_empty() {
        vec![BodyShape {
            name: String::new(),
            key: None,
            size: snapshot.size,
            volume_mm3: snapshot.volume_mm3,
            centroid: snapshot.centroid,
            faces: Vec::new(),
            edges: Vec::new(),
        }]
    } else {
        snapshot
            .named_bodies
            .iter()
            .map(|body| BodyShape {
                name: body.name.clone(),
                key: None,
                size: body.size,
                volume_mm3: body.volume_mm3,
                centroid: body.centroid,
                faces: Vec::new(),
                edges: Vec::new(),
            })
            .collect()
    };
    let index: BTreeMap<String, usize> = shapes.iter().enumerate().map(|(i, shape)| (shape.name.clone(), i)).collect();
    let of = |body: &Option<String>| index.get(body.as_deref().unwrap_or_default()).copied();
    for face in &evaluated.faces {
        let Some(i) = of(&face.body) else { continue };
        shapes[i].faces.push(Face {
            kind: face.surface.kind.clone(),
            area: face.area_mm2,
            at: face.centroid,
            direction: face.surface.direction,
            radius: face.surface.radius,
            tags: face.tags.clone(),
        });
    }
    for edge in &evaluated.edges {
        let Some(i) = of(&edge.body) else { continue };
        shapes[i].edges.push(Edge { length: f64::from(edge.length_mm), at: edge.center.map(f64::from) });
    }
    shapes
}

impl BodyShape {
    /// Without the figures a build that only draws reads off its mesh, which
    /// two builds of one body need not agree on.
    pub fn without_totals(self) -> BodyShape {
        BodyShape { volume_mm3: None, ..self }
    }

    /// About what keeping this takes, for a host that bounds what it keeps.
    pub fn bytes(&self) -> usize {
        let of_face = |face: &Face| std::mem::size_of::<Face>() + face.kind.len() + face.tags.iter().map(|tag| tag.len() + std::mem::size_of::<String>()).sum::<usize>();
        std::mem::size_of::<BodyShape>() + self.name.len() + self.faces.iter().map(of_face).sum::<usize>() + self.edges.len() * std::mem::size_of::<Edge>()
    }

    /// Whether every face of `after`, the same shape in the same place, carries
    /// the tags this one's does there: what a `feature` check reads.
    fn tagged_as(&self, after: &BodyShape) -> bool {
        if self.key.is_some() && self.key == after.key {
            return true;
        }
        let mut free: Vec<&Face> = after.faces.iter().collect();
        self.faces.iter().all(|face| {
            let same = |other: &&Face| face.kind == other.kind && face.tags == other.tags && apart(face.at, other.at) <= UNMOVED_MM && same_amount(face.area, other.area);
            free.iter().position(same).map(|i| free.swap_remove(i)).is_some()
        })
    }

    /// How `after` differs from this body.
    pub fn against(&self, after: &BodyShape) -> Difference {
        if self.key.is_some() && self.key == after.key {
            return Difference::Same;
        }
        let still = |p: [f64; 3]| p;
        let (lost, gained) = unmatched(self, after, &still, &still, false).unwrap_or_default();
        // No face on either side is nothing compared: then the extent has to agree.
        let compared = !self.faces.is_empty() || (apart(self.size, after.size) <= UNMOVED_MM && apart(self.centroid, after.centroid) <= UNMOVED_MM);
        if compared && lost.is_empty() && gained.is_empty() && edges_match(self, after, &still) {
            return Difference::Same;
        }
        if let Some(motion) = moved(self, after) {
            return Difference::Moved(motion);
        }
        let largest = |faces: &[&Face]| faces.iter().max_by(|a, b| a.area.total_cmp(&b.area)).map(|face| (round_point(face.at), face.tags.first().cloned()));
        let (at, tag) = largest(&gained).or_else(|| largest(&lost)).map_or((None, None), |(at, tag)| (Some(at), tag));
        let resized = self.size.iter().zip(after.size).any(|(a, b)| (a - b).abs() > UNMOVED_MM);
        Difference::Reshaped(Reshaped {
            faces: gained.len(),
            of: after.faces.len(),
            at,
            tag,
            size: resized.then_some([self.size, after.size]),
            volume_mm3: self.volume_mm3.zip(after.volume_mm3).filter(|(a, b)| !same_amount(*a, *b)).map(|(a, b)| [a, b]),
        })
    }
}

/// Two areas or volumes of one thing measured twice.
fn same_amount(a: f64, b: f64) -> bool {
    (a - b).abs() <= UNMOVED_MM + 1e-6 * a.abs().max(b.abs())
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    Vec3(a).distance(Vec3(b))
}

/// As much of a vector as this comparison needs; the crate carries no linear algebra.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Vec3([f64; 3]);

impl Vec3 {
    fn sub(self, o: Vec3) -> Vec3 {
        Vec3([self.0[0] - o.0[0], self.0[1] - o.0[1], self.0[2] - o.0[2]])
    }
    fn dot(self, o: Vec3) -> f64 {
        self.0[0] * o.0[0] + self.0[1] * o.0[1] + self.0[2] * o.0[2]
    }
    fn cross(self, o: Vec3) -> Vec3 {
        let ([a, b, c], [x, y, z]) = (self.0, o.0);
        Vec3([b * z - c * y, c * x - a * z, a * y - b * x])
    }
    fn length(self) -> f64 {
        self.dot(self).sqrt()
    }
    fn distance(self, o: Vec3) -> f64 {
        self.sub(o).length()
    }
    fn scaled(self, s: f64) -> Vec3 {
        Vec3(self.0.map(|v| v * s))
    }
    fn unit(self) -> Vec3 {
        self.scaled(1.0 / self.length())
    }
}

/// The faces of `before` with no counterpart in `after` once `place` and
/// `turn` have moved it, and those of `after` with none in `before`; `None`
/// at the first one when `all_or_none`.
fn unmatched<'a>(
    before: &'a BodyShape,
    after: &'a BodyShape,
    place: &dyn Fn([f64; 3]) -> [f64; 3],
    turn: &dyn Fn([f64; 3]) -> [f64; 3],
    all_or_none: bool,
) -> Option<(Vec<&'a Face>, Vec<&'a Face>)> {
    let mut free: Vec<&Face> = after.faces.iter().collect();
    let mut lost = Vec::new();
    for face in &before.faces {
        let at = place(face.at);
        let direction = face.direction.map(turn);
        let found = free.iter().position(|other| {
            face.kind == other.kind
                && same_amount(face.area, other.area)
                && apart(at, other.at) <= UNMOVED_MM
                && same_radius(face, other)
                && same_direction(&face.kind, direction, other.direction)
        });
        match found {
            Some(i) => {
                free.swap_remove(i);
            }
            None if all_or_none => return None,
            None => lost.push(face),
        }
    }
    Some((lost, free))
}

fn same_radius(a: &Face, b: &Face) -> bool {
    match (a.radius, b.radius) {
        (Some(a), Some(b)) => (a - b).abs() <= UNMOVED_MM,
        (a, b) => a.is_none() == b.is_none(),
    }
}

fn same_direction(kind: &str, a: Option<[f64; 3]>, b: Option<[f64; 3]>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            let off = apart(a, b);
            // An axis has no front: one cylinder can be drawn either way along its own.
            let either_end = kind != "plane" && apart(a, b.map(|v| -v)) <= ALIGNED;
            off <= ALIGNED || either_end
        }
        (a, b) => a.is_none() == b.is_none(),
    }
}

/// Whether every edge has its counterpart. An edge's middle is an average of
/// its samples, kept in single precision, so it is held to ten times the faces'.
fn edges_match(before: &BodyShape, after: &BodyShape, place: &dyn Fn([f64; 3]) -> [f64; 3]) -> bool {
    if before.edges.len() != after.edges.len() {
        return false;
    }
    let mut free: Vec<&Edge> = after.edges.iter().collect();
    before.edges.iter().all(|edge| {
        let at = place(edge.at);
        let found = free.iter().position(|other| (edge.length - other.length).abs() <= 10.0 * UNMOVED_MM && apart(at, other.at) <= 10.0 * UNMOVED_MM);
        found.map(|i| free.swap_remove(i)).is_some()
    })
}

/// A body whose faces are one set, each written as what no rigid move changes.
fn class(face: &Face) -> (String, i64, i64) {
    let coarse = |v: f64| (v * 100.0).round() as i64;
    (face.kind.clone(), coarse(face.area), coarse(face.radius.unwrap_or(-1.0)))
}

/// How many ways of laying one body on the other are tried: a body of many
/// alike faces has many, and one that needs more is called another shape.
const PLACEMENTS_TRIED: usize = 400;

/// The rigid move that takes `before` onto `after`, if one does: found on
/// three points of the body and then held to every face and edge of it.
fn moved(before: &BodyShape, after: &BodyShape) -> Option<Motion> {
    let same_count = before.faces.len() == after.faces.len() && before.edges.len() == after.edges.len() && !before.faces.is_empty();
    let same_volume = before.volume_mm3.zip(after.volume_mm3).is_none_or(|(a, b)| same_amount(a, b));
    if !same_count || !same_volume {
        return None;
    }
    let holds = |place: &dyn Fn([f64; 3]) -> [f64; 3], turn: &dyn Fn([f64; 3]) -> [f64; 3]| {
        unmatched(before, after, place, turn, true).is_some_and(|(_, gained)| gained.is_empty()) && edges_match(before, after, place)
    };

    // The centre of its faces, weighted by area: exact, where a reply's centroid is rounded.
    let (from, to) = (middle(before), middle(after));
    let by = to.sub(from);
    let slid = |p: [f64; 3]| [p[0] + by.0[0], p[1] + by.0[1], p[2] + by.0[2]];
    if holds(&slid, &|d| d) {
        return Some(Motion { by_mm: round_point(by.0), turned_deg: 0.0, about: [0.0, 0.0, 1.0] });
    }

    let mut tried = 0;
    for (a, b) in frames(before, after, from, to) {
        tried += 1;
        if tried > PLACEMENTS_TRIED {
            return None;
        }
        let rows = turn_between(a, b);
        let turn = |d: [f64; 3]| rows.map(|row| row.dot(Vec3(d)));
        let place = |p: [f64; 3]| {
            let turned = turn(Vec3(p).sub(from).0);
            [turned[0] + to.0[0], turned[1] + to.0[1], turned[2] + to.0[2]]
        };
        if holds(&place, &turn) {
            let (deg, about) = angle_of(rows);
            return Some(Motion { by_mm: round_point(by.0), turned_deg: deg, about });
        }
    }
    None
}

fn middle(body: &BodyShape) -> Vec3 {
    let area: f64 = body.faces.iter().map(|face| face.area).sum();
    if area <= 0.0 {
        return Vec3(body.centroid);
    }
    let mut sum = [0.0; 3];
    for face in &body.faces {
        for (axis, total) in sum.iter_mut().enumerate() {
            *total += face.at[axis] * face.area / area;
        }
    }
    Vec3(sum)
}

/// Three perpendicular unit vectors.
type Frame = [Vec3; 3];

fn frame_on(first: Vec3, second: Vec3) -> Option<Frame> {
    let x = first.unit();
    let z = x.cross(second);
    if z.length() < 1e-6 * second.length().max(1.0) {
        return None;
    }
    let z = z.unit();
    Some([x, z.cross(x), z])
}

/// Pairs of frames, one in each body, that a rigid move between them would
/// take onto each other: on the arm from the body's middle to its rarest far
/// face, and the arm to another face off that line.
fn frames(before: &BodyShape, after: &BodyShape, from: Vec3, to: Vec3) -> Vec<(Frame, Frame)> {
    let mut alike: BTreeMap<(String, i64, i64), usize> = BTreeMap::new();
    for face in &before.faces {
        *alike.entry(class(face)).or_default() += 1;
    }
    let arm = |face: &Face| Vec3(face.at).sub(from);
    let mut far: Vec<&Face> = before.faces.iter().filter(|face| arm(face).length() > 0.01).collect();
    far.sort_by(|a, b| alike[&class(a)].cmp(&alike[&class(b)]).then(arm(b).length().total_cmp(&arm(a).length())));
    let Some(first) = far.first().copied() else { return Vec::new() };
    let off_line = |face: &&&Face| arm(first).unit().cross(arm(face)).length() > 0.01;
    let second = far.iter().find(off_line).copied();
    let like = |face: &Face, length: f64| -> Vec<Vec3> {
        after
            .faces
            .iter()
            .filter(|other| other.kind == face.kind && same_amount(other.area, face.area) && same_radius(other, face))
            .map(|other| Vec3(other.at).sub(to))
            .filter(|other| (other.length() - length).abs() <= 2.0 * UNMOVED_MM)
            .collect()
    };
    let mut found = Vec::new();
    for x in like(first, arm(first).length()) {
        match second {
            Some(second) => {
                let between = arm(first).distance(arm(second));
                for y in like(second, arm(second).length()) {
                    if (x.distance(y) - between).abs() <= 4.0 * UNMOVED_MM {
                        if let (Some(a), Some(b)) = (frame_on(arm(first), arm(second)), frame_on(x, y)) {
                            found.push((a, b));
                        }
                    }
                }
            }
            // Every face on one line, a turned body: the shortest turn onto the new axis.
            None => {
                let across = arm(first).cross(x);
                let side = if across.length() > 1e-9 { across } else { perpendicular(x) };
                if let (Some(a), Some(b)) = (frame_on(arm(first), side), frame_on(x, side)) {
                    found.push((a, b));
                }
            }
        }
    }
    found
}

fn perpendicular(v: Vec3) -> Vec3 {
    let least = if v.0[0].abs() <= v.0[1].abs() && v.0[0].abs() <= v.0[2].abs() {
        Vec3([1.0, 0.0, 0.0])
    } else if v.0[1].abs() <= v.0[2].abs() {
        Vec3([0.0, 1.0, 0.0])
    } else {
        Vec3([0.0, 0.0, 1.0])
    };
    v.cross(least)
}

/// The rotation taking frame `a` onto frame `b`, by rows.
fn turn_between(a: Frame, b: Frame) -> [Vec3; 3] {
    let row = |i: usize| Vec3(std::array::from_fn(|j| (0..3).map(|k| b[k].0[i] * a[k].0[j]).sum()));
    [row(0), row(1), row(2)]
}

fn angle_of(rows: [Vec3; 3]) -> (f64, [f64; 3]) {
    let m = rows.map(|row| row.0);
    let about = Vec3([m[2][1] - m[1][2], m[0][2] - m[2][0], m[1][0] - m[0][1]]);
    let trace = m[0][0] + m[1][1] + m[2][2];
    let deg = (about.length() / 2.0).atan2((trace - 1.0) / 2.0).to_degrees();
    let axis = if about.length() > 1e-6 {
        about.unit()
    } else {
        // A half turn: the axis is the longest column of R + I.
        let columns: Vec<Vec3> = (0..3).map(|j| Vec3(std::array::from_fn(|i| m[i][j] + f64::from(i == j)))).collect();
        let longest = columns.into_iter().max_by(|a, b| a.length().total_cmp(&b.length())).unwrap_or(Vec3([0.0, 0.0, 1.0]));
        if longest.length() > 1e-9 { longest.unit() } else { Vec3([0.0, 0.0, 1.0]) }
    };
    (round_mm(deg), crate::round_dir(axis.0))
}

fn spelled_point(p: [f64; 3]) -> String {
    format!("[{}, {}, {}]", p[0], p[1], p[2])
}

impl Motion {
    /// "moved 3.5 mm by [0, 3.5, 0]", "turned 90° about [0, 0, 1]".
    pub fn said(&self) -> String {
        let far = round_mm(Vec3(self.by_mm).length());
        let slid = (far > 0.0).then(|| format!("moved {far} mm by {}", spelled_point(self.by_mm)));
        let turned = (self.turned_deg != 0.0).then(|| format!("turned {}° about {}", self.turned_deg, spelled_point(self.about)));
        match (slid, turned) {
            (Some(slid), Some(turned)) => format!("{turned} and {slid}"),
            (Some(one), None) | (None, Some(one)) => one,
            (None, None) => "moved by less than a micron".to_string(),
        }
    }
}

impl Reshaped {
    /// "3 of its 41 faces changed, the largest at [0, 3.2, 5] on `rim`; size [60, 40, 4] → [60, 40, 2]".
    pub fn said(&self) -> String {
        let mut said = match (self.faces, self.at) {
            (0, Some(at)) => format!("a face at {} is gone", spelled_point(at)),
            (0, None) => "its faces are where they were and its edges are not".to_string(),
            (n, at) => {
                let at = at.map(|at| format!(", the largest at {}", spelled_point(at))).unwrap_or_default();
                format!("{n} of its {} faces changed{at}", self.of)
            }
        };
        if let Some(tag) = &self.tag {
            said.push_str(&format!(" on `{tag}`"));
        }
        if let Some([before, after]) = self.size {
            said.push_str(&format!("; size {} → {}", spelled_point(before), spelled_point(after)));
        }
        if let Some([before, after]) = self.volume_mm3 {
            said.push_str(&format!("; volume {before} → {after} mm³"));
        }
        said
    }
}

/// What tells one build's bodies from another's.
#[derive(Debug, Clone, Default)]
pub struct Told {
    pub same: usize,
    /// Bodies the second has and the first does not, and the other way round.
    pub only_here: Vec<String>,
    pub missing: Vec<String>,
    pub moved: Vec<(String, Motion)>,
    pub reshaped: Vec<(String, Reshaped)>,
    /// Of those that are the same, the ones whose faces carry other tags.
    pub retagged: Vec<String>,
}

impl Told {
    pub fn between(before: &[BodyShape], after: &[BodyShape]) -> Told {
        let mut told = Told::default();
        for body in after {
            match before.iter().find(|other| other.name == body.name) {
                None => told.only_here.push(body.name.clone()),
                Some(other) => match other.against(body) {
                    Difference::Same => {
                        told.same += 1;
                        if !other.tagged_as(body) {
                            told.retagged.push(body.name.clone());
                        }
                    }
                    Difference::Moved(motion) => told.moved.push((body.name.clone(), motion)),
                    Difference::Reshaped(change) => told.reshaped.push((body.name.clone(), change)),
                },
            }
        }
        told.missing = before.iter().filter(|body| !after.iter().any(|other| other.name == body.name)).map(|body| body.name.clone()).collect();
        told
    }

    /// Whether the shapes are one: what their faces are tagged is beside it, in `retagged`.
    pub fn unchanged(&self) -> bool {
        self.only_here.is_empty() && self.missing.is_empty() && self.moved.is_empty() && self.reshaped.is_empty()
    }

    /// Whether the two are one set of bodies standing differently: some
    /// moved, none reshaped, and not all of them together.
    pub fn position_only(&self) -> bool {
        let together = self.same == 0 && self.moved.windows(2).all(|pair| near(&pair[0].1, &pair[1].1));
        self.only_here.is_empty() && self.missing.is_empty() && self.reshaped.is_empty() && !self.moved.is_empty() && !(together && self.moved.len() > 1)
    }
}

fn near(a: &Motion, b: &Motion) -> bool {
    a.turned_deg == 0.0 && b.turned_deg == 0.0 && apart(a.by_mm, b.by_mm) <= 2.0 * UNMOVED_MM
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(kind: &str, area: f64, at: [f64; 3], direction: [f64; 3], radius: Option<f64>) -> Face {
        Face { kind: kind.into(), area, at, direction: Some(direction), radius, tags: Vec::new() }
    }

    /// A 60 × 40 × 4 plate with four Ø4 holes on a 15 mm circle, the first at `turned` degrees.
    fn plate(turned: f64) -> BodyShape {
        let mut faces = vec![
            face("plane", 2349.73, [0.0, 0.0, 2.0], [0.0, 0.0, 1.0], None),
            face("plane", 2349.73, [0.0, 0.0, -2.0], [0.0, 0.0, -1.0], None),
            face("plane", 240.0, [0.0, -20.0, 0.0], [0.0, -1.0, 0.0], None),
            face("plane", 240.0, [0.0, 20.0, 0.0], [0.0, 1.0, 0.0], None),
            face("plane", 160.0, [-30.0, 0.0, 0.0], [-1.0, 0.0, 0.0], None),
            face("plane", 160.0, [30.0, 0.0, 0.0], [1.0, 0.0, 0.0], None),
        ];
        for i in 0..4 {
            let a = (turned + 90.0 * f64::from(i)).to_radians();
            faces.push(face("cylinder", 50.265, [15.0 * a.cos(), 15.0 * a.sin(), 0.0], [0.0, 0.0, 1.0], Some(2.0)));
        }
        BodyShape { name: "plate".into(), key: None, size: [60.0, 40.0, 4.0], volume_mm3: Some(9398.94), centroid: [0.0; 3], faces, edges: Vec::new() }
    }

    fn placed(body: &BodyShape, place: impl Fn([f64; 3]) -> [f64; 3], turn: impl Fn([f64; 3]) -> [f64; 3]) -> BodyShape {
        let faces = body.faces.iter().map(|f| Face { at: place(f.at), direction: f.direction.map(&turn), ..f.clone() }).collect();
        BodyShape { faces, ..body.clone() }
    }

    #[test]
    fn holes_turned_on_their_circle_are_a_change_though_every_total_is_the_same() {
        let Difference::Reshaped(change) = plate(45.0).against(&plate(50.0)) else { panic!("read as the same plate") };
        assert_eq!((change.faces, change.of, &change.size, &change.volume_mm3), (4, 10, &None, &None));
        assert!(change.said().starts_with("4 of its 10 faces changed, the largest at ["), "{}", change.said());
    }

    #[test]
    fn rounding_is_no_change_and_neither_is_the_order_of_the_faces_or_an_axis_named_from_its_other_end() {
        let before = plate(45.0);
        let mut after = placed(&before, |[x, y, z]| [x + 4e-4, y, z - 3e-4], |d| d);
        after.faces.reverse();
        for face in after.faces.iter_mut().filter(|f| f.kind == "cylinder") {
            face.direction = Some([0.0, 0.0, -1.0]);
        }
        assert_eq!(before.against(&after), Difference::Same);
        let off = placed(&before, |[x, y, z]| [x + 0.002, y, z], |d| d);
        assert!(matches!(before.against(&off), Difference::Moved(_)));
    }

    #[test]
    fn a_tag_moved_to_another_face_is_one_shape_tagged_otherwise() {
        let mut before = plate(45.0);
        before.faces[4].tags = vec!["end".into()];
        let mut after = plate(45.0);
        after.faces[5].tags = vec!["end".into()];
        let told = Told::between(&[before.clone()], &[after]);
        assert!(told.unchanged());
        assert_eq!(told.retagged, ["plate"]);
        assert!(Told::between(&[before.clone()], &[before]).retagged.is_empty());
    }

    #[test]
    fn a_plane_turned_over_is_another_face() {
        let before = plate(45.0);
        let mut after = before.clone();
        after.faces[0].direction = Some([0.0, 0.0, -1.0]);
        assert!(matches!(before.against(&after), Difference::Reshaped(_)));
    }

    #[test]
    fn a_body_slid_or_turned_is_the_same_body_somewhere_else() {
        let before = plate(45.0);
        let slid = placed(&before, |[x, y, z]| [x, y + 3.5, z], |d| d);
        let Difference::Moved(motion) = before.against(&slid) else { panic!("a slide") };
        assert_eq!(motion, Motion { by_mm: [0.0, 3.5, 0.0], turned_deg: 0.0, about: [0.0, 0.0, 1.0] });
        assert_eq!(motion.said(), "moved 3.5 mm by [0, 3.5, 0]");

        // The plate's holes at 40° tell its two long ways apart from a mirror image's.
        let before = plate(40.0);
        let quarter = |[x, y, z]: [f64; 3]| [x, -z, y];
        let turned = placed(&before, |p| { let [x, y, z] = quarter(p); [x + 1.0, y, z] }, quarter);
        let Difference::Moved(motion) = before.against(&turned) else { panic!("a turn") };
        assert_eq!((motion.turned_deg, motion.about, motion.by_mm), (90.0, [1.0, 0.0, 0.0], [1.0, 0.0, 0.0]));
        assert_eq!(motion.said(), "turned 90° about [1, 0, 0] and moved 1 mm by [1, 0, 0]");
    }

    #[test]
    fn two_bodies_whose_faces_nobody_listed_are_not_called_the_same() {
        let bare = |side: f64| BodyShape { size: [side; 3], faces: Vec::new(), ..plate(0.0) };
        assert_eq!(bare(10.0).against(&bare(10.0)), Difference::Same);
        assert!(matches!(bare(10.0).against(&bare(10.5)), Difference::Reshaped(_)));
    }

    #[test]
    fn a_mirror_image_is_another_shape() {
        // An L of three blocks of different areas: no turn lays it on its mirror image.
        let mut left = plate(40.0);
        left.faces.push(face("plane", 33.0, [12.0, 7.0, 9.0], [0.0, 0.0, 1.0], None));
        let right = placed(&left, |[x, y, z]| [-x, y, z], |[x, y, z]| [-x, y, z]);
        assert!(matches!(left.against(&right), Difference::Reshaped(_)));
    }

    #[test]
    fn a_pin_whose_faces_are_all_on_one_line_is_found_lying_down() {
        let pin = BodyShape {
            name: "pin".into(),
            key: None,
            size: [4.0, 4.0, 20.0],
            volume_mm3: Some(251.327),
            centroid: [0.0; 3],
            faces: vec![
                face("cylinder", 251.327, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0], Some(2.0)),
                face("plane", 12.566, [0.0, 0.0, 10.0], [0.0, 0.0, 1.0], None),
                face("plane", 12.566, [0.0, 0.0, -10.0], [0.0, 0.0, -1.0], None),
            ],
            edges: Vec::new(),
        };
        let lying = |[x, y, z]: [f64; 3]| [z, y, -x];
        let Difference::Moved(motion) = pin.against(&placed(&pin, lying, lying)) else { panic!("a pin laid down") };
        assert_eq!(motion.turned_deg, 90.0);
    }

    #[test]
    fn what_tells_two_sets_of_bodies_apart_is_listed_in_four_lists() {
        let named = |name: &str, body: BodyShape| BodyShape { name: name.into(), ..body };
        let slid = placed(&plate(45.0), |[x, y, z]| [x, y, z + 2.0], |d| d);
        let before = vec![named("base", plate(45.0)), named("lid", plate(45.0)), named("key", plate(45.0)), named("pin", plate(45.0))];
        let after = vec![named("base", plate(45.0)), named("lid", slid.clone()), named("key", plate(50.0)), named("foot", plate(45.0))];
        let told = Told::between(&before, &after);
        assert_eq!((told.same, &told.only_here, &told.missing), (1, &vec!["foot".to_string()], &vec!["pin".to_string()]));
        assert_eq!((told.moved[0].0.as_str(), told.reshaped[0].0.as_str()), ("lid", "key"));
        assert!(!told.unchanged() && !told.position_only());

        let open = vec![named("base", plate(45.0)), named("lid", slid.clone())];
        assert!(Told::between(&before[..2], &open).position_only());
        // Both moved together: one part drawn somewhere else, and no position of it.
        let both = vec![named("base", slid.clone()), named("lid", slid)];
        assert!(!Told::between(&before[..2], &both).position_only());
    }
}
