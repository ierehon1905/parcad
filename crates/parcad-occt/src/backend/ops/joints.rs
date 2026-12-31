//! What two printed pieces are put together with: pins across a flat cut, the
//! number both sides carry, and the room round a piece let into a pocket.

use std::cell::RefCell;
use std::collections::HashMap;

use glam::DVec2;
use parcad_core::pins::{Pins, END_ROOM_MM};

use crate::backend::*;
use crate::room::{Room, Slice};

/// Plastic left round a pin's hole and under it, mm: three lines of a 0.4 nozzle.
const WALL_MM: f64 = 1.2;
/// Widths across the flats a pin is given when the script says none, the widest that fits, mm.
const ACROSS_MM: [f64; 7] = [12.0, 10.0, 8.0, 7.0, 6.0, 5.0, 4.0];
/// How deep it goes into each side then, in its own widths.
const DEEP_IN_WIDTHS: [f64; 3] = [2.0, 1.5, 1.0];
/// Clear of the edges round a mark, mm, and of the far side under it.
const MARK_CLEAR_MM: f64 = 1.0;
const MARK_FLOOR_MM: f64 = 0.4;
/// How much smaller than drawn a mark is made to fit, the largest first.
const MARK_SIZES: [f64; 6] = [1.0, 0.85, 0.7, 0.6, 0.5, 0.42];
/// A slice this far in from a flat lies in the flat's own outline, mm.
const JUST_INSIDE_MM: f64 = 0.01;
/// A flat this near an end of the solid is that end, mm: a measured extent carries the shape's own tolerance.
const ON_AN_END_MM: f64 = 1e-5;
/// How far a wall may lean over its whole height and still run straight, mm: a tenth of the usual gap.
const STRAIGHT_MM: f64 = 0.02;

fn unit(way: Option<V3>, id: NodeId, label: &str) -> Result<DVec3> {
    let way = way.map_or(DVec3::Z, v);
    if !(way.is_finite() && way.length() > 1e-9) {
        bail!("node {id} ({label}) is given the way ({}, {}, {}), which points nowhere", way.x, way.y, way.z);
    }
    Ok(way.normalize())
}

/// The plane's two axes with the third along `up`: the second as near `upright` as it can lie.
fn frame_on(up: DVec3, upright: DVec3) -> Option<[DVec3; 3]> {
    let y = (upright - up * upright.dot(up)).try_normalize()?;
    Some([y.cross(up), y, up])
}

fn turned_onto(shape: &Shape, [x, y, up]: [DVec3; 3]) -> Shape {
    let (axis, angle) = glam::DQuat::from_mat3(&glam::DMat3::from_cols(x, y, up)).to_axis_angle();
    if angle.abs() < 1e-12 { shape.clone() } else { shape.rotated(DVec3::ZERO, axis, angle) }
}

fn extent(solid: &Shape, [x, y, up]: [DVec3; 3], id: NodeId, label: &str) -> Result<(DVec3, DVec3)> {
    crate::stepped::in_frame(solid, x, y, up).bounds_optimal().ok_or_else(|| anyhow::anyhow!("node {id} ({label}) is given a shape with no extent"))
}

/// Far enough from the origin to cover the solid from any plane through it.
fn reach((low, high): (DVec3, DVec3)) -> f64 {
    low.abs().max(high.abs()).max_element() * 2.0 + 10.0
}

#[derive(Clone)]
struct Placed {
    frame: [DVec3; 3],
    plane: f64,
    across: f64,
    deep: f64,
    at: Vec<DVec2>,
}

impl Placed {
    /// The outline at `at` grown by `by` all round, at `height` along the frame.
    fn outline(&self, pins: &Pins, at: DVec2, by: f64, height: f64) -> Result<Wire> {
        let [x, y, up] = self.frame;
        let section = pins.section(self.across).map_err(|e| anyhow::anyhow!(e))?;
        let place = |[a, b]: [f64; 2]| x * (at.x + a) + y * (at.y + b) + up * height;
        let (wire, fitted) = section_wire_fitted(&section, place, "pin")?;
        checked_face(&section, &wire, &fitted, "pin")?;
        if by > 0.0 { inset_wire(&wire, -by, "pin", &place) } else { Ok(wire) }
    }

    /// The hole a pin stands in, through both sides of the cut and `further`
    /// at each end. The ready pin's ends in a point as steep as its own reach:
    /// whichever side prints with it overhead, the roof holds itself. A flat
    /// one sags onto the pin.
    fn hole(&self, pins: &Pins, at: DVec2, further: f64) -> Result<Shape> {
        let up = self.frame[2];
        let deep = self.deep + END_ROOM_MM + further;
        let (from, to) = (self.plane - deep, self.plane + deep);
        let wire = self.outline(pins, at, pins.gap, from)?;
        let straight = crate::stepped::outward(Shape::from(Face::from_wire(&wire).extrude(up * (to - from))));
        if pins.outline.is_some() {
            return Ok(straight);
        }
        let rise = pins.section(self.across).map_err(|e| anyhow::anyhow!(e))?.reach() + pins.gap * std::f64::consts::SQRT_2;
        let middle = self.frame[0] * at.x + self.frame[1] * at.y;
        let point = |height: f64, tip: f64| -> Result<Shape> {
            let foot = self.outline(pins, at, pins.gap, height)?;
            let sections = [LoftProfile::Wire(&foot), LoftProfile::Point(middle + up * tip)];
            Shape::loft_through(&sections, true).map(crate::stepped::outward).map_err(|e| anyhow::anyhow!("a pin's hole ends in a point: {e}"))
        };
        Ok(BooleanShape::fuse_all(&straight, &[point(from, from - rise)?, point(to, to + rise)?]).shape)
    }
}

thread_local! {
    /// Where the last cut's pins stand: its two sides and each pin ask in turn.
    static LAST_PLACED: RefCell<Option<(Shape, String, Placed)>> = const { RefCell::new(None) };
}

/// Where the pins of a cut stand and how large they are, on the whole shape
/// at the origin: a half drawn elsewhere has the same places, moved.
fn placed(doc: &Doc, id: NodeId, label: &str, child: NodeId, level: f64, up: Option<V3>, pins: &Pins) -> Result<Placed> {
    pins.validate().map_err(|e| anyhow::anyhow!("node {id} ({label}) {e}"))?;
    let up = unit(up, id, label)?;
    let Some(frame) = frame_on(up, v(pins.lying)) else {
        bail!("node {id} ({label}) has pins that lie the way the cut faces; `lying` is a way along the cut");
    };
    let whole = build_node(doc, child, DVec3::ZERO)?;
    let key = format!("{level} {up:?} {pins:?}");
    let kept = LAST_PLACED.with_borrow(|last| last.as_ref().filter(|(shape, asked, _)| shape.is_same(&whole.shape) && *asked == key).map(|(.., placed)| placed.clone()));
    if let Some(kept) = kept {
        return Ok(kept);
    }
    breadcrumb(&format!("find room for {} pins of node {id} ({label})", pins.count));
    let reach = reach(extent(&whole.shape, frame, id, label)?);
    let plane = level;
    let mut slices: HashMap<i64, bool> = HashMap::new();
    let mut fits = |across: f64, deep: f64| -> Result<Option<Placed>> {
        let radius = pins.section(across).map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?.reach();
        let inside = deep + END_ROOM_MM + WALL_MM;
        let heights = [0.0, -inside, inside, -inside / 2.0, inside / 2.0];
        // An end already known to lie outside the solid needs no slicing.
        if heights.iter().any(|h| slices.get(&((h * 1e3) as i64)) == Some(&false)) {
            return Ok(None);
        }
        let cut: Vec<Slice> = heights.iter().map(|h| Slice::of(&whole.shape, frame, plane + h, reach)).collect();
        for (h, slice) in heights.iter().zip(&cut) {
            slices.insert((h * 1e3) as i64, !slice.is_empty());
        }
        let Some(at) = Room::of(cut).and_then(|room| room.for_discs(pins.count, radius + pins.gap + WALL_MM, 4.0 * radius)) else { return Ok(None) };
        let placed = Placed { frame, plane, across, deep, at };
        // The slices are five; the whole of each hole is measured, with a wall beyond its ends.
        for at in &placed.at {
            let hole = placed.hole(pins, *at, WALL_MM)?;
            let held = BooleanShape::common(&hole, &whole.shape).shape.signed_volume().abs();
            if (held - hole.signed_volume().abs()).abs() > 1e-3 * hole.signed_volume().abs() {
                return Ok(None);
            }
        }
        Ok(Some(placed))
    };
    let widths: Vec<f64> = match (pins.across, &pins.outline) {
        (Some(across), _) => vec![across],
        // Its own outline has one size, which stands for the width.
        (None, Some(_)) => vec![2.0 * pins.section(0.0).map_err(|e| anyhow::anyhow!("node {id} ({label}): {e}"))?.reach()],
        (None, None) => ACROSS_MM.to_vec(),
    };
    let depths = |across: f64| pins.deep.map_or_else(|| DEEP_IN_WIDTHS.map(|w| w * across).to_vec(), |deep| vec![deep]);
    let mut tried = widths.iter().flat_map(|across| depths(*across).into_iter().map(|deep| (*across, deep)));
    let found = tried.find_map(|(across, deep)| fits(across, deep).transpose()).transpose()?;
    let Some(found) = found else {
        let asked = match (pins.across, pins.deep) {
            (Some(across), Some(deep)) => format!("{} pins {across} mm across going {deep} mm into each side", pins.count),
            (Some(across), None) => format!("{} pins {across} mm across", pins.count),
            (None, Some(deep)) => format!("{} pins going {deep} mm into each side", pins.count),
            (None, None) => format!("{} pins, even {} mm across", pins.count, ACROSS_MM[ACROSS_MM.len() - 1]),
        };
        let smaller = ACROSS_MM.iter().filter(|a| pins.outline.is_none() && pins.across.is_some_and(|asked| **a < asked));
        let takes = smaller.flat_map(|a| DEEP_IN_WIDTHS.map(|w| (*a, w * a))).find_map(|(a, deep)| fits(a, deep).ok().flatten());
        let fix = match takes {
            Some(takes) => format!("it takes them {} mm across going {} mm in: pins: {{ count: {}, across: {}, deep: {} }}", takes.across, takes.deep, pins.count, takes.across, takes.deep),
            None if pins.count > 1 => "ask for fewer, make them smaller, or cut where the part is thicker".to_owned(),
            None => "make it smaller, or cut where the part is thicker".to_owned(),
        };
        bail!("node {id} ({label}) cuts where there is no room for {asked}, with {WALL_MM} mm of wall round each: {fix}");
    };
    note(&format!("pins {} mm across, {} mm deep at {:.2?}", found.across, found.deep, found.at));
    LAST_PLACED.set(Some((whole.shape.clone(), key, found.clone())));
    Ok(found)
}

/// One side of a cut with the holes its pins stand in.
#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn with_pin_holes(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: NodeId, level: f64, up: Option<V3>, pins: &Pins, side: BuiltShape) -> Result<BuiltShape> {
    let placed = placed(doc, id, label, child, level, up, pins)?;
    let holes = placed.at.iter().map(|at| Ok(BuiltShape::tool(placed.hole(pins, *at, 0.0)?.translated(offset), &[]))).collect::<Result<Vec<_>>>()?;
    cut_into(side, holes, node.tag.as_deref(), offset)
}

/// A solid less `tools`, its frame and nothing else of what it was kept.
fn cut_into(solid: BuiltShape, tools: Vec<BuiltShape>, tag: Option<&str>, offset: DVec3) -> Result<BuiltShape> {
    let cut = boolean_in_layers(solid, tools, true, tag);
    let (shape, lineage) = unified_tracked(cut.shape, cut.lineage, &cut.inputs);
    Ok(BuiltShape { shape, lineage, features: cut.features, collisions: cut.collisions, frame: KernelAnchor::at(offset), anchors: KernelAnchors::default(), group: None })
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn lower_pin(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: NodeId, level: f64, up: Option<V3>, pins: &Pins, index: usize) -> Result<BuiltShape> {
    let placed = placed(doc, id, label, child, level, up, pins)?;
    let Some(at) = placed.at.get(index) else { bail!("node {id} ({label}) is pin {} of {}", index + 1, pins.count) };
    let foot = placed.outline(pins, *at, 0.0, placed.plane - placed.deep)?;
    let pin = crate::stepped::outward(Shape::from(Face::from_wire(&foot).extrude(placed.frame[2] * (2.0 * placed.deep))));
    Ok(BuiltShape::primitive(pin.translated(offset), node.tag.as_deref()).with_frame(KernelAnchor::at(offset)))
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn lower_mark(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: NodeId, mark: NodeId, out: V3, toward: Option<V3>, deep: f64) -> Result<BuiltShape> {
    if !(deep.is_finite() && deep > 0.0) {
        bail!("node {id} ({label}) marks {deep} mm deep, and a depth is above zero");
    }
    let solid = build_node(doc, child, offset)?;
    surfaces::require_solid(doc, id, label, "marks", child, &solid)?;
    let drawn = build_node(doc, mark, DVec3::ZERO)?;
    surfaces::require_solid(doc, id, label, "marks with", mark, &drawn)?;
    let out = unit(Some(out), id, label)?;
    // It reads upright as the part stands, or from the front where it lies.
    let Some(frame) = frame_on(out, DVec3::Z).filter(|_| out.z.abs() < 0.99).or_else(|| frame_on(out, DVec3::Y)) else {
        bail!("node {id} ({label}) marks a face with no way up");
    };
    let bounds = extent(&solid.shape, frame, id, label)?;
    let (reach, flat) = (reach(bounds), bounds.1.z);
    let (low, high) = drawn.shape.bounds_optimal().ok_or_else(|| anyhow::anyhow!("node {id} ({label}) marks with an empty shape"))?;
    breadcrumb(&format!("find room for the mark of node {id} ({label})"));
    let toward = toward.map(|way| DVec2::new(v(way).dot(frame[0]), v(way).dot(frame[1])).normalize_or_zero());
    let slices = [JUST_INSIDE_MM, deep / 2.0, deep + MARK_FLOOR_MM].map(|under| Slice::of(&solid.shape, frame, flat - under, reach));
    let room = Room::of(slices.into());
    let half = (high - low).truncate() / 2.0;
    let found = room.and_then(|room| MARK_SIZES.into_iter().find_map(|size| room.for_box(half * size + MARK_CLEAR_MM, toward).map(|at| (size, at))));
    let Some((size, at)) = found else {
        let least = half * 2.0 * MARK_SIZES[MARK_SIZES.len() - 1];
        bail!(
            "node {id} ({label}) has no flat place for its mark, {:.1} by {:.1} mm at its smallest and {deep} mm deep: \
             leave the mark out, or make it shorter",
            least.x,
            least.y
        );
    };
    let centre = (low + high) / 2.0;
    let sized = drawn.shape.translated(-DVec3::new(centre.x, centre.y, low.z)).scaled_uniform(DVec3::ZERO, size);
    let [x, y, up] = frame;
    let placed = turned_onto(&sized, frame).translated(x * at.x + y * at.y + up * (flat - deep));
    let before = solid.shape.signed_volume().abs();
    let taken = BooleanShape::common(&placed, &solid.shape).shape.signed_volume().abs();
    let cut = cut_into(solid, vec![BuiltShape::tool(placed, &[])], node.tag.as_deref(), offset)?;
    let left = cut.shape.signed_volume().abs();
    if taken <= 0.0 || (before - left - taken).abs() > 1e-2 * taken + 1e-6 * before {
        bail!("node {id} ({label}) took {:.4} mm³ where its mark holds {taken:.4}: the kernel cut something else. Leave the mark out and report the part", before - left);
    }
    Ok(cut)
}

/// The solid an outline sweeps along `way`. A line sweeps a plane and an arc a
/// cylinder; any other curve's wall is ruled between its two ends, as `extrude`
/// makes it, since the kernel misreads the volume behind an extruded surface
/// (docs/GOTCHAS.md, "The volume integral misreads a wavy B-spline wall").
fn swept(outline: &Wire, way: DVec3) -> Result<Shape> {
    let prism = Shape::from(Face::from_wire(outline).extrude(way));
    if !prism.has_derived_surfaces() {
        return Ok(crate::stepped::outward(prism));
    }
    let mut far = Wire::from_wires([outline]);
    far.translate(way);
    let ruled = Shape::loft_through(&[LoftProfile::Wire(outline), LoftProfile::Wire(&far)], true).map_err(|e| anyhow::anyhow!(e))?;
    Ok(crate::stepped::outward(ruled.single_solid().unwrap_or(ruled)))
}

/// A piece let into a pocket along `up`, and the straight column its outline makes.
struct Column {
    x: DVec3,
    y: DVec3,
    up: DVec3,
    /// Where its foot and its top are along `up`.
    ends: [f64; 2],
    /// Where the whole outline is, and the faces of the solid cut there.
    height: f64,
    outline: Vec<Face>,
}

impl Column {
    fn of(solid: &Shape, up: Option<V3>, id: NodeId, label: &str) -> Result<Self> {
        let up = unit(up, id, label)?;
        let Some(frame) = frame_on(up, DVec3::Z).filter(|_| up.z.abs() < 0.99).or_else(|| frame_on(up, DVec3::Y)) else {
            bail!("node {id} ({label}) has no way across `up`");
        };
        let (low, high) = extent(solid, frame, id, label)?;
        let reach = reach((low, high));
        // Where its top edge is rounded the whole outline is at its foot, and the other way round.
        let mut whole: Option<(f64, f64, Vec<Face>)> = None;
        // Every wall runs along `up` exactly and it is flat at its ends alone: one outline all the way, and nothing past it.
        let one_outline = solid.flats_across(up).is_some_and(|flats| flats.iter().all(|flat| (flat - low.z).abs().min((flat - high.z).abs()) < ON_AN_END_MM));
        let before = solid.signed_volume().abs();
        let mut is_that_outline = false;
        for height in [low.z + JUST_INSIDE_MM, high.z - JUST_INSIDE_MM] {
            let sheet = opencascade::surfacing::plane_face(up * height, up, reach).map_err(|e| anyhow::anyhow!(e))?;
            let faces: Vec<Face> = BooleanShape::common(&sheet, solid).shape.faces().collect();
            let area = faces.iter().map(|face| Shape::from(face.extrude(up)).signed_volume().abs()).sum::<f64>();
            if area > whole.as_ref().map_or(0.0, |(most, ..)| *most + 1e-6) {
                whole = Some((area, height, faces));
            }
            // The outline times the height is the solid only where the slice brought back every part of it.
            is_that_outline = one_outline && (before - area * (high.z - low.z)).abs() <= 1e-6 * before;
            if is_that_outline {
                break;
            }
        }
        let Some((_, height, outline)) = whole else {
            bail!("node {id} ({label}) has no flat outline square to the way it drops in");
        };
        let column = Self { x: frame[0], y: frame[1], up, ends: [low.z, high.z], height, outline };
        if is_that_outline {
            return Ok(column);
        }
        let past = |by: f64| -> Result<f64> { Ok(before - BooleanShape::common(solid, &column.stepped_in(by, 1.0)?).shape.signed_volume().abs()) };
        let straight = |past: &f64| past.abs() <= 1e-4 * before;
        let over = past(0.0)?;
        // Against its own walls the kernel can lose the whole piece, so a column a hair wider is asked before refusing.
        if !straight(&over) && !past(-STRAIGHT_MM).is_ok_and(|over| straight(&over)) {
            bail!(
                "node {id} ({label}) is let into a pocket along ({:.3}, {:.3}, {:.3}), and its walls do not run straight that way: \
                 {:.2} mm³ of it reaches past the outline of both its ends. Draw the piece as an extrude along it, or give the way its walls do run as `up`",
                up.x, up.y, up.z, over
            );
        }
        Ok(column)
    }

    /// The column with its walls `by` further in, and `beyond` either end.
    fn stepped_in(&self, by: f64, beyond: f64) -> Result<Shape> {
        let place = |[a, b]: [f64; 2]| self.x * a + self.y * b + self.up * self.height;
        let [low, high] = self.ends;
        let raised = |wire: &Wire| -> Result<Shape> {
            Ok(swept(wire, self.up * (high - low + 2.0 * beyond))?.translated(self.up * (low - beyond - self.height)))
        };
        let step = |wire: Wire, by: f64| if by == 0.0 { Ok(wire) } else { inset_wire(&wire, by, "outline", &place) };
        let mut columns = Vec::new();
        for face in &self.outline {
            let outer = raised(&step(face.outer_wire(), by)?)?;
            let holes = face.hole_wires().into_iter().map(|hole| raised(&step(hole, -by)?)).collect::<Result<Vec<_>>>()?;
            columns.push(if holes.is_empty() { outer } else { BooleanShape::cut_all(&outer, &holes).shape });
        }
        let first = columns.remove(0);
        Ok(if columns.is_empty() { first } else { BooleanShape::fuse_all(&first, &columns).shape })
    }
}

pub(in crate::backend) fn lower_pocket_for(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: NodeId, up: Option<V3>) -> Result<BuiltShape> {
    let solid = build_node(doc, child, offset)?;
    surfaces::require_solid(doc, id, label, "makes room for", child, &solid)?;
    let room = Column::of(&solid.shape, up, id, label)?.stepped_in(0.0, 0.0)?;
    Ok(BuiltShape::primitive(room, node.tag.as_deref()).with_frame(KernelAnchor::at(offset)))
}

#[allow(clippy::too_many_arguments)]
pub(in crate::backend) fn lower_step_in(doc: &Doc, node: &parcad_core::graph::Node, id: NodeId, label: &str, offset: DVec3, child: NodeId, gap: f64, up: Option<V3>) -> Result<BuiltShape> {
    let solid = build_node(doc, child, offset)?;
    surfaces::require_solid(doc, id, label, "steps in", child, &solid)?;
    if !(gap.is_finite() && gap >= 0.0) {
        bail!("node {id} ({label}) steps its walls in by {gap} mm, and a gap is 0 or more");
    }
    if gap == 0.0 {
        return Ok(solid);
    }
    breadcrumb(&format!("step the walls of node {id} ({label}) in by {gap} mm"));
    let column = Column::of(&solid.shape, up, id, label)?;
    let column = column.stepped_in(gap, 1.0).map_err(|e| e.context(format!("node {id} ({label}) leaves {gap} mm of room round a piece")))?;
    let before = solid.shape.signed_volume().abs();
    let met = BooleanShape::common(&solid.shape, &column);
    let left = met.shape.signed_volume().abs();
    if !(left > 0.0 && left < before) {
        bail!("node {id} ({label}) stepped its walls in by {gap} mm and went from {before:.3} to {left:.3} mm³: the kernel's cut is wrong. Try another gap and report the part");
    }
    let mut lineage = solid.lineage.through_boolean_all(vec![EdgeLineage::primitive(&column, None)], &met, None, false);
    lineage.solids_by_source.clear();
    let (shape, lineage) = unified_tracked(met.shape, lineage, &met.inputs);
    Ok(BuiltShape { shape, lineage, features: solid.features, collisions: solid.collisions, frame: KernelAnchor::at(offset), anchors: KernelAnchors::default(), group: None }.named(node.tag.as_deref()))
}
