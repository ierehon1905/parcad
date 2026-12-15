//! Checks a part carries in its own graph: rules the build must hold, written
//! by the author beside the bodies they are about, and judged on every build.
//!
//! A check is data, not a body: `checks: [...]` on the object a script
//! returns, stamped on the graph as a top-level list beside `requires`. The
//! host judges each one against what it measured — `between_bodies`, the
//! thickness sweep, the snapshot — and the reply carries the verdict first.
//! What a failed check does to a save or an export is the host's door
//! (`parcad-host`, `service::Door`). See docs/ARCHITECTURE.md, "A part may be
//! several bodies", and docs/COIN_HOLDER_REVIEW.md, B2, for why: a check
//! that lives in a throwaway script is a check that stops being re-run.

use crate::mechanism::Linkage;
use crate::view::Axis;
use serde::{Deserialize, Serialize};

/// One check. Exactly one of the head keys — `clear`, `interferes`,
/// `touching`, `turns`, `slides`, `moves`, `pushes`, `wall`, `size`,
/// `standsOn`, `bodies`, `watertight` — names what it reads; the rest qualify
/// it. Read by name from JSON, so a key this host does not know is refused
/// rather than dropped.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Check {
    /// The two bodies never touch, by at least `atLeast` mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clear: Option<[String; 2]>,
    /// The two bodies must overlap, by at least `atLeast` mm³ and
    /// `deeperThan` mm: a catch that has to catch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interferes: Option<[String; 2]>,
    /// The two bodies are flush: neither gap nor overlap, over at least
    /// `contactAtLeast` mm² of shared surface.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub touching: Option<[String; 2]>,
    /// A body turns about an axis through a range of angles, staying
    /// `atLeast` mm from the bodies in `clearOf` at every angle, or reaching
    /// `deeperThan` mm into the body it `catches` somewhere in the range.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turns: Option<TurnCheck>,
    /// A body slides along a direction through a range of distances, with
    /// the same two readings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slides: Option<SlideCheck>,
    /// For `turns` and `slides`: the bodies the moving one must stay clear
    /// of. Absent: every other body.
    #[serde(default, rename = "clearOf", skip_serializing_if = "Option::is_none", deserialize_with = "one_or_many")]
    pub clear_of: Option<Vec<String>>,
    /// For `turns` and `slides`: the one body the moving one must interfere
    /// with somewhere in its range, by `deeperThan` mm — a latch that holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catches: Option<String>,
    /// Over the part's whole `mechanism`, every pair of bodies whose relative
    /// pose changes keeps `atLeast` mm apart: `"all"`, or the pairs involving
    /// these bodies. Pairs a `pushes` check names are left out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moves: Option<Moves>,
    /// Over the mechanism, the two stay in contact `within` mm: their gap
    /// never opens past it and they never bite deeper. How a push is proven
    /// to transmit; it says nothing about jamming.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pushes: Option<[String; 2]>,
    /// For `pushes`: how far the two may open apart or overlap, mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<f64>,
    /// Nothing in the part is thinner than `min` mm.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall: Option<WallCheck>,
    /// The part is this size, or fits inside this box, as drawn.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<SizeCheck>,
    /// The part has these round holes: how many, how wide, through or not,
    /// and where.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub holes: Option<HolesCheck>,
    /// A tagged feature of the finished part is this size, centred here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<FeatureCheck>,
    /// This fraction of the footprint reaches the bed.
    #[serde(default, rename = "standsOn", skip_serializing_if = "Option::is_none")]
    pub stands_on: Option<StandsOnCheck>,
    /// The part is this many free-standing pieces: it did not quietly split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bodies: Option<usize>,
    /// The part's mesh closes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub watertight: Option<bool>,
    /// For `clear`, and a motion with `clearOf`: the least clearance, mm.
    /// For `interferes`: the least shared volume, mm³. Absent: any
    /// clearance, any overlap.
    #[serde(default, rename = "atLeast", skip_serializing_if = "Option::is_none")]
    pub at_least: Option<f64>,
    /// For `interferes`, and a motion with `catches`: the least the two must
    /// reach into each other, mm. This is the number a catch is designed to,
    /// and the one a volume cannot stand in for — 0.002 mm³ along a coin's
    /// rim is two microns.
    #[serde(default, rename = "deeperThan", skip_serializing_if = "Option::is_none")]
    pub deeper_than: Option<f64>,
    /// For `touching`: the least surface the two must share, mm². A seat is
    /// a patch of a face; a corner graze is `touching` at 0 mm².
    #[serde(default, rename = "contactAtLeast", skip_serializing_if = "Option::is_none")]
    pub contact_at_least: Option<f64>,
    /// For `touching`: the least and the most the two may be apart beside
    /// their contact, mm, between faces that look at each other: a lid's lip
    /// and the wall it drops inside. The slack of a seated fit.
    #[serde(default, rename = "gapAtLeast", skip_serializing_if = "Option::is_none")]
    pub gap_at_least: Option<f64>,
    #[serde(default, rename = "gapAtMost", skip_serializing_if = "Option::is_none")]
    pub gap_at_most: Option<f64>,
    /// For `wall`: tags whose surfaces are left out, and `feather` or `edge`
    /// to leave out that kind of thin reading — an intended knife edge.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ignore: Vec<String>,
    /// For `wall`: only material on these tags' surfaces is measured.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on: Vec<String>,
    /// Free text, echoed back when the check fails.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WallCheck {
    pub min: f64,
}

/// A body turned about an axis: the line along `about` through `at`,
/// right-handed, so `degrees: [0, -180]` about `x` is the sign
/// `.rotate("x", d)` gives. 0° is the body as drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnCheck {
    pub body: String,
    pub about: Direction,
    /// A point the axis passes through, mm: where the pin is.
    pub at: [f64; 3],
    /// From and to, degrees, in the order the motion runs.
    pub degrees: [f64; 2],
}

/// A body slid along a direction. 0 mm is the body as drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlideCheck {
    pub body: String,
    pub along: Direction,
    /// From and to, mm along `along`, in the order the motion runs.
    pub mm: [f64; 2],
}

/// Which pairs a `moves` check reads: `"all"`, or those involving the bodies
/// listed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Moves {
    Word(String),
    Bodies(Vec<String>),
}

impl Moves {
    /// The bodies it limits the pairs to, or `None` for every pair.
    pub fn bodies(&self) -> Option<&[String]> {
        match self {
            Moves::Word(_) => None,
            Moves::Bodies(bodies) => Some(bodies),
        }
    }

    fn name(&self) -> String {
        match self {
            Moves::Word(word) => word.clone(),
            Moves::Bodies(bodies) => bodies.join(","),
        }
    }
}

/// An axis or direction as a script spells it: a model axis by name, with
/// an optional sign — `"x"`, `"-y"`, `"+z"` — or a vector `[x, y, z]`. The
/// same words `.printedUp()` takes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Direction {
    Named(String),
    Vector([f64; 3]),
}

impl Direction {
    /// The unit vector, or why there is none.
    pub fn unit(&self) -> Result<[f64; 3], String> {
        let v = match self {
            Direction::Named(name) => {
                let (sign, axis) = match name.strip_prefix('-') {
                    Some(rest) => (-1.0, rest),
                    None => (1.0, name.strip_prefix('+').unwrap_or(name)),
                };
                let unit = Axis::parse(axis)
                    .ok_or_else(|| format!("\"{name}\" is not an axis; write \"x\", \"-y\", \"+z\" or a direction [x, y, z]"))?
                    .unit();
                [sign * unit.x, sign * unit.y, sign * unit.z]
            }
            Direction::Vector(v) => *v,
        };
        let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        if !length.is_finite() || length == 0.0 {
            return Err("a direction needs some length; [0, 0, 0] points nowhere".to_string());
        }
        Ok([v[0] / length, v[1] / length, v[2] / length])
    }

    /// `x`, `-y`, or `(0.6, 0, 0.8)`, for a sentence.
    pub fn name(&self) -> String {
        match self {
            Direction::Named(name) => name.clone(),
            Direction::Vector(v) => {
                let [x, y, z] = v.map(legible);
                format!("({x}, {y}, {z})")
            }
        }
    }
}

/// A number a script worked out as a sentence writes it, to a millionth: past
/// that it is the arithmetic's rounding, and 13 more digits a reader pays for.
fn legible(v: f64) -> f64 {
    (v * 1e6).round() / 1e6 + 0.0
}

/// `clearOf: "base"` and `clearOf: ["base", "lid"]` both read as a list.
fn one_or_many<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Option<Vec<String>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(Option::<OneOrMany>::deserialize(deserializer)?.map(|v| match v {
        OneOrMany::One(one) => vec![one],
        OneOrMany::Many(many) => many,
    }))
}

/// How far a measurement may sit from a requested number and still be it:
/// the kernel's geometry is exact, so this is rounding, not a fit.
pub const MATCH_MM: f64 = 0.01;

/// `is` is the part's size to [`MATCH_MM`] plus the mesh's resolution, which
/// the reply's `size` is measured on; `max` is a box it must fit in.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SizeCheck {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is: Option<[f64; 3]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<[f64; 3]>,
}

/// The round holes of one diameter running along one axis, measured on the
/// exact solid by their circular rims.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolesCheck {
    /// mm, to [`MATCH_MM`]. A diameter: a request's "Ø6".
    pub diameter: f64,
    /// Exactly this many. Absent: as many as `at` lists, or at least one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// Every one goes right through its body (`true`) or none does (`false`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub through: Option<bool>,
    /// Where their axes cross the plane across `axis`: `[x, y]` for `z`,
    /// `[y, z]` for `x`, `[x, z]` for `y`. Each must have a hole there.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at: Vec<[f64; 2]>,
    /// The axis they run along. Absent: `z`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axis: Option<Axis>,
}

/// A tagged feature's own box in the finished part: the faces that carry
/// the tag, measured exactly, as `tag_extents` reports them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureCheck {
    pub tag: String,
    /// [x, y, z] mm, to [`MATCH_MM`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<[f64; 3]>,
    /// The middle of its box, [x, y, z] mm, to [`MATCH_MM`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<[f64; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StandsOnCheck {
    #[serde(rename = "atLeast")]
    pub at_least: f64,
}

/// What a check reads, once its head key is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckKind {
    Clear,
    Interferes,
    Touching,
    Turns,
    Slides,
    Moves,
    Pushes,
    Wall,
    Size,
    Holes,
    Feature,
    StandsOn,
    Bodies,
    Watertight,
}

impl CheckKind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Clear => "clear",
            Self::Interferes => "interferes",
            Self::Touching => "touching",
            Self::Turns => "turns",
            Self::Slides => "slides",
            Self::Moves => "moves",
            Self::Pushes => "pushes",
            Self::Wall => "wall",
            Self::Size => "size",
            Self::Holes => "holes",
            Self::Feature => "feature",
            Self::StandsOn => "standsOn",
            Self::Bodies => "bodies",
            Self::Watertight => "watertight",
        }
    }
}

/// The head keys, in the order a reply names them.
pub const HEAD_KEYS: [&str; 14] = [
    "clear",
    "interferes",
    "touching",
    "turns",
    "slides",
    "moves",
    "pushes",
    "wall",
    "size",
    "holes",
    "feature",
    "standsOn",
    "bodies",
    "watertight",
];

/// Every key a check may carry: what the envelope names when one is unknown.
pub const KEYS: [&str; 25] = [
    "clear",
    "interferes",
    "touching",
    "turns",
    "slides",
    "moves",
    "pushes",
    "wall",
    "size",
    "holes",
    "feature",
    "standsOn",
    "bodies",
    "watertight",
    "clearOf",
    "catches",
    "atLeast",
    "deeperThan",
    "contactAtLeast",
    "gapAtLeast",
    "gapAtMost",
    "within",
    "ignore",
    "on",
    "why",
];

/// A key an author might write for one of [`KEYS`], and the key they meant.
/// `app/src/dsl.ts` carries the same table for the editor's own refusal.
pub const SYNONYMS: [(&str, &str); 59] = [
    ("moving", "moves"),
    ("during", "moves"),
    ("motion", "moves"),
    ("push", "pushes"),
    ("drives", "pushes"),
    ("contacts", "pushes"),
    ("tolerance", "within"),
    ("turn", "turns"),
    ("rotate", "turns"),
    ("rotates", "turns"),
    ("swing", "turns"),
    ("swings", "turns"),
    ("hinge", "turns"),
    ("hinges", "turns"),
    ("slide", "slides"),
    ("translate", "slides"),
    ("translates", "slides"),
    ("clears", "clearOf"),
    ("avoids", "clearOf"),
    ("against", "clearOf"),
    ("latches", "catches"),
    ("holds", "catches"),
    ("snaps", "catches"),
    ("depth", "deeperThan"),
    ("depthmm", "deeperThan"),
    ("deeper", "deeperThan"),
    ("bite", "deeperThan"),
    ("contact", "contactAtLeast"),
    ("contactmm2", "contactAtLeast"),
    ("clearance", "atLeast"),
    ("clearancemm", "atLeast"),
    ("gap", "atLeast"),
    ("min", "atLeast"),
    ("minimum", "atLeast"),
    ("atmost", "atLeast"),
    ("thickness", "wall"),
    ("thin", "wall"),
    ("wallthickness", "wall"),
    ("interfere", "interferes"),
    ("interference", "interferes"),
    ("overlap", "interferes"),
    ("overlaps", "interferes"),
    ("touch", "touching"),
    ("touches", "touching"),
    ("envelope", "size"),
    ("fits", "size"),
    ("dimensions", "size"),
    ("hole", "holes"),
    ("bore", "holes"),
    ("bores", "holes"),
    ("tag", "feature"),
    ("tagextent", "feature"),
    ("stands", "standsOn"),
    ("footprint", "standsOn"),
    ("bed", "standsOn"),
    ("reason", "why"),
    ("because", "why"),
    ("except", "ignore"),
    ("only", "on"),
];

impl Check {
    /// Which head key this check carries, or why it carries none or several.
    pub fn kind(&self) -> Result<CheckKind, String> {
        let heads: Vec<CheckKind> = [
            (self.clear.is_some(), CheckKind::Clear),
            (self.interferes.is_some(), CheckKind::Interferes),
            (self.touching.is_some(), CheckKind::Touching),
            (self.turns.is_some(), CheckKind::Turns),
            (self.slides.is_some(), CheckKind::Slides),
            (self.moves.is_some(), CheckKind::Moves),
            (self.pushes.is_some(), CheckKind::Pushes),
            (self.wall.is_some(), CheckKind::Wall),
            (self.size.is_some(), CheckKind::Size),
            (self.holes.is_some(), CheckKind::Holes),
            (self.feature.is_some(), CheckKind::Feature),
            (self.stands_on.is_some(), CheckKind::StandsOn),
            (self.bodies.is_some(), CheckKind::Bodies),
            (self.watertight.is_some(), CheckKind::Watertight),
        ]
        .into_iter()
        .filter_map(|(present, kind)| present.then_some(kind))
        .collect();
        match heads.as_slice() {
            [one] => Ok(*one),
            [] => Err(format!(
                "names nothing to check; one of {} says what it reads",
                HEAD_KEYS.join(", ")
            )),
            many => Err(format!(
                "carries {} at once; a check reads one thing, so write one check per key",
                many.iter().map(|k| k.key()).collect::<Vec<_>>().join(" and ")
            )),
        }
    }

    /// The pair a `clear`, `interferes` or `touching` check names.
    pub fn pair(&self) -> Option<&[String; 2]> {
        self.clear.as_ref().or(self.interferes.as_ref()).or(self.touching.as_ref())
    }

    /// The motion a `turns` or `slides` check describes.
    pub fn motion(&self) -> Option<Motion<'_>> {
        if let Some(turn) = &self.turns {
            return Some(Motion::Turn(turn));
        }
        self.slides.as_ref().map(Motion::Slide)
    }

    /// The pairs a `moves` check reads over `linkage`: every pair of `bodies`
    /// whose relative pose changes, involving a body it names when it names
    /// some, less every pair a `pushes` check in `checks` names. Empty for
    /// any other kind of check.
    pub fn moving_pairs<'a>(&self, linkage: &Linkage, bodies: &[&'a str], checks: &[Check]) -> Vec<[&'a str; 2]> {
        let Some(moves) = &self.moves else {
            return Vec::new();
        };
        let pushed: Vec<&[String; 2]> = checks.iter().filter_map(|c| c.pushes.as_ref()).collect();
        linkage
            .moving_pairs(bodies)
            .into_iter()
            .filter(|[a, b]| moves.bodies().is_none_or(|named| named.iter().any(|n| n == a || n == b)))
            .filter(|[a, b]| !pushed.iter().any(|[p, q]| (p == a && q == b) || (p == b && q == a)))
            .collect()
    }

    /// The bodies a motion check reads the moving body against: `clearOf`
    /// as written, every other body when it is absent, or the one it
    /// `catches`. `bodies` are the part's, in order.
    pub fn against<'a>(&'a self, bodies: &[&'a str]) -> Vec<&'a str> {
        if let Some(caught) = &self.catches {
            return vec![caught.as_str()];
        }
        match (&self.clear_of, self.motion()) {
            (Some(named), _) => named.iter().map(String::as_str).collect(),
            (None, Some(motion)) => bodies.iter().copied().filter(|b| *b != motion.body()).collect(),
            (None, None) => Vec::new(),
        }
    }

    /// The check as one phrase, the way a reply names it: `clear top↔stacks
    /// atLeast 0.2`, `wall min 1 ignore feather`, `size max 115×65×15`.
    pub fn sentence(&self) -> String {
        let Ok(kind) = self.kind() else {
            return "an unreadable check".to_string();
        };
        let mut out = match kind {
            CheckKind::Clear | CheckKind::Interferes | CheckKind::Touching => {
                let [a, b] = self.pair().expect("a pair check names a pair");
                let mut s = format!("{} {a}↔{b}", kind.key());
                if let Some(least) = self.at_least {
                    s.push_str(&format!(" atLeast {least}"));
                }
                if let Some(deep) = self.deeper_than {
                    s.push_str(&format!(" deeperThan {deep}"));
                }
                if let Some(contact) = self.contact_at_least {
                    s.push_str(&format!(" contactAtLeast {contact}"));
                }
                if let Some(gap) = self.gap_at_least {
                    s.push_str(&format!(" gapAtLeast {gap}"));
                }
                if let Some(gap) = self.gap_at_most {
                    s.push_str(&format!(" gapAtMost {gap}"));
                }
                s
            }
            CheckKind::Turns | CheckKind::Slides => {
                let motion = self.motion().expect("a motion check describes a motion");
                let mut s = motion.sentence();
                if let Some(caught) = &self.catches {
                    s.push_str(&format!(" catches {caught}"));
                } else if let Some(named) = &self.clear_of {
                    s.push_str(&format!(" clearOf {}", named.join(",")));
                }
                if let Some(least) = self.at_least {
                    s.push_str(&format!(" atLeast {least}"));
                }
                if let Some(deep) = self.deeper_than {
                    s.push_str(&format!(" deeperThan {deep}"));
                }
                s
            }
            CheckKind::Moves => {
                let mut s = format!("moves {}", self.moves.as_ref().expect("moves").name());
                if let Some(least) = self.at_least {
                    s.push_str(&format!(" atLeast {least}"));
                }
                s
            }
            CheckKind::Pushes => {
                let [a, b] = self.pushes.as_ref().expect("pushes");
                let mut s = format!("pushes {a}↔{b}");
                if let Some(within) = self.within {
                    s.push_str(&format!(" within {within}"));
                }
                s
            }
            CheckKind::Wall => format!("wall min {}", self.wall.as_ref().expect("wall").min),
            CheckKind::Size => {
                let size = self.size.as_ref().expect("size");
                let is = size.is.map(|is| format!(" is {}", dimensions(is))).unwrap_or_default();
                let max = size.max.map(|max| format!(" max {}", dimensions(max))).unwrap_or_default();
                format!("size{is}{max}")
            }
            CheckKind::Holes => self.holes.as_ref().expect("holes").sentence(),
            CheckKind::Feature => {
                let feature = self.feature.as_ref().expect("feature");
                let mut s = format!("feature {}", feature.tag);
                if let Some(size) = feature.size {
                    s.push_str(&format!(" size {}", dimensions(size)));
                }
                if let Some(center) = feature.center {
                    s.push_str(&format!(" center ({}, {}, {})", center[0], center[1], center[2]));
                }
                s
            }
            CheckKind::StandsOn => format!("standsOn atLeast {}", self.stands_on.as_ref().expect("standsOn").at_least),
            CheckKind::Bodies => format!("bodies {}", self.bodies.expect("bodies")),
            CheckKind::Watertight => "watertight".to_string(),
        };
        if !self.on.is_empty() {
            out.push_str(&format!(" on {}", self.on.join(",")));
        }
        if !self.ignore.is_empty() {
            out.push_str(&format!(" ignore {}", self.ignore.join(",")));
        }
        out
    }

    /// Whether this check reads as written: its numbers are positive where
    /// they must be, its qualifiers belong to its kind, and the bodies and
    /// tags it names exist. `bodies` are the part's named bodies, `tags`
    /// every tag the graph writes, `linkage` the part's mechanism when it
    /// declares one; `index` is 1-based, for the message.
    pub fn validate(&self, index: usize, bodies: &[&str], tags: &[&str], linkage: Option<&Linkage>) -> Result<(), String> {
        let at = format!("check {index}");
        let kind = self.kind().map_err(|why| format!("{at} {why}"))?;
        if matches!(kind, CheckKind::Moves | CheckKind::Pushes) {
            let Some(linkage) = linkage else {
                return Err(format!(
                    "{at} ({}) reads the part's mechanism, and it declares none; say how the bodies move beside them — \
                     mechanism: {{ lever: {{ turns: {{ about: \"y\", at: [0, 0, 40], degrees: [0, -18] }} }} }}",
                    self.sentence()
                ));
            };
            let names = |named: &[String]| -> Result<(), String> {
                for name in named {
                    if !bodies.contains(&name.as_str()) {
                        return Err(format!(
                            "{at} ({}) names a body \"{name}\" the part does not return; its bodies are {}",
                            self.sentence(),
                            bodies.iter().map(|b| format!("\"{b}\"")).collect::<Vec<_>>().join(", ")
                        ));
                    }
                }
                Ok(())
            };
            match &self.moves {
                Some(Moves::Word(word)) if word != "all" => {
                    return Err(format!(
                        "{at} ({}): moves is \"all\" or a list of bodies; for the pairs involving one body write moves: [\"{word}\"]",
                        self.sentence()
                    ));
                }
                Some(Moves::Bodies(named)) => {
                    if named.is_empty() {
                        return Err(format!("{at} ({}) names no body; write moves: \"all\" for every moving pair", self.sentence()));
                    }
                    names(named)?;
                }
                _ => {}
            }
            if let Some([a, b]) = &self.pushes {
                names(std::slice::from_ref(a))?;
                names(std::slice::from_ref(b))?;
                if a == b {
                    return Err(format!("{at} ({}) names the same body twice", self.sentence()));
                }
                if !linkage.moves_relative(a, b) {
                    return Err(format!(
                        "{at} ({}): \"{a}\" and \"{b}\" never move relative to each other, so there is no push to prove; a touching \
                         check reads a pair that stays put",
                        self.sentence()
                    ));
                }
                match self.within {
                    None => {
                        return Err(format!(
                            "{at} ({}): pushes needs within, how far the two may open apart or overlap and still be pushing, in \
                             mm — within: 0.15",
                            self.sentence()
                        ));
                    }
                    Some(within) if !(within > 0.0) || !within.is_finite() => {
                        return Err(format!(
                            "{at} ({}): within is a length in mm above 0, not {within}; the two must stay that close over the whole drive",
                            self.sentence()
                        ));
                    }
                    Some(_) => {}
                }
            }
        } else if self.within.is_some() {
            return Err(format!("{at} ({}) has within, which only pushes reads; a gap is measured by clear or moves atLeast", self.sentence()));
        }
        if let Some([a, b]) = self.pair() {
            if bodies.is_empty() {
                return Err(format!(
                    "{at} ({}) names two bodies, but the part returns one shape; return an object of \
                     named bodies — return {{ base, lid, checks }} — for a check between two",
                    self.sentence()
                ));
            }
            for name in [a, b] {
                if !bodies.contains(&name.as_str()) {
                    return Err(format!(
                        "{at} ({}) names a body \"{name}\" the part does not return; its bodies are {}",
                        self.sentence(),
                        bodies.iter().map(|b| format!("\"{b}\"")).collect::<Vec<_>>().join(", ")
                    ));
                }
            }
            if a == b {
                return Err(format!("{at} ({}) names the same body twice", self.sentence()));
            }
        }
        let motion_kind = matches!(kind, CheckKind::Turns | CheckKind::Slides);
        if let Some(motion) = self.motion() {
            motion.validate(&at, &self.sentence(), bodies)?;
            let body = motion.body();
            if self.clear_of.is_some() && self.catches.is_some() {
                return Err(format!(
                    "{at} ({}) has both clearOf and catches; a motion check reads one: the bodies it stays clear \
                     of, or the one body it catches",
                    self.sentence()
                ));
            }
            for name in self.against(bodies) {
                if !bodies.contains(&name) {
                    return Err(format!(
                        "{at} ({}) names a body \"{name}\" the part does not return; its bodies are {}",
                        self.sentence(),
                        bodies.iter().map(|b| format!("\"{b}\"")).collect::<Vec<_>>().join(", ")
                    ));
                }
                if name == body {
                    return Err(format!("{at} ({}) reads \"{body}\" against itself", self.sentence()));
                }
            }
            if self.against(bodies).is_empty() {
                return Err(format!(
                    "{at} ({}) has no body to read \"{body}\" against; the part returns no other body",
                    self.sentence()
                ));
            }
            if self.catches.is_some() && self.deeper_than.is_none() {
                return Err(format!(
                    "{at} ({}): catches needs deeperThan, how far the two must reach into each other somewhere \
                     in the range, in mm — deeperThan: 0.3",
                    self.sentence()
                ));
            }
        } else if self.clear_of.is_some() || self.catches.is_some() {
            return Err(format!(
                "{at} ({}) has {}, which only turns and slides read",
                self.sentence(),
                if self.catches.is_some() { "catches" } else { "clearOf" }
            ));
        }
        if let Some(least) = self.at_least {
            let reads_it =
                matches!(kind, CheckKind::Clear | CheckKind::Interferes | CheckKind::Moves) || (motion_kind && self.catches.is_none());
            if !reads_it {
                return Err(format!(
                    "{at} ({}) has atLeast, which only clear, interferes, moves and a motion with clearOf read",
                    self.sentence()
                ));
            }
            if !(least >= 0.0) || !least.is_finite() {
                return Err(format!("{at} ({}): atLeast must be a length of 0 mm or more, not {least}", self.sentence()));
            }
        }
        if let Some(deep) = self.deeper_than {
            let reads_it = kind == CheckKind::Interferes || (motion_kind && self.catches.is_some());
            if !reads_it {
                return Err(format!(
                    "{at} ({}) has deeperThan, which only interferes and a motion with catches read; a gap is \
                     measured by clear atLeast",
                    self.sentence()
                ));
            }
            if !(deep >= 0.0) || !deep.is_finite() {
                return Err(format!(
                    "{at} ({}): deeperThan is how far the two must reach into each other in mm, 0 or more, not {deep}",
                    self.sentence()
                ));
            }
        }
        if let Some(contact) = self.contact_at_least {
            if kind != CheckKind::Touching {
                return Err(format!(
                    "{at} ({}) has contactAtLeast, which only touching reads",
                    self.sentence()
                ));
            }
            if !(contact >= 0.0) || !contact.is_finite() {
                return Err(format!(
                    "{at} ({}): contactAtLeast is the shared surface in mm², 0 or more, not {contact}",
                    self.sentence()
                ));
            }
        }
        for (key, gap) in [("gapAtLeast", self.gap_at_least), ("gapAtMost", self.gap_at_most)] {
            let Some(gap) = gap else { continue };
            if kind != CheckKind::Touching {
                return Err(format!(
                    "{at} ({}) has {key}, which only touching reads: the gap beside a contact. Two bodies that never touch are held apart by clear atLeast",
                    self.sentence()
                ));
            }
            if !(gap >= 0.0) || !gap.is_finite() {
                return Err(format!(
                    "{at} ({}): {key} is the gap beside the contact in mm, 0 or more, not {gap}",
                    self.sentence()
                ));
            }
        }
        if let (Some(least), Some(most)) = (self.gap_at_least, self.gap_at_most) {
            if least > most {
                return Err(format!("{at} ({}): gapAtLeast {least} is above gapAtMost {most}", self.sentence()));
            }
        }
        if kind != CheckKind::Wall && (!self.ignore.is_empty() || !self.on.is_empty()) {
            return Err(format!(
                "{at} ({}) has {}, which only wall reads",
                self.sentence(),
                if self.on.is_empty() { "ignore" } else { "on" }
            ));
        }
        if let Some(wall) = &self.wall {
            if !(wall.min > 0.0) || !wall.min.is_finite() {
                return Err(format!("{at}: wall.min must be a positive length in mm, not {}", wall.min));
            }
            for tag in &self.on {
                if !tags.contains(&tag.as_str()) {
                    return Err(format!(
                        "{at} ({}) scopes the wall to a tag \"{tag}\" nothing in the part writes{}",
                        self.sentence(),
                        known_tags(tags)
                    ));
                }
            }
            for name in &self.ignore {
                if !["feather", "edge"].contains(&name.as_str()) && !tags.contains(&name.as_str()) {
                    return Err(format!(
                        "{at} ({}) ignores \"{name}\", which is neither a tag the part writes nor a kind of thin \
                         reading (feather, edge){}",
                        self.sentence(),
                        known_tags(tags)
                    ));
                }
            }
        }
        if let Some(size) = &self.size {
            if size.is.is_none() && size.max.is_none() {
                return Err(format!(
                    "{at}: size says nothing; write size: {{ is: [80, 50, 6] }} for the part's size, or \
                     size: {{ max: [x, y, z] }} for a box it must fit in"
                ));
            }
            for (key, dims) in [("is", size.is), ("max", size.max)] {
                if let Some(d) = dims.filter(|d| d.iter().any(|d| !(*d > 0.0) || !d.is_finite())) {
                    return Err(format!(
                        "{at}: size.{key} is [x, y, z] in mm, each positive, not [{}, {}, {}]",
                        d[0], d[1], d[2]
                    ));
                }
            }
        }
        if let Some(holes) = &self.holes {
            let sentence = self.sentence();
            if !(holes.diameter > 0.0) || !holes.diameter.is_finite() {
                return Err(format!(
                    "{at} ({sentence}): holes.diameter is a positive diameter in mm, not {} — Ø6 is diameter: 6",
                    holes.diameter
                ));
            }
            if holes.count == Some(0) {
                return Err(format!(
                    "{at} ({sentence}): holes.count must be 1 or more; a part with no hole of a size has \
                     nothing for this check to read"
                ));
            }
            if let Some(n) = holes.count.filter(|n| !holes.at.is_empty() && *n != holes.at.len()) {
                return Err(format!(
                    "{at} ({sentence}): count is {n} but at lists {} places; give one place per hole, or drop count",
                    holes.at.len()
                ));
            }
            if holes.at.iter().flatten().any(|v| !v.is_finite()) {
                return Err(format!("{at} ({sentence}): every place in holes.at is two finite numbers in mm"));
            }
        }
        if let Some(feature) = &self.feature {
            let sentence = self.sentence();
            if feature.size.is_none() && feature.center.is_none() {
                return Err(format!(
                    "{at} ({sentence}) says nothing about the feature; give its size: [x, y, z], its \
                     center: [x, y, z], or both"
                ));
            }
            if feature.size.is_some_and(|d| d.iter().any(|d| !(*d >= 0.0) || !d.is_finite())) {
                return Err(format!("{at} ({sentence}): feature.size is [x, y, z] in mm, none negative"));
            }
            if feature.center.is_some_and(|c| c.iter().any(|v| !v.is_finite())) {
                return Err(format!("{at} ({sentence}): feature.center is [x, y, z] in mm"));
            }
            if !tags.contains(&feature.tag.as_str()) {
                return Err(format!(
                    "{at} ({sentence}) names a tag \"{}\" nothing in the part writes; tag the feature's \
                     cutter or body with .tag(\"{}\"){}",
                    feature.tag,
                    feature.tag,
                    known_tags(tags)
                ));
            }
        }
        if let Some(stands) = &self.stands_on {
            if !(stands.at_least > 0.0 && stands.at_least <= 1.0) {
                return Err(format!(
                    "{at}: standsOn.atLeast is a fraction of the footprint, above 0 and at most 1, not {}",
                    stands.at_least
                ));
            }
        }
        if let Some(n) = self.bodies {
            if n == 0 {
                return Err(format!("{at}: bodies must be 1 or more"));
            }
        }
        if self.watertight == Some(false) {
            return Err(format!(
                "{at}: watertight: true is the only value; a part meant to be open is a surface, which the reply says"
            ));
        }
        Ok(())
    }
}

/// The motion a check describes, by reference into it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion<'a> {
    Turn(&'a TurnCheck),
    Slide(&'a SlideCheck),
}

/// The most a body may turn in one check: a screw is a turn and a slide at
/// once, which this check does not do.
pub const MAX_TURN_DEGREES: f64 = 360.0;

impl Motion<'_> {
    pub fn body(&self) -> &str {
        match self {
            Motion::Turn(t) => &t.body,
            Motion::Slide(s) => &s.body,
        }
    }

    /// The axis or direction as written.
    pub fn direction(&self) -> &Direction {
        match self {
            Motion::Turn(t) => &t.about,
            Motion::Slide(s) => &s.along,
        }
    }

    /// From and to, in the check's own unit: degrees for a turn, mm for a slide.
    pub fn range(&self) -> [f64; 2] {
        match self {
            Motion::Turn(t) => t.degrees,
            Motion::Slide(s) => s.mm,
        }
    }

    /// `°` or ` mm`, as a sentence writes the parameter.
    pub fn unit(&self) -> &'static str {
        match self {
            Motion::Turn(_) => "°",
            Motion::Slide(_) => " mm",
        }
    }

    /// `turns lid about x at (0, -28, 16.2) 0° to -170°`.
    pub fn sentence(&self) -> String {
        let [from, to] = self.range().map(legible);
        let unit = self.unit();
        match self {
            Motion::Turn(t) => {
                let [x, y, z] = t.at.map(legible);
                format!("turns {} about {} at ({x}, {y}, {z}) {from}{unit} to {to}{unit}", t.body, t.about.name())
            }
            Motion::Slide(s) => format!("slides {} along {} {from}{unit} to {to}{unit}", s.body, s.along.name()),
        }
    }

    fn validate(&self, at: &str, sentence: &str, bodies: &[&str]) -> Result<(), String> {
        let body = self.body();
        if bodies.is_empty() {
            return Err(format!(
                "{at} ({sentence}) moves a body, but the part returns one shape; return an object of named \
                 bodies — return {{ base, lid, checks }} — for a check that moves one against another"
            ));
        }
        if !bodies.contains(&body) {
            return Err(format!(
                "{at} ({sentence}) moves a body \"{body}\" the part does not return; its bodies are {}",
                bodies.iter().map(|b| format!("\"{b}\"")).collect::<Vec<_>>().join(", ")
            ));
        }
        let key = match self {
            Motion::Turn(_) => "turns.about",
            Motion::Slide(_) => "slides.along",
        };
        self.direction().unit().map_err(|why| format!("{at} ({sentence}): {key} {why}"))?;
        if let Motion::Turn(t) = self {
            if t.at.iter().any(|v| !v.is_finite()) {
                return Err(format!("{at} ({sentence}): turns.at is a point on the axis, [x, y, z] in mm"));
            }
        }
        let [from, to] = self.range();
        let (key, unit) = match self {
            Motion::Turn(_) => ("turns.degrees", "degrees"),
            Motion::Slide(_) => ("slides.mm", "mm"),
        };
        if !from.is_finite() || !to.is_finite() {
            return Err(format!("{at} ({sentence}): {key} is [from, to] in {unit}, both finite"));
        }
        if from == to {
            return Err(format!(
                "{at} ({sentence}): {key} is [from, to] with some travel between them; {from} to {to} is one pose, \
                 which a clear or interferes check reads"
            ));
        }
        if matches!(self, Motion::Turn(_)) && (to - from).abs() > MAX_TURN_DEGREES {
            return Err(format!(
                "{at} ({sentence}): a turn of {} degrees is more than one revolution; a screw is a turn and a slide at once, \
                 which this check does not do — check one turn of at most {MAX_TURN_DEGREES}",
                (to - from).abs()
            ));
        }
        Ok(())
    }
}

impl HolesCheck {
    pub fn axis(&self) -> Axis {
        self.axis.unwrap_or(Axis::Z)
    }

    /// How many holes the check asks for, if it says.
    pub fn wanted(&self) -> Option<usize> {
        self.count.or((!self.at.is_empty()).then_some(self.at.len()))
    }

    /// `holes Ø6 ×4 through along z at (-30, -15) (30, -15) …`.
    pub fn sentence(&self) -> String {
        let mut s = format!("holes Ø{}", self.diameter);
        if let Some(n) = self.wanted() {
            s.push_str(&format!(" ×{n}"));
        }
        match self.through {
            Some(true) => s.push_str(" through"),
            Some(false) => s.push_str(" blind"),
            None => {}
        }
        s.push_str(&format!(" along {}", self.axis().name()));
        if !self.at.is_empty() {
            s.push_str(" at");
            for [a, b] in &self.at {
                s.push_str(&format!(" ({a}, {b})"));
            }
        }
        s
    }
}

/// `80×50×6`: a size as a sentence writes it.
pub fn dimensions([x, y, z]: [f64; 3]) -> String {
    format!("{x}×{y}×{z}")
}

fn known_tags(tags: &[&str]) -> String {
    if tags.is_empty() {
        "; the part writes no tags".to_string()
    } else {
        format!("; its tags are {}", tags.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", "))
    }
}

/// The key a written one means, if any: `clearance` is `atLeast`, and a
/// key spelled with other case or underscores is its own.
pub fn meant(key: &str) -> Option<&'static str> {
    let normal: String = key.chars().filter(|c| !matches!(c, '_' | '-' | ' ')).flat_map(char::to_lowercase).collect();
    if let Some(known) = KEYS.iter().find(|k| k.to_ascii_lowercase() == normal) {
        return Some(known);
    }
    SYNONYMS.iter().find(|(written, _)| *written == normal).map(|(_, key)| *key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(json: serde_json::Value) -> Check {
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn a_check_reads_one_head_key() {
        let check = read(serde_json::json!({ "clear": ["top", "stacks"], "atLeast": 0.2, "why": "coins" }));
        assert_eq!(check.kind(), Ok(CheckKind::Clear));
        assert_eq!(check.sentence(), "clear top↔stacks atLeast 0.2");
        let none = read(serde_json::json!({ "why": "nothing" }));
        assert!(none.kind().unwrap_err().contains("names nothing to check"));
        let two = read(serde_json::json!({ "clear": ["a", "b"], "wall": { "min": 1 } }));
        assert!(two.kind().unwrap_err().contains("clear and wall at once"));
    }

    #[test]
    fn an_unknown_key_is_refused_by_serde_and_its_synonym_is_known() {
        let err = serde_json::from_value::<Check>(serde_json::json!({ "clear": ["a", "b"], "clearance": 0.2 }))
            .unwrap_err()
            .to_string();
        assert!(err.contains("unknown field `clearance`"), "{err}");
        assert_eq!(meant("clearance"), Some("atLeast"));
        assert_eq!(meant("thickness"), Some("wall"));
        assert_eq!(meant("stands_on"), Some("standsOn"));
        assert_eq!(meant("lattice"), None);
    }

    #[test]
    fn a_depth_and_a_contact_belong_to_the_kinds_that_measure_them() {
        let bodies = ["coin", "arm"];
        let catch = read(serde_json::json!({ "interferes": ["coin", "arm"], "deeperThan": 0.3 }));
        catch.validate(1, &bodies, &[], None).unwrap();
        assert_eq!(catch.sentence(), "interferes coin↔arm deeperThan 0.3");
        let seat = read(serde_json::json!({ "touching": ["coin", "arm"], "contactAtLeast": 20 }));
        seat.validate(1, &bodies, &[], None).unwrap();
        let wrong = read(serde_json::json!({ "clear": ["coin", "arm"], "deeperThan": 0.3 }));
        assert!(wrong.validate(1, &bodies, &[], None).unwrap_err().contains("only interferes and a motion with catches read"));
        let also = read(serde_json::json!({ "interferes": ["coin", "arm"], "contactAtLeast": 1 }));
        assert!(also.validate(1, &bodies, &[], None).unwrap_err().contains("only touching reads"));
        assert_eq!(meant("depth"), Some("deeperThan"));
        assert_eq!(meant("contact_mm2"), Some("contactAtLeast"));
    }

    #[test]
    fn a_gap_beside_a_contact_belongs_to_touching() {
        let bodies = ["lid", "base"];
        let seated = read(serde_json::json!({ "touching": ["lid", "base"], "gapAtLeast": 0.2, "gapAtMost": 0.5 }));
        seated.validate(1, &bodies, &[], None).unwrap();
        assert_eq!(seated.sentence(), "touching lid↔base gapAtLeast 0.2 gapAtMost 0.5");
        let apart = read(serde_json::json!({ "clear": ["lid", "base"], "gapAtMost": 0.5 }));
        assert!(apart.validate(1, &bodies, &[], None).unwrap_err().contains("only touching reads: the gap beside a contact"));
        let crossed = read(serde_json::json!({ "touching": ["lid", "base"], "gapAtLeast": 0.5, "gapAtMost": 0.2 }));
        assert!(crossed.validate(1, &bodies, &[], None).unwrap_err().contains("gapAtLeast 0.5 is above gapAtMost 0.2"));
    }

    /// A request's numbers, written as checks: what each says back, and the
    /// mistakes a model makes writing them refused with the fix.
    #[test]
    fn a_request_reads_as_size_holes_and_a_feature() {
        let size = read(serde_json::json!({ "size": { "is": [80, 50, 6] } }));
        size.validate(1, &[], &[], None).unwrap();
        assert_eq!(size.sentence(), "size is 80×50×6");
        let both = read(serde_json::json!({ "size": { "is": [80, 50, 6], "max": [100, 60, 10] } }));
        assert_eq!(both.sentence(), "size is 80×50×6 max 100×60×10");
        let neither = read(serde_json::json!({ "size": {} }));
        assert!(neither.validate(1, &[], &[], None).unwrap_err().contains("size: { is: [80, 50, 6] }"));

        let holes = read(serde_json::json!({ "holes": { "diameter": 6, "through": true, "at": [[-30, -15], [30, 15]] } }));
        holes.validate(1, &[], &[], None).unwrap();
        assert_eq!(holes.kind(), Ok(CheckKind::Holes));
        assert_eq!(holes.sentence(), "holes Ø6 ×2 through along z at (-30, -15) (30, 15)");
        let counted = read(serde_json::json!({ "holes": { "diameter": 3.4, "count": 4, "axis": "x" } }));
        assert_eq!(counted.sentence(), "holes Ø3.4 ×4 along x");
        let disagree = read(serde_json::json!({ "holes": { "diameter": 6, "count": 4, "at": [[0, 0]] } }));
        assert!(disagree.validate(1, &[], &[], None).unwrap_err().contains("count is 4 but at lists 1 places"));
        let radius = serde_json::from_value::<Check>(serde_json::json!({ "holes": { "radius": 3 } })).unwrap_err();
        assert!(radius.to_string().contains("unknown field `radius`"), "{radius}");
        assert_eq!(meant("hole"), Some("holes"));

        let notch = read(serde_json::json!({ "feature": { "tag": "notch", "size": [10, 8, 6], "center": [0, 21, 0] } }));
        notch.validate(1, &[], &["notch"], None).unwrap();
        assert_eq!(notch.sentence(), "feature notch size 10×8×6 center (0, 21, 0)");
        let untagged = notch.validate(1, &[], &["plate"], None).unwrap_err();
        assert!(untagged.contains("names a tag \"notch\" nothing in the part writes"), "{untagged}");
        let empty = read(serde_json::json!({ "feature": { "tag": "notch" } }));
        assert!(empty.validate(1, &[], &["notch"], None).unwrap_err().contains("its size: [x, y, z], its center"));
    }

    /// A hinge and a drawer, written as checks: what each says back, the
    /// bodies it reads against when none are named, and the mistakes refused.
    #[test]
    fn a_motion_names_its_body_its_axis_and_what_it_moves_against() {
        let bodies = ["base", "lid", "object"];
        let fold = read(serde_json::json!({
            "turns": { "body": "lid", "about": "x", "at": [0, -28, 16.2], "degrees": [0, -170] },
            "clearOf": ["base", "object"], "atLeast": 0.3
        }));
        fold.validate(1, &bodies, &[], None).unwrap();
        assert_eq!(fold.kind(), Ok(CheckKind::Turns));
        assert_eq!(fold.sentence(), "turns lid about x at (0, -28, 16.2) 0° to -170° clearOf base,object atLeast 0.3");
        assert_eq!(fold.against(&bodies), vec!["base", "object"]);
        assert_eq!(fold.turns.as_ref().unwrap().about.unit().unwrap(), [1.0, 0.0, 0.0]);

        let latch = read(serde_json::json!({
            "turns": { "body": "lid", "about": "-x", "at": [0, -28, 16.2], "degrees": [-170, -180] },
            "catches": "base", "deeperThan": 0.2
        }));
        latch.validate(2, &bodies, &[], None).unwrap();
        assert_eq!(latch.sentence(), "turns lid about -x at (0, -28, 16.2) -170° to -180° catches base deeperThan 0.2");
        assert_eq!(latch.against(&bodies), vec!["base"]);
        assert_eq!(latch.turns.as_ref().unwrap().about.unit().unwrap(), [-1.0, 0.0, 0.0]);

        let drawer = read(serde_json::json!({ "slides": { "body": "lid", "along": [0, 2, 0], "mm": [0, 60] }, "clearOf": "base" }));
        drawer.validate(3, &bodies, &[], None).unwrap();
        assert_eq!(drawer.kind(), Ok(CheckKind::Slides));
        assert_eq!(drawer.sentence(), "slides lid along (0, 2, 0) 0 mm to 60 mm clearOf base");
        assert_eq!(drawer.slides.as_ref().unwrap().along.unit().unwrap(), [0.0, 1.0, 0.0]);

        let unnamed = read(serde_json::json!({ "slides": { "body": "lid", "along": "y", "mm": [0, 60] }, "atLeast": 0.5 }));
        unnamed.validate(4, &bodies, &[], None).unwrap();
        assert_eq!(unnamed.against(&bodies), vec!["base", "object"]);
        assert_eq!(unnamed.sentence(), "slides lid along y 0 mm to 60 mm atLeast 0.5");

        let err = |json: serde_json::Value| read(json).validate(5, &bodies, &[], None).unwrap_err();
        let turn = |extra: serde_json::Value| {
            let mut check = serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, -28, 16.2], "degrees": [0, -170] } });
            for (k, v) in extra.as_object().unwrap() {
                check[k] = v.clone();
            }
            check
        };
        assert!(err(turn(serde_json::json!({ "clearOf": ["base"], "catches": "base" }))).contains("both clearOf and catches"));
        assert!(err(turn(serde_json::json!({ "catches": "base" }))).contains("catches needs deeperThan"));
        assert!(err(turn(serde_json::json!({ "clearOf": ["lid"] }))).contains("against itself"));
        assert!(err(turn(serde_json::json!({ "clearOf": ["hinge"] }))).contains("names a body \"hinge\""));
        assert!(err(turn(serde_json::json!({ "catches": "base", "deeperThan": 0.2, "atLeast": 0.3 }))).contains("has atLeast"));
        assert!(err(turn(serde_json::json!({ "clearOf": ["base"], "deeperThan": 0.2 }))).contains("has deeperThan"));
        let screw = err(serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, 0, 0], "degrees": [0, 720] } }));
        assert!(screw.contains("more than one revolution"), "{screw}");
        let still = err(serde_json::json!({ "slides": { "body": "lid", "along": "y", "mm": [5, 5] } }));
        assert!(still.contains("is one pose"), "{still}");
        let nowhere = err(serde_json::json!({ "slides": { "body": "lid", "along": [0, 0, 0], "mm": [0, 5] } }));
        assert!(nowhere.contains("points nowhere"), "{nowhere}");
        let diagonal = err(serde_json::json!({ "turns": { "body": "lid", "about": "xy", "at": [0, 0, 0], "degrees": [0, 90] } }));
        assert!(diagonal.contains("\"xy\" is not an axis"), "{diagonal}");
        let missing = err(serde_json::json!({ "turns": { "body": "pin", "about": "x", "at": [0, 0, 0], "degrees": [0, 90] } }));
        assert!(missing.contains("moves a body \"pin\" the part does not return"), "{missing}");
        let alone = read(serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, 0, 0], "degrees": [0, 90] } }));
        assert!(alone.validate(1, &[], &[], None).unwrap_err().contains("the part returns one shape"));
        let only = read(serde_json::json!({ "turns": { "body": "lid", "about": "x", "at": [0, 0, 0], "degrees": [0, 90] } }));
        assert!(only.validate(1, &["lid"], &[], None).unwrap_err().contains("no body to read \"lid\" against"));
        let stray = err(serde_json::json!({ "clear": ["base", "lid"], "clearOf": ["object"] }));
        assert!(stray.contains("has clearOf, which only turns and slides read"), "{stray}");
        assert_eq!(meant("rotates"), Some("turns"));
        assert_eq!(meant("latches"), Some("catches"));
        assert_eq!(meant("clear_of"), Some("clearOf"));
        let flat = serde_json::from_value::<Check>(serde_json::json!({ "turns": "lid", "about": "x" })).unwrap_err().to_string();
        assert!(flat.contains("unknown field `about`") || flat.contains("invalid type"), "{flat}");
    }

    #[test]
    fn validation_names_the_body_and_the_tag_it_cannot_find() {
        let bodies = ["top", "stacks"];
        let check = read(serde_json::json!({ "clear": ["top", "stack"] }));
        let err = check.validate(1, &bodies, &[], None).unwrap_err();
        assert_eq!(
            err,
            "check 1 (clear top↔stack) names a body \"stack\" the part does not return; its bodies are \"top\", \"stacks\""
        );
        let wall = read(serde_json::json!({ "wall": { "min": 1 }, "on": ["cups"] }));
        let err = wall.validate(2, &bodies, &["lip"], None).unwrap_err();
        assert!(err.starts_with("check 2 (wall min 1 on cups) scopes the wall to a tag \"cups\" nothing in the part writes; its tags are \"lip\""), "{err}");
        let feather = read(serde_json::json!({ "wall": { "min": 1 }, "ignore": ["feather"] }));
        feather.validate(3, &bodies, &[], None).unwrap();
        let one = read(serde_json::json!({ "clear": ["top", "stacks"] }));
        assert!(one.validate(1, &[], &[], None).unwrap_err().contains("the part returns one shape"));
        let least = read(serde_json::json!({ "touching": ["top", "stacks"], "atLeast": 1 }));
        assert!(least.validate(1, &bodies, &[], None).unwrap_err().contains("only clear, interferes, moves and a motion with clearOf read"));
        let open = read(serde_json::json!({ "watertight": false }));
        assert!(open.validate(1, &[], &[], None).unwrap_err().contains("watertight: true is the only value"));
    }

    /// The key-hook mechanism's checks: what each says back, which pairs a
    /// moves check reads once the pushes pairs are taken out, and the
    /// mistakes refused with the fix.
    #[test]
    fn a_mechanism_check_reads_its_pairs_and_refuses_what_it_cannot_prove() {
        let bodies = ["box", "lever", "pusher", "lift", "glasses"];
        let linkage = serde_json::from_value::<crate::mechanism::Mechanism>(serde_json::json!({ "joints": [
            { "body": "lever", "turns": { "about": "y", "at": [-30, 0, 42] }, "knots": [[0, 0], [1, -18]] },
            { "body": "pusher", "slides": { "along": "x" }, "knots": [[0, 0], [1, 12]] },
            { "body": "lift", "slides": { "along": "z" }, "knots": [[0, 0], [1, 7]] },
            { "body": "glasses", "on": "lift" }
        ] }))
        .unwrap()
        .resolve()
        .unwrap();
        let all = read(serde_json::json!({ "moves": "all", "atLeast": 0.3 }));
        all.validate(1, &bodies, &[], Some(&linkage)).unwrap();
        assert_eq!(all.kind(), Ok(CheckKind::Moves));
        assert_eq!(all.sentence(), "moves all atLeast 0.3");
        let push = read(serde_json::json!({ "pushes": ["lever", "pusher"], "within": 0.15 }));
        push.validate(2, &bodies, &[], Some(&linkage)).unwrap();
        assert_eq!(push.kind(), Ok(CheckKind::Pushes));
        assert_eq!(push.sentence(), "pushes lever↔pusher within 0.15");
        let checks = [all.clone(), push.clone()];
        let pairs = all.moving_pairs(&linkage, &bodies, &checks);
        assert!(!pairs.contains(&["lever", "pusher"]), "a pushed pair is meant to touch");
        assert!(!pairs.contains(&["lift", "glasses"]), "riding together");
        assert!(pairs.contains(&["box", "lever"]) && pairs.contains(&["pusher", "glasses"]));
        assert_eq!(pairs.len(), 8);
        let some = read(serde_json::json!({ "moves": ["glasses"], "atLeast": 0.3 }));
        some.validate(3, &bodies, &[], Some(&linkage)).unwrap();
        assert_eq!(some.sentence(), "moves glasses atLeast 0.3");
        assert_eq!(some.moving_pairs(&linkage, &bodies, &checks), [["box", "glasses"], ["lever", "glasses"], ["pusher", "glasses"]]);

        let err = |json: serde_json::Value| read(json).validate(4, &bodies, &[], Some(&linkage)).unwrap_err();
        assert!(all.validate(1, &bodies, &[], None).unwrap_err().contains("declares none"));
        assert!(err(serde_json::json!({ "moves": "lever" })).contains("write moves: [\"lever\"]"));
        assert!(err(serde_json::json!({ "moves": [] })).contains("names no body"));
        assert!(err(serde_json::json!({ "moves": ["pin"] })).contains("names a body \"pin\""));
        assert!(err(serde_json::json!({ "pushes": ["lever", "lever"], "within": 0.1 })).contains("same body twice"));
        let rigid = err(serde_json::json!({ "pushes": ["lift", "glasses"], "within": 0.1 }));
        assert!(rigid.contains("never move relative to each other"), "{rigid}");
        assert!(err(serde_json::json!({ "pushes": ["lever", "pusher"] })).contains("pushes needs within"));
        assert!(err(serde_json::json!({ "pushes": ["lever", "pusher"], "within": 0 })).contains("above 0, not 0"));
        assert!(err(serde_json::json!({ "clear": ["lever", "pusher"], "within": 0.1 })).contains("has within, which only pushes reads"));
        assert!(err(serde_json::json!({ "moves": "all", "deeperThan": 0.1 })).contains("has deeperThan"));
        assert_eq!(meant("during"), Some("moves"));
        assert_eq!(meant("moving"), Some("moves"));
        assert_eq!(meant("drives"), Some("pushes"));
        assert_eq!(meant("contacts"), Some("pushes"));
        assert_eq!(meant("tolerance"), Some("within"));
    }
}
