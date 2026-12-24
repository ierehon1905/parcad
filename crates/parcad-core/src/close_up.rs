//! A picture of one place on the part: which side to take it from, how much to
//! frame, and what is written on it so a reader knows where it is.
//!
//! Every choice here was made by asking models about pictures whose answer was
//! known: docs/PERCEPTION.md §46.

use crate::cut_bodies::{CutBody, Spot};
use crate::graph::V3;
use crate::measure::Aabb;
use crate::nearest::{corner, holds, nearest_face, nearest_off};
use crate::render::{raster, shade_view, GeometryBuffer, RenderOptions, Rgb, Surface, BACKGROUND};
use crate::view::{Axis, Cut, Frame, Keep, Section, View};
use anyhow::Result;
use nalgebra::Vector3;

/// Where a close-up may be taken from when nobody said, the isometric first.
const CORNERS: [View; 8] = [
    View::Iso,
    View::Toward([-577, -577, 577]),
    View::Toward([577, 577, 577]),
    View::Toward([-577, 577, 577]),
    View::Toward([577, -577, -577]),
    View::Toward([-577, -577, -577]),
    View::Toward([577, 577, -577]),
    View::Toward([-577, 577, -577]),
];
const SQUARE_ON: [View; 6] = [View::Front, View::Right, View::Top, View::Back, View::Left, View::Bottom];

/// A corner seeing this share of the best corner is as good, so the isometric wins ties.
const AS_GOOD: f64 = 0.9;
/// A square-on view is taken only where the best corner sees less than this share of it: down a deep bore.
const HIDDEN_FROM_CORNERS: f64 = 0.35;
/// The least of a drawing on a surface that faces the reader: of a narrow engraved stroke, a fifth is its floor.
const DRAWING_SHARE: f64 = 0.2;
/// How deep a drawing may be, against the narrower way across it: deeper is a pocket or a post.
const DRAWING_DEPTH: f64 = 0.5;
/// The least of what shows round a drawing that lies the same way: a mark is on a face, a clip's nose is not.
const ON_A_FACE: f64 = 0.5;
/// Places a gap this much of the smaller one's diagonal apart are one feature: the letters of a label, the slots of a grille.
const ONE_FEATURE_GAP: f64 = 0.6;
/// How close to one way a triangle must face to count as facing it: within 11°.
const FACES_THE_SAME_WAY: f64 = 0.98;
/// How many times wider than what shows of the place the picture is.
const AROUND: f64 = 2.0;
const NARROWEST_MM: f64 = 3.0;
/// The same round the walls of a hole a point is in the middle of.
const AROUND_A_HOLE: f64 = 1.3;
/// Bodies in front of a place are taken away when it shows less than this share of what it does without them.
const HIDDEN_BY_OTHERS: f64 = 0.5;
/// Of the whole part's width, what a point is framed at when nobody said.
const POINT_SHARE: f64 = 0.2;
/// Pixels a side while looking for the best side.
const SCOUT_PX: u32 = 128;
/// The width of the whole part's small picture before it is cropped to the part, of the picture's
/// width: at 8 of 32 Haiku mistook the wall a place was on.
const INSET_SHARE: (u32, u32) = (11, 32);
/// Above this share of the whole part's width the picture shows where it is by itself.
const NEEDS_INSET_BELOW: f64 = 0.6;
const NARROWEST_WITH_INSET_PX: u32 = 256;

const INK: [u8; 3] = [235, 238, 244];
const PLATE: [u8; 3] = [44, 47, 54];
const INSET_BORDER: [u8; 3] = [96, 100, 110];
const BOX: [u8; 3] = [255, 200, 0];

/// What a close-up is of.
#[derive(Debug, Clone, Copy)]
pub enum Place<'a> {
    /// These faces, by the kernel's number.
    Faces(&'a [u32]),
    /// Whatever is near this point.
    Point(V3),
}

/// A close-up with nothing left to decide.
#[derive(Debug, Clone, Copy)]
pub struct Aim {
    pub view: View,
    pub frame: Frame,
    pub section: Option<Section>,
    /// Surface of the place seen from there, mm² of picture. Zero when it is hidden.
    pub seen_mm2: f64,
}

/// What the caller said about a close-up; the rest is measured.
#[derive(Debug, Clone, Copy, Default)]
pub struct Wish {
    /// The middle of the picture, where it is not the middle of the place.
    pub centre: Option<V3>,
    pub across_mm: Option<f64>,
    pub from: Option<View>,
    pub section: Option<Section>,
}

/// Where to take the picture of `place` from and how much to show. `None` when nothing of the part is there.
pub fn aim(surface: &Surface, bounds: Aabb, place: Place, wish: Wish) -> Result<Option<Aim>> {
    let whole = Frame::whole(bounds);
    let fitted = |centre: V3, across: f64| Frame::close_up(centre, across.max(NARROWEST_MM).min(whole.across_mm()));
    let (centre, spot) = match place {
        Place::Point(at) => (at, None),
        Place::Faces(faces) => match extent(surface, faces) {
            Some(spot) => (wish.centre.unwrap_or(spot.center()), Some(spot)),
            None => return Ok(None),
        },
    };
    let section = wish.section.map(|section| Section {
        at_mm: section.at_mm.or(Some([centre.x, centre.y, centre.z][section.axis.index()])),
        ..section
    });
    // A cut and a drawing are read square on; anything else from a corner.
    let from = wish.from.or(section.map(onto_the_cut));
    let across = wish.across_mm.unwrap_or_else(|| match spot {
        Some(spot) => diagonal(spot) * 1.3,
        // Wide enough to reach the walls of the hole a point is in the middle of.
        None => around_a_point(bounds).max(2.0 * nearest_off(surface, centre) * AROUND_A_HOLE),
    });
    let frame = fitted(centre, across);
    if spot.is_none() && !holds(bounds, centre) && nearest_off(surface, centre) > frame.half_mm {
        return Ok(None);
    }
    let (view, seen_mm2) = match from {
        Some(view) => (view, seen_from(surface, bounds, frame, place, section, view)?.0),
        None => match onto_the_drawing(surface, bounds, frame, place)? {
            Some(square_on) => square_on,
            None => best_side(surface, bounds, frame, place, section)?,
        },
    };
    if spot.is_none() && seen_mm2 == 0.0 && !anything_drawn(surface, bounds, frame, section, view)? {
        return Ok(None);
    }
    let frame = match (wish.across_mm, spot) {
        (None, Some(spot)) if section.is_some() => fitted(centre, widest_across(spot, view) * AROUND),
        (None, Some(_)) => match seen_from(surface, bounds, frame, place, section, view)?.1 {
            Some((middle, wide)) => fitted(middle, wide * AROUND),
            None => fitted(centre, across),
        },
        _ => frame,
    };
    Ok(Some(Aim { view, frame, section, seen_mm2 }))
}

/// Some bodies of a part without the others.
pub struct Alone {
    /// By the number [`Surface::bodies`] uses.
    pub bodies: Vec<u32>,
    indices: Vec<u32>,
    faces: Vec<u32>,
    body_of: Vec<u32>,
}

impl Alone {
    /// The bodies `place` is on, or `None` when that is all of them.
    pub fn with(surface: &Surface, place: Place) -> Option<Self> {
        let body = |t: usize| surface.bodies.get(t).copied().unwrap_or(0);
        let mut bodies: Vec<u32> = match place {
            Place::Faces(faces) => surface.faces.iter().enumerate().filter(|(_, face)| faces.contains(face)).map(|(t, _)| body(t)).collect(),
            Place::Point(at) => {
                let (face, _) = nearest_face(surface, at)?;
                surface.faces.iter().position(|f| *f == face).map(body).into_iter().collect()
            }
        };
        bodies.sort_unstable();
        bodies.dedup();
        let kept: Vec<usize> = (0..surface.indices.len() / 3).filter(|t| bodies.contains(&body(*t))).collect();
        if kept.len() * 3 == surface.indices.len() {
            return None;
        }
        Some(Self {
            indices: kept.iter().flat_map(|t| surface.indices[t * 3..t * 3 + 3].iter().copied()).collect(),
            faces: kept.iter().filter_map(|t| surface.faces.get(*t).copied()).collect(),
            body_of: kept.iter().map(|t| body(*t)).collect(),
            bodies,
        })
    }

    pub fn surface<'a>(&'a self, whole: &Surface<'a>) -> Surface<'a> {
        Surface { indices: &self.indices, faces: &self.faces, bodies: &self.body_of, ..*whole }
    }
}

/// [`aim`], with the bodies in front of the place taken away where they hide it: a clip inside a case is no picture of the case.
pub fn aim_uncovered(surface: &Surface, bounds: Aabb, place: Place, wish: Wish) -> Result<Option<(Aim, Option<Alone>)>> {
    let Some(covered) = aim(surface, bounds, place, wish)? else { return Ok(None) };
    if wish.section.is_some() {
        return Ok(Some((covered, None)));
    }
    let Some(alone) = Alone::with(surface, place) else { return Ok(Some((covered, None))) };
    let bare = aim(&alone.surface(surface), bounds, place, wish)?;
    Ok(Some(match bare {
        Some(bare) if covered.seen_mm2 < HIDDEN_BY_OTHERS * bare.seen_mm2 => (bare, Some(alone)),
        _ => (covered, None),
    }))
}

/// How far across `faces` reach, corner to corner.
pub fn span(surface: &Surface, faces: &[u32]) -> Option<f64> {
    extent(surface, faces).map(diagonal)
}

/// What a close-up of a point spans when nobody said.
pub fn around_a_point(bounds: Aabb) -> f64 {
    Frame::whole(bounds).across_mm() * POINT_SHARE
}

/// The box round `faces`, off the triangles drawn for them.
fn extent(surface: &Surface, faces: &[u32]) -> Option<Aabb> {
    let mut low = [f64::MAX; 3];
    let mut high = [f64::MIN; 3];
    for (triangle, _) in surface.indices.chunks_exact(3).zip(surface.faces).filter(|(_, face)| faces.contains(face)) {
        for corner in triangle {
            for k in 0..3 {
                let v = surface.positions[*corner as usize * 3 + k] as f64;
                low[k] = low[k].min(v);
                high[k] = high[k].max(v);
            }
        }
    }
    let point = |p: [f64; 3]| V3 { x: p[0], y: p[1], z: p[2] };
    (low[0] <= high[0]).then(|| Aabb { min: point(low), max: point(high) })
}

fn sides(spot: Aabb) -> Vector3<f64> {
    Vector3::new(spot.max.x - spot.min.x, spot.max.y - spot.min.y, spot.max.z - spot.min.z)
}

fn diagonal(spot: Aabb) -> f64 {
    sides(spot).norm()
}

/// The wider of the box's width and height as `view` draws it.
fn widest_across(spot: Aabb, view: View) -> f64 {
    let (right, up, _) = view.axes();
    sides(spot).dot(&right.abs()).max(sides(spot).dot(&up.abs()))
}

/// The view square onto a section's cut face, from the side that goes.
pub fn onto_the_cut(section: Section) -> View {
    match (section.axis, section.keep) {
        (Axis::X, Some(Keep::Above)) => View::Left,
        (Axis::X, _) => View::Right,
        (Axis::Y, Some(Keep::Below)) => View::Back,
        (Axis::Y, _) => View::Front,
        (Axis::Z, Some(Keep::Above)) => View::Bottom,
        (Axis::Z, _) => View::Top,
    }
}

/// The view square onto a drawing on a surface, and what it sees, unless something stands in front.
fn onto_the_drawing(surface: &Surface, bounds: Aabb, frame: Frame, place: Place) -> Result<Option<(View, f64)>> {
    let Place::Faces(faces) = place else { return Ok(None) };
    let triangles: Vec<[Vector3<f64>; 3]> = surface
        .indices
        .chunks_exact(3)
        .zip(surface.faces)
        .filter(|(_, face)| faces.contains(face))
        .map(|(t, _)| [t[0], t[1], t[2]].map(|i| corner(surface, i)))
        .collect();
    let mut total = 0.0;
    let mut ways: Vec<(Vector3<f64>, f64)> = Vec::new();
    for [a, b, c] in &triangles {
        let normal = (b - a).cross(&(c - a)) / 2.0;
        let area = normal.norm();
        if area == 0.0 {
            continue;
        }
        total += area;
        match ways.iter_mut().find(|(way, _)| way.dot(&normal) >= FACES_THE_SAME_WAY * area) {
            Some((_, so_far)) => *so_far += area,
            None => ways.push((normal / area, area)),
        }
    }
    let drawn = ways.into_iter().filter(|(way, area)| *area >= DRAWING_SHARE * total && is_shallow(&triangles, *way));
    let Some((facing, flat)) = drawn.max_by(|a, b| a.1.total_cmp(&b.1)) else { return Ok(None) };
    let named = SQUARE_ON.into_iter().find(|view| -view.axes().2.dot(&facing) > 0.9999);
    let Some(view) = named.or_else(|| View::toward([facing.x, facing.y, facing.z])) else { return Ok(None) };
    let (seen, _) = seen_from(surface, bounds, frame, place, None, view)?;
    Ok((seen >= flat / 2.0 && lies_on_a_face(surface, bounds, frame, faces, view)?).then_some((view, seen)))
}

/// Whether what `view` shows round these faces is mostly square to it, or nothing is round them.
fn lies_on_a_face(surface: &Surface, bounds: Aabb, frame: Frame, faces: &[u32], view: View) -> Result<bool> {
    let buffer = scout(surface, bounds, frame, None, view)?;
    let pixels = (0..buffer.size).flat_map(|y| (0..buffer.size).map(move |x| (x, y)));
    let round: Vec<f32> = pixels
        .filter(|(x, y)| buffer.face_at(*x, *y).is_some_and(|face| !faces.contains(&face)))
        .map(|(x, y)| buffer.image[(y as usize, x as usize)].normal)
        .map(|[x, y, z]| z / (x * x + y * y + z * z).sqrt())
        .collect();
    let same_way = round.iter().filter(|toward| f64::from(**toward) >= FACES_THE_SAME_WAY).count();
    Ok(same_way as f64 >= ON_A_FACE * round.len() as f64)
}

/// Whether these triangles reach along `way` much less than they do across it.
fn is_shallow(triangles: &[[Vector3<f64>; 3]], way: Vector3<f64>) -> bool {
    let helper = if way.z.abs() < 0.9 { Vector3::z() } else { Vector3::x() };
    let across = way.cross(&helper).normalize();
    let span = |along: Vector3<f64>| {
        let reach = triangles.iter().flatten().map(|p| p.dot(&along));
        let (low, high) = reach.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), v| (low.min(v), high.max(v)));
        high - low
    };
    span(way) <= DRAWING_DEPTH * span(across).min(span(way.cross(&across)))
}

/// `places` with the ones that stand close together joined, so a label is one place and not a place a letter.
pub fn features(surface: &Surface, places: Vec<Vec<u32>>) -> Vec<Vec<u32>> {
    let place_of: std::collections::HashMap<u32, usize> =
        places.iter().enumerate().flat_map(|(i, faces)| faces.iter().map(move |face| (*face, i))).collect();
    let mut boxes = vec![(Vector3::repeat(f64::INFINITY), Vector3::repeat(f64::NEG_INFINITY)); places.len()];
    for (t, face) in surface.indices.chunks_exact(3).zip(surface.faces) {
        let Some(place) = place_of.get(face) else { continue };
        for i in t {
            let p = corner(surface, *i);
            boxes[*place] = (boxes[*place].0.inf(&p), boxes[*place].1.sup(&p));
        }
    }
    let close = |a: usize, b: usize| {
        let ((a_low, a_high), (b_low, b_high)) = (boxes[a], boxes[b]);
        let gap = (a_low - b_high).sup(&(b_low - a_high)).sup(&Vector3::zeros()).norm();
        gap <= ONE_FEATURE_GAP * (a_high - a_low).norm().min((b_high - b_low).norm())
    };
    let mut left: Vec<usize> = (0..places.len()).filter(|i| boxes[*i].0.x.is_finite()).collect();
    let mut joined = Vec::new();
    while !left.is_empty() {
        let mut group = vec![left.remove(0)];
        let mut next = 0;
        while next < group.len() {
            let (near, far) = left.into_iter().partition(|other| close(group[next], *other));
            group.extend::<Vec<usize>>(near);
            left = far;
            next += 1;
        }
        joined.push(group.into_iter().flat_map(|i| places[i].iter().copied()).collect());
    }
    joined
}

fn scout(surface: &Surface, bounds: Aabb, frame: Frame, section: Option<Section>, view: View) -> Result<GeometryBuffer> {
    let quick = RenderOptions { size: SCOUT_PX, supersample: 1, ssao: false, section, frame: Some(frame) };
    raster(surface, bounds, view, &quick)
}

fn anything_drawn(surface: &Surface, bounds: Aabb, frame: Frame, section: Option<Section>, view: View) -> Result<bool> {
    let buffer = scout(surface, bounds, frame, section, view)?;
    Ok((0..buffer.size).any(|y| (0..buffer.size).any(|x| buffer.model_point(x, y).is_some())))
}

/// How much of the place `view` sees, and the middle and width of what it sees.
fn seen_from(
    surface: &Surface,
    bounds: Aabb,
    frame: Frame,
    place: Place,
    section: Option<Section>,
    view: View,
) -> Result<(f64, Option<(V3, f64)>)> {
    let buffer = scout(surface, bounds, frame, section, view)?;
    let (right, up, toward) = {
        let (right, up, looking) = view.axes();
        (right, up, -looking)
    };
    let mut low = [f64::MAX; 3];
    let mut high = [f64::MIN; 3];
    let mut pixels = 0u32;
    let pixel_mm = frame.across_mm() / SCOUT_PX as f64;
    // With no surface near it a point shows where what is drawn stands behind it: the middle of a wide hole.
    let in_the_open = match place {
        Place::Point(at) if nearest_off(surface, at) > frame.half_mm / 2.0 => Some(Vector3::new(at.x, at.y, at.z).dot(&toward) + pixel_mm),
        _ => None,
    };
    for y in 0..buffer.size {
        for x in 0..buffer.size {
            let Some(point) = shown(&buffer, frame, place, x, y).filter(|_| in_the_open.is_none()).or_else(|| behind(&buffer, toward, in_the_open?, x, y)) else { continue };
            pixels += 1;
            for (k, axis) in [right, up, toward].iter().enumerate() {
                let along = point.dot(axis);
                low[k] = low[k].min(along);
                high[k] = high[k].max(along);
            }
        }
    }
    let shows = (pixels > 0).then(|| {
        let middle = right * (low[0] + high[0]) / 2.0 + up * (low[1] + high[1]) / 2.0 + toward * (low[2] + high[2]) / 2.0;
        (V3 { x: middle.x, y: middle.y, z: middle.z }, (high[0] - low[0]).max(high[1] - low[1]) + pixel_mm)
    });
    Ok((pixels as f64 * pixel_mm * pixel_mm, shows))
}

/// The point drawn at a pixel, when it is the place's.
fn shown(buffer: &GeometryBuffer, frame: Frame, place: Place, x: u32, y: u32) -> Option<Vector3<f64>> {
    if let Place::Faces(faces) = place {
        buffer.face_at(x, y).filter(|face| faces.contains(face))?;
    }
    // Behind the see-through blue of a reference body a small feature cannot be read.
    if buffer.front_at(x, y).is_some() {
        return None;
    }
    let point = buffer.model_point(x, y)?.map(f64::from);
    let point = Vector3::new(point[0], point[1], point[2]);
    match place {
        Place::Faces(_) => Some(point),
        Place::Point(at) => ((point - Vector3::new(at.x, at.y, at.z)).norm() <= frame.half_mm / 2.0).then_some(point),
    }
}

/// The point drawn at a pixel, when it is no nearer the viewer than `depth` along `toward`.
fn behind(buffer: &GeometryBuffer, toward: Vector3<f64>, depth: f64, x: u32, y: u32) -> Option<Vector3<f64>> {
    let point = buffer.model_point(x, y).filter(|_| buffer.front_at(x, y).is_none())?.map(f64::from);
    let point = Vector3::from(point);
    (point.dot(&toward) <= depth).then_some(point)
}

fn best_side(surface: &Surface, bounds: Aabb, frame: Frame, place: Place, section: Option<Section>) -> Result<(View, f64)> {
    let look = |views: &[View]| -> Result<Vec<(View, f64)>> {
        views.iter().map(|view| Ok((*view, seen_from(surface, bounds, frame, place, section, *view)?.0))).collect()
    };
    let most = |seen: &[(View, f64)]| seen.iter().map(|(_, area)| *area).fold(0.0, f64::max);
    let first_good = |seen: &[(View, f64)]| *seen.iter().find(|(_, area)| *area >= AS_GOOD * most(seen)).expect("one of them sees the most");
    let corners = look(&CORNERS)?;
    let square_on = look(&SQUARE_ON)?;
    Ok(if most(&corners) >= HIDDEN_FROM_CORNERS * most(&square_on) { first_good(&corners) } else { first_good(&square_on) })
}

/// Millimetres as a caption writes them: `2.5`, `-6`, never `0.0`.
pub fn plain_mm(v: f64) -> String {
    let text = format!("{:.2}", (v * 100.0).round() / 100.0 + 0.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// How a cut is captioned, longest first: which side went, or only where the
/// plane is when this view does not look onto the cut.
pub fn cut_captions(cut: Cut, view: View) -> [String; 2] {
    let (_, _, looking) = view.axes();
    let at = format!("AT {} = {}", cut.axis.name(), plain_mm(cut.at_mm));
    let short = format!("CUT {at}");
    let faces_the_cut = -looking.dot(&cut.normal()) > 0.3;
    [if faces_the_cut { format!("SECTION: NEAR SIDE CUT AWAY {at}") } else { short.clone() }, short]
}

/// Write `lines` down the picture's top left corner, each in the first of its
/// wordings that fits; one that fits in no wording is left out. Returns where they end.
pub fn caption(image: &mut Rgb, lines: &[Vec<String>]) -> u32 {
    let scale = (image.width / 256).max(1);
    let mut y = 0;
    for wordings in lines {
        let fits = |text: &&String| 2 * scale + crate::font::text_width(text, scale) <= image.width;
        let Some(text) = wordings.iter().find(fits) else { continue };
        image.label(0, y, text, scale, INK, PLATE);
        y += crate::font::text_height(scale) + 2 * scale;
    }
    y
}

/// The whole part small in the bottom right corner, from the same side, with
/// what the picture shows boxed, and none of the empty room beside the part.
/// Nothing where the picture shows most of the part, or is too small to hold
/// it. Returns the corner it took.
pub fn inset(image: &mut Rgb, surface: &Surface, bounds: Aabb, aim: &Aim, face_colors: &[Option<[u8; 3]>], cut: &[CutBody]) -> Result<Option<Spot>> {
    let whole = Frame::whole(bounds);
    if image.width < NARROWEST_WITH_INSET_PX || aim.frame.across_mm() > NEEDS_INSET_BELOW * whole.across_mm() {
        return Ok(None);
    }
    let size = image.width * INSET_SHARE.0 / INSET_SHARE.1;
    let line = (image.width / 256).max(1);
    let options = RenderOptions { size, section: aim.section, ..Default::default() };
    let buffer = raster(surface, bounds, aim.view, &options)?;
    let mut small = shade_view(&buffer, &options, face_colors);
    crate::cut_bodies::paint(&mut small, &buffer, cut);
    let mut small = small.downsample(options.supersample);

    let (right, up, _) = aim.view.axes();
    let off = V3 { x: aim.frame.centre.x - whole.centre.x, y: aim.frame.centre.y - whole.centre.y, z: aim.frame.centre.z - whole.centre.z };
    let off = Vector3::new(off.x, off.y, off.z);
    let pixels_per_mm = size as f64 / whole.across_mm();
    let middle = [size as f64 / 2.0 + off.dot(&right) * pixels_per_mm, size as f64 / 2.0 - off.dot(&up) * pixels_per_mm];
    let half = (aim.frame.half_mm * pixels_per_mm).max(2.0 * line as f64);
    let within = |v: f64| v.round().clamp(0.0, size as f64) as u32;
    let [x0, y0, x1, y1] = [within(middle[0] - half), within(middle[1] - half), within(middle[0] + half), within(middle[1] + half)];
    small.rect(x0, y0, x1, (y0 + line).min(y1), BOX);
    small.rect(x0, y1.saturating_sub(line), x1, y1, BOX);
    small.rect(x0, y0, (x0 + line).min(x1), y1, BOX);
    small.rect(x1.saturating_sub(line), y0, x1, y1, BOX);

    let [left, top, right, bottom] = drawn(&small, line);
    let (x, y) = (image.width - (right - left), image.height - (bottom - top));
    image.rect(x - line, y - line, image.width, image.height, INSET_BORDER);
    for row in top..bottom {
        for column in left..right {
            image.set(x + column - left, y + row - top, small.get(column, row));
        }
    }
    Ok(Some([x - line, y - line, image.width, image.height]))
}

/// What of a picture is drawn on, and `round` pixels beside it; the whole of an empty one.
fn drawn(image: &Rgb, round: u32) -> Spot {
    let on = (0..image.height).flat_map(|y| (0..image.width).map(move |x| (x, y))).filter(|(x, y)| image.get(*x, *y) != BACKGROUND);
    let [x0, y0, x1, y1] = on.fold([image.width, image.height, 0, 0], |[x0, y0, x1, y1], (x, y)| [x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1)]);
    if x0 >= x1 {
        return [0, 0, image.width, image.height];
    }
    [x0.saturating_sub(round), y0.saturating_sub(round), (x1 + round).min(image.width), (y1 + round).min(image.height)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nearest::{off_faces, off_triangle};

    /// A 100 mm cube of faces 0 to 5 (-x, +x, -y, +y, -z, +z), a 4 mm square just above its top, face 6, and a 4 mm
    /// cube standing on it, face 7.
    struct Block {
        positions: Vec<f32>,
        normals: Vec<f32>,
        indices: Vec<u32>,
        faces: Vec<u32>,
    }

    impl Block {
        fn new() -> Self {
            let mut block = Self { positions: Vec::new(), normals: Vec::new(), indices: Vec::new(), faces: Vec::new() };
            for face in 0..6 {
                let axis = face / 2;
                let out = if face % 2 == 0 { -1.0 } else { 1.0 };
                block.square(axis, out * 50.0, out, 50.0, [0.0, 0.0], face as u32);
            }
            block.square(2, 50.5, 1.0, 2.0, [30.0, -30.0], 6);
            for (out, at) in [(1.0, -18.0), (-1.0, -22.0)] {
                block.square(0, at, out, 2.0, [-20.0, 52.0], 7);
                block.square(1, at, out, 2.0, [52.0, -20.0], 7);
            }
            block.square(2, 54.0, 1.0, 2.0, [-20.0, -20.0], 7);
            block
        }

        fn square(&mut self, axis: usize, at: f32, out: f32, half: f32, middle: [f32; 2], face: u32) {
            let first = (self.positions.len() / 3) as u32;
            for [a, b] in [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]] {
                let mut p = [0.0; 3];
                p[axis] = at;
                p[(axis + 1) % 3] = middle[0] + a * half;
                p[(axis + 2) % 3] = middle[1] + b * half;
                let mut n = [0.0; 3];
                n[axis] = out;
                self.positions.extend(p);
                self.normals.extend(n);
            }
            let turned = if out > 0.0 { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] };
            self.indices.extend(turned.map(|i| first + i));
            self.faces.extend([face; 2]);
        }

        fn surface(&self) -> Surface<'_> {
            Surface { positions: &self.positions, normals: &self.normals, indices: &self.indices, faces: &self.faces, bodies: &[], reference_bodies: &[] }
        }
    }

    fn bounds() -> Aabb {
        Aabb::from_center_half(V3::new(0.0, 0.0, 0.0), V3::new(50.0, 50.0, 50.0))
    }

    fn aimed(place: Place, wish: Wish) -> Aim {
        aim(&Block::new().surface(), bounds(), place, wish).unwrap().expect("something is there")
    }

    #[test]
    fn a_close_up_is_taken_from_a_corner_that_sees_the_place() {
        let post = aimed(Place::Faces(&[7]), Wish::default());
        assert_eq!(post.view, View::Iso, "the isometric when it sees the place as well as any other");
        assert!(post.seen_mm2 > 0.0);
        assert!((8.0..20.0).contains(&post.frame.across_mm()), "framed on a 4 mm cube: {}", post.frame.across_mm());
        let c = post.frame.centre;
        assert!((c.x + 20.0).abs() < 2.0 && (c.y + 20.0).abs() < 2.0 && (c.z - 52.0).abs() < 2.0, "{c:?}");

        let under = aimed(Place::Point(V3::new(10.0, 10.0, -50.0)), Wish { across_mm: Some(12.0), ..Wish::default() });
        assert!(under.view.sides_seen().ends_with("below") && under.view.sides_seen().contains(','), "{:?}", under.view);
        assert_eq!(under.frame.across_mm(), 12.0);
    }

    /// An engraved heart drawn from a corner is a skewed heart.
    #[test]
    fn a_drawing_on_a_surface_is_looked_at_square_on() {
        let mark = aimed(Place::Faces(&[6]), Wish::default());
        assert_eq!(mark.view, View::Top);
        assert!((4.0..12.0).contains(&mark.frame.across_mm()), "framed on a 4 mm square: {}", mark.frame.across_mm());
        assert_eq!(aimed(Place::Faces(&[0]), Wish::default()).view, View::Left);
    }

    /// A clip's nose is as flat as a mark, and square on it is a rectangle: what is round it slopes away.
    #[test]
    fn a_small_flat_face_among_others_is_looked_at_from_a_corner() {
        let mut nose = Block { positions: vec![], normals: vec![], indices: vec![], faces: vec![] };
        nose.square(2, 0.0, 1.0, 2.0, [0.0, 0.0], 0);
        for out in [-1.0f32, 1.0] {
            let first = (nose.positions.len() / 3) as u32;
            nose.positions.extend([[2.0, -2.0, 0.0], [12.0, -2.0, -10.0], [12.0, 2.0, -10.0], [2.0, 2.0, 0.0]].iter().flat_map(|[x, y, z]| [x * out, *y, *z]));
            nose.normals.extend([out * 0.707, 0.0, 0.707].repeat(4));
            nose.indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
            nose.faces.extend([1; 2]);
        }
        let bounds = Aabb { min: V3::new(-12.0, -2.0, -10.0), max: V3::new(12.0, 2.0, 0.0) };
        let look = |faces: &[u32]| aim(&nose.surface(), bounds, Place::Faces(faces), Wish::default()).unwrap().unwrap().view;
        assert_eq!(look(&[0]), View::Iso);
    }

    /// A clip inside a case: from every side the case is in front, so the picture is of the clip's own body.
    #[test]
    fn a_place_another_body_hides_is_drawn_without_it() {
        let mut parts = Block { positions: vec![], normals: vec![], indices: vec![], faces: vec![] };
        parts.square(2, 0.0, 1.0, 2.0, [0.0, 0.0], 0);
        for axis in 0..3 {
            for out in [-1.0, 1.0] {
                parts.square(axis, out * 20.0, out, 20.0, [0.0, 0.0], 1);
            }
        }
        let bodies: Vec<u32> = parts.faces.clone();
        let surface = Surface { bodies: &bodies, ..parts.surface() };
        let bounds = Aabb::from_center_half(V3::new(0.0, 0.0, 0.0), V3::new(20.0, 20.0, 20.0));
        let looked = |faces: &[u32], wish| aim_uncovered(&surface, bounds, Place::Faces(faces), wish).unwrap().unwrap();

        let (clip, alone) = looked(&[0], Wish::default());
        assert_eq!(alone.map(|alone| alone.bodies), Some(vec![0]));
        assert!(clip.seen_mm2 > 0.0 && clip.view == View::Top, "{clip:?}");
        let (_, case) = looked(&[1], Wish::default());
        assert!(case.is_none(), "what shows as it stands is drawn with everything round it");
        let cut = Wish { section: Some(Section { axis: Axis::Y, at_mm: None, keep: None }), ..Wish::default() };
        assert!(looked(&[0], cut).1.is_none(), "a cut opens the case by itself");
    }

    /// Each letter of an engraved word is faces of its own, and the holes in a plate's corners are not one feature.
    #[test]
    fn what_stands_close_together_is_one_feature() {
        let mut parts = Block { positions: vec![], normals: vec![], indices: vec![], faces: vec![] };
        for (face, x) in [(1, 0.0), (2, 5.0), (3, 10.0), (4, 60.0)] {
            parts.square(2, 0.0, 1.0, 2.0, [x, 0.0], face);
        }
        let places = vec![vec![1], vec![2], vec![3], vec![4], vec![9]];
        assert_eq!(features(&parts.surface(), places), vec![vec![1, 2, 3], vec![4]]);
    }

    #[test]
    fn a_point_is_on_the_face_it_is_nearest() {
        let block = Block::new();
        let at = |x, y, z| nearest_face(&block.surface(), V3::new(x, y, z)).unwrap();
        assert_eq!(at(30.5, -30.0, 51.0), (6, 0.5), "just over the small square");
        assert_eq!(at(0.0, 0.0, 49.0), (5, 1.0));
        assert_eq!(at(-20.0, -17.0, 52.0), (7, 1.0));
        assert_eq!(off_faces(&block.surface(), V3::new(-20.0, -17.0, 52.0), &[5]), 2.0);
        let corner = off_triangle(Vector3::new(4.0, 3.0, 0.0), Vector3::zeros(), Vector3::new(1.0, 0.0, 0.0), Vector3::new(0.0, 0.0, 1.0));
        assert!((corner - 18f64.sqrt()).abs() < 1e-12, "{corner}");
    }

    /// The middle of a wide hole is open to view though no wall is near it; the middle of a block is not.
    #[test]
    fn a_point_in_the_middle_of_a_hole_shows_and_one_inside_the_material_does_not() {
        let mut tube = Block { positions: vec![], normals: vec![], indices: vec![], faces: vec![] };
        for (face, (axis, out)) in [(0, -1.0), (0, 1.0), (1, -1.0), (1, 1.0)].into_iter().enumerate() {
            tube.square(axis, out * 10.0, -out, 10.0, [0.0, 0.0], face as u32);
        }
        let bounds = Aabb::from_center_half(V3::new(0.0, 0.0, 0.0), V3::new(10.0, 10.0, 10.0));
        let middle = V3::new(0.0, 0.0, 0.0);
        let look = |wish| aim(&tube.surface(), bounds, Place::Point(middle), wish).unwrap().expect("a picture");
        let narrow = look(Wish { across_mm: Some(12.0), ..Wish::default() });
        assert!(narrow.seen_mm2 > 0.0 && narrow.frame.across_mm() == 12.0, "{narrow:?}");
        assert!(look(Wish::default()).frame.across_mm() >= 20.0, "wide enough for the walls");
        let inside = Wish { across_mm: Some(12.0), ..Wish::default() };
        assert_eq!(aimed(Place::Point(middle), inside).seen_mm2, 0.0);
    }

    #[test]
    fn a_side_that_cannot_see_the_place_is_kept_and_said() {
        let asked = Wish { from: Some(View::Bottom), ..Wish::default() };
        let hidden = aimed(Place::Faces(&[6]), asked);
        assert_eq!((hidden.view, hidden.seen_mm2), (View::Bottom, 0.0));
    }

    #[test]
    fn a_cut_runs_through_the_place_and_is_looked_at_square_on() {
        let cut = |keep| Wish { section: Some(Section { axis: Axis::Y, at_mm: None, keep }), ..Wish::default() };
        let near = aimed(Place::Faces(&[6]), cut(None));
        assert_eq!(near.view, View::Front);
        assert_eq!(near.section.unwrap().at_mm, Some(-30.0), "the plate's middle, not the block's");
        assert_eq!(aimed(Place::Faces(&[6]), cut(Some(Keep::Below))).view, View::Back);
    }

    #[test]
    fn a_point_with_nothing_near_it_has_no_picture() {
        let far = Wish { across_mm: Some(10.0), ..Wish::default() };
        assert!(aim(&Block::new().surface(), bounds(), Place::Point(V3::new(0.0, 0.0, 300.0)), far).unwrap().is_none());
        assert!(aim(&Block::new().surface(), bounds(), Place::Faces(&[99]), Wish::default()).unwrap().is_none());
    }

    #[test]
    fn a_caption_says_which_side_went_only_to_a_view_that_sees_the_cut() {
        let cut = Cut { axis: Axis::Y, at_mm: -2.5, keep: Keep::Above };
        assert_eq!(cut_captions(cut, View::Front)[0], "SECTION: NEAR SIDE CUT AWAY AT y = -2.5");
        assert_eq!(cut_captions(cut, View::Top)[0], "CUT AT y = -2.5");
        assert_eq!(cut_captions(cut, View::Back)[0], "CUT AT y = -2.5");
        assert_eq!([0.0, -0.001, 12.0, 0.25].map(plain_mm), ["0", "0", "12", "0.25"]);
    }

    /// A line too long for a small picture is written shorter, never off its edge.
    #[test]
    fn a_caption_fits_the_picture_or_is_written_shorter() {
        let long = "SECTION: NEAR SIDE CUT AWAY AT Y = -12.5".to_string();
        let written = |width: u32, lines: &[Vec<String>]| {
            let mut image = Rgb::new(width, width, [0, 0, 0]);
            caption(&mut image, lines);
            (0..width).rev().find(|x| (0..width).any(|y| image.get(*x, y) != [0, 0, 0]))
        };
        let both = [vec![long.clone(), "CUT AT Y = -12.5".to_string()]];
        let wide = written(512, &both).unwrap();
        let narrow = written(128, &both).unwrap();
        assert!(wide > 400 && wide < 512, "{wide}");
        assert!(narrow > 60 && narrow < 128, "{narrow}");
        assert_eq!(written(128, &[vec![long]]), None);
    }

    /// The box in the small picture is where the close-up is.
    #[test]
    fn the_inset_boxes_the_place_on_the_whole_part() {
        let block = Block::new();
        let close = aimed(Place::Faces(&[6]), Wish { from: Some(View::Top), ..Wish::default() });
        let mut image = Rgb::new(512, 512, [0, 0, 0]);
        let took = inset(&mut image, &block.surface(), bounds(), &close, &[], &[]).unwrap().unwrap();
        let boxed: Vec<(u32, u32)> = (0..512).flat_map(|y| (0..512).map(move |x| (x, y))).filter(|(x, y)| image.get(*x, *y) == BOX).collect();
        let middle = |axis: fn(&(u32, u32)) -> u32| boxed.iter().map(|p| axis(p) as f64).sum::<f64>() / boxed.len() as f64;
        let per_mm = 512.0 * 11.0 / 32.0 / Frame::whole(bounds()).across_mm();
        let line = 2.0;
        let part_middle = 512.0 - line - 50.0 * per_mm;
        assert!((middle(|p| p.0) - (part_middle + 30.0 * per_mm)).abs() < 1.5, "right of the middle: {}", middle(|p| p.0));
        assert!((middle(|p| p.1) - (part_middle + 30.0 * per_mm)).abs() < 1.5, "below the middle: {}", middle(|p| p.1));
        let [left, top, right, bottom] = took.map(f64::from);
        assert!((512.0 - left - (100.0 * per_mm + 3.0 * line)).abs() < 2.5, "no wider than the part: {left}");
        assert!((left, right) == (top, bottom), "{took:?}");

        assert_eq!(drawn(&Rgb::new(9, 9, BACKGROUND), 2), [0, 0, 9, 9]);

        let mut most = Rgb::new(512, 512, [0, 0, 0]);
        let wide = Aim { frame: Frame::whole(bounds()), ..close };
        inset(&mut most, &block.surface(), bounds(), &wide, &[], &[]).unwrap();
        assert!(most.get(400, 400) == [0, 0, 0], "a picture of most of the part needs none");
    }
}
