//! A press fit, read off two solids that interfere: a round body sunk
//! coaxially into a round hole smaller than it. The solid the two share is
//! then a tube whose inner wall is the bore and whose outer wall is the pin,
//! so both exact cylinders are found there and no face of either body is
//! searched. Geometry only: what the stretch means is the reader's to say.
//! docs/NEXT.md, "A press fit that cracks its hole".

use crate::protocol::PressFit;
use glam::DVec3;
use opencascade::adhoc::AdHocShape;
use opencascade::inspect::{CurveType, SurfaceType};
use opencascade::primitives::{Edge, PointState, Shape};

/// How far apart two axes may lie, mm, and be one axis.
pub const COAXIAL_MM: f64 = 1e-6;
/// How far two axis directions may differ, as unit vectors, and be parallel.
const PARALLEL: f64 = 1e-9;
/// How near two radii are one cylinder's, mm.
const SAME_RADIUS_MM: f64 = 1e-9;
/// The least a pin is larger than its bore, and the least the two overlap along the axis, mm.
const LEAST_MM: f64 = 1e-6;
/// How far past each wall a point is taken to say which body is there, mm.
const NUDGE_MM: f64 = 1e-4;
/// How many directions round the axis are tried for one where the tube has material.
const DIRECTIONS: usize = 16;
/// `Precision::Confusion()`, as `backend::CLASSIFY_TOLERANCE_MM`.
const CLASSIFY_TOLERANCE_MM: f64 = 1e-7;
/// How near the bore's circle an edge of the section lies on it, mm.
const ON_BORE_MM: f64 = 1e-6;

/// One seat of a pair: the bore of one body and the round wall of the other sunk into it.
#[derive(Debug, Clone)]
pub struct Seat {
    /// Whether the first of the two solids holds the bore.
    pub hole_is_first: bool,
    /// Unit, its largest component positive.
    pub axis: DVec3,
    /// On the axis, where the two walls begin and end overlapping along it.
    pub from: DVec3,
    pub to: DVec3,
    pub bore_radius: f64,
    pub pin_radius: f64,
    pub ring_closed: bool,
    /// How many seats the pair has; this is the one whose bore is opened most for its size.
    pub seats: usize,
}

impl Seat {
    /// The seat between bodies `a` and `b`, the first and second solid it was read off.
    pub fn named(&self, a: &str, b: &str) -> PressFit {
        let (hole, pin) = if self.hole_is_first { (a, b) } else { (b, a) };
        PressFit {
            hole: hole.to_owned(),
            pin: pin.to_owned(),
            axis: self.axis.to_array(),
            from_mm: self.from.to_array(),
            to_mm: self.to.to_array(),
            length_mm: (self.to - self.from).length(),
            bore_radius_mm: self.bore_radius,
            pin_radius_mm: self.pin_radius,
            interference_mm: self.pin_radius - self.bore_radius,
            ring_closed: self.ring_closed,
            axis_along_print: None,
            seats: self.seats,
        }
    }
}

/// Every face of one radius on one axis line, and how far along it they reach.
struct Band {
    axis: DVec3,
    /// The point of the axis line nearest the origin.
    foot: DVec3,
    radius: f64,
    low: f64,
    high: f64,
}

/// The seat of `first` and `second`, which share the solid `common`. `None`
/// unless that solid has two exact cylinders on one axis, one inside the
/// other, with its material between them, the bore's body beyond the outer
/// and the pin's within the inner.
pub fn seat(first: &Shape, second: &Shape, common: &Shape) -> Option<Seat> {
    let bands = bands(common)?;
    let mut seats: Vec<Seat> = Vec::new();
    for bore in &bands {
        for pin in &bands {
            let coaxial = (bore.axis - pin.axis).length() <= PARALLEL && (bore.foot - pin.foot).length() <= COAXIAL_MM;
            let (low, high) = (bore.low.max(pin.low), bore.high.min(pin.high));
            if !coaxial || pin.radius - bore.radius < LEAST_MM || high - low < LEAST_MM {
                continue;
            }
            let middle = bore.foot + bore.axis * (0.5 * (low + high));
            let Some(hole_is_first) = holds_the_bore(first, second, common, middle, bore.axis, bore.radius, pin.radius) else {
                continue;
            };
            seats.push(Seat {
                hole_is_first,
                axis: bore.axis,
                from: bore.foot + bore.axis * low,
                to: bore.foot + bore.axis * high,
                bore_radius: bore.radius,
                pin_radius: pin.radius,
                ring_closed: false,
                seats: 0,
            });
        }
    }
    let opened = |seat: &Seat| (seat.pin_radius - seat.bore_radius) / seat.bore_radius;
    let count = seats.len();
    let mut most = seats.into_iter().max_by(|a, b| opened(a).total_cmp(&opened(b)).then((a.to - a.from).length().total_cmp(&(b.to - b.from).length())))?;
    let hole = if most.hole_is_first { first } else { second };
    most.ring_closed = ring_closed(hole, 0.5 * (most.from + most.to), most.axis, most.bore_radius)?;
    most.seats = count;
    Some(most)
}

/// The cylinders of `shape` by axis line and radius, read straight off each
/// solid's cylindrical faces without dumping the whole shape to JSON.
fn bands(shape: &Shape) -> Option<Vec<Band>> {
    let mut bands: Vec<Band> = Vec::new();
    for solid in shape.solids() {
        for face in solid.faces() {
            let Some(surface) = face.surface_info() else { continue };
            if surface.kind != SurfaceType::Cylinder {
                continue;
            }
            let (Some(origin), Some(raw_axis), Some(radius)) = (surface.origin, surface.axis, surface.radius) else {
                continue;
            };
            let mut axis = raw_axis.normalize();
            let widest = axis.abs().max_element();
            if axis.to_array().into_iter().find(|c| c.abs() == widest).is_some_and(|c| c < 0.0) {
                axis = -axis;
            }
            let foot = origin - axis * origin.dot(axis);
            let (mut low, mut high) = (f64::INFINITY, f64::NEG_INFINITY);
            for edge in face.edges() {
                let Some(curve) = edge.curve_info() else { continue };
                match curve.kind {
                    CurveType::Line | CurveType::Circle => {
                        for p in [curve.start, curve.end] {
                            let t = p.dot(axis);
                            low = low.min(t);
                            high = high.max(t);
                        }
                    }
                    _ => {
                        for p in [curve.start, curve.end].into_iter().chain(edge.approximation_segments()) {
                            let t = p.dot(axis);
                            low = low.min(t);
                            high = high.max(t);
                        }
                    }
                }
            }
            if !low.is_finite() {
                continue;
            }
            let same = |band: &&mut Band| {
                (band.axis - axis).length() <= PARALLEL && (band.foot - foot).length() <= COAXIAL_MM && (band.radius - radius).abs() <= SAME_RADIUS_MM
            };
            match bands.iter_mut().find(same) {
                Some(band) => (band.low, band.high) = (band.low.min(low), band.high.max(high)),
                None => bands.push(Band { axis, foot, radius, low, high }),
            }
        }
    }
    Some(bands)
}

/// Which body holds the bore, `Some(true)` for the first: where the shared
/// solid has material between the two walls, one body is beyond the outer
/// wall and not within the inner, and the other the reverse. `None` when
/// neither reads so, which is two walls that are no bore and pin.
fn holds_the_bore(first: &Shape, second: &Shape, common: &Shape, middle: DVec3, axis: DVec3, bore: f64, pin: f64) -> Option<bool> {
    let seed = if axis.x.abs() < 0.9 { DVec3::X } else { DVec3::Y };
    let e1 = axis.cross(seed).normalize();
    let e2 = axis.cross(e1);
    // Off the frame's own directions, where a slit or a seam is most often drawn.
    let out = |k: usize| {
        let turn = 0.1 + std::f64::consts::TAU * k as f64 / DIRECTIONS as f64;
        e1 * turn.cos() + e2 * turn.sin()
    };
    let between: Vec<DVec3> = (0..DIRECTIONS).map(|k| middle + out(k) * (0.5 * (bore + pin))).collect();
    let k = common.classify_points(&between, CLASSIFY_TOLERANCE_MM).iter().position(|state| *state == PointState::Inside)?;
    let walls = [middle + out(k) * (pin + NUDGE_MM), middle + out(k) * (bore - NUDGE_MM)];
    let read = |shape: &Shape| {
        let states = shape.classify_points(&walls, CLASSIFY_TOLERANCE_MM);
        (states[0], states[1])
    };
    match (read(first), read(second)) {
        ((PointState::Inside, PointState::Outside), (PointState::Outside, PointState::Inside)) => Some(true),
        ((PointState::Outside, PointState::Inside), (PointState::Inside, PointState::Outside)) => Some(false),
        _ => None,
    }
}

/// Whether the bore's circle, where the plane through `at` square to `axis`
/// cuts `hole`, bounds a hole of that section: `Some(false)` when any of it
/// lies on a section's outer boundary, which a slit out of the bore makes
/// it. `None` when the section shows no such circle.
fn ring_closed(hole: &Shape, at: DVec3, axis: DVec3, bore: f64) -> Option<bool> {
    let (low, high) = hole.bounds_enclosing()?;
    let plane = opencascade::surfacing::plane_face(at, axis, (high - low).length() + (at - 0.5 * (low + high)).length()).ok()?;
    let mut section = AdHocShape(plane);
    section.intersect(hole);
    let on_bore = |edge: &Edge| {
        [edge.start_point(), edge.end_point(), edge.middle().0].into_iter().all(|p| {
            let from_axis = p - at;
            ((from_axis - axis * from_axis.dot(axis)).length() - bore).abs() <= ON_BORE_MM
        })
    };
    let mut found = false;
    for face in section.0.faces() {
        if face.outer_wire().edges().any(|edge| on_bore(&edge)) {
            return Some(false);
        }
        found |= face.edges().any(|edge| on_bore(&edge));
    }
    found.then_some(true)
}
