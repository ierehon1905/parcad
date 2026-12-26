//! A section through an assembly: each body's cut face in a colour of its own,
//! and its name on it, so a reader can tell the parts apart.
//!
//! One body cut keeps the one cut colour. How this was chosen:
//! docs/PERCEPTION.md §47.

use std::ops::Range;

use crate::render::{GeometryBuffer, Rgb, BACKGROUND, CUT_FACE, LABEL_INK, LABEL_PLATE, NO_BODY};
use crate::tags::{assign_colors, PALETTE};

/// Cut face smaller than this share of all of it is a speck: coloured, and named only in the reply.
const WORTH_NAMING: f64 = 0.004;

/// How much of the body shows round its name, in the text's own pixels, so its colour is seen beside the name.
const BODY_ROUND_A_NAME: u32 = 3;

/// One body's cut face in one picture.
#[derive(Debug, Clone, PartialEq)]
pub struct CutBody {
    pub body: u32,
    pub name: String,
    pub color: [u8; 3],
    /// Of all the cut face in the picture, 0 to 1.
    pub fraction: f64,
}

/// The bodies cut in this picture, the largest first; empty where fewer than two are.
/// Past the palette's end the smallest share the plain cut colour.
pub fn bodies_cut(buf: &GeometryBuffer, names: &[String]) -> Vec<CutBody> {
    let mut pixels = std::collections::BTreeMap::<u32, usize>::new();
    for body in buf.cut_body.iter().filter(|body| **body != NO_BODY) {
        *pixels.entry(*body).or_default() += 1;
    }
    if pixels.len() < 2 {
        return Vec::new();
    }
    let total: usize = pixels.values().sum();
    let mut largest: Vec<(u32, usize)> = pixels.into_iter().collect();
    largest.sort_by_key(|(body, count)| (std::cmp::Reverse(*count), *body));
    let name = |body: u32| names.get(body as usize).cloned().unwrap_or_else(|| format!("body {body}"));
    let coloured: Vec<String> = largest.iter().take(PALETTE.len()).map(|(body, _)| name(*body)).collect();
    let mut colors = assign_colors(&coloured).into_iter();
    largest
        .into_iter()
        .map(|(body, count)| CutBody { body, name: name(body), color: colors.next().unwrap_or(CUT_FACE), fraction: count as f64 / total as f64 })
        .collect()
}

/// Every body cut, for the reply, as `lid #e85d4e`, or by name alone where the picture is
/// coloured by tag; those past the palette's end in one line.
pub fn bodies_said(bodies: &[CutBody], coloured: bool) -> Vec<String> {
    let said = |name: String, [r, g, b]: [u8; 3]| if coloured { format!("{name} #{r:02x}{g:02x}{b:02x}") } else { name };
    let mut all: Vec<String> = bodies.iter().take(PALETTE.len()).map(|cut| said(cut.name.clone(), cut.color)).collect();
    if bodies.len() > PALETTE.len() {
        all.push(said(format!("{} smaller ones", bodies.len() - PALETTE.len()), CUT_FACE));
    }
    all
}

/// How bright what stands behind the cut is left, of what it was: at full brightness an empty
/// gap with a wall behind it was read as one more part.
const BEHIND_THE_CUT: f32 = 0.5;

/// Paint each body's cut face and dim what is behind the cut, on the picture before it is
/// scaled down. A picture with no bodies to tell apart is left as it is.
pub fn paint(image: &mut Rgb, buf: &GeometryBuffer, bodies: &[CutBody]) {
    if bodies.is_empty() {
        return;
    }
    for y in 0..buf.size {
        for x in 0..buf.size {
            let was = image.get(x, y);
            let body = buf.cut_body.get((y * buf.size + x) as usize).copied().unwrap_or(NO_BODY);
            if let Some(cut) = bodies.iter().find(|cut| cut.body == body) {
                let light = was[0] as f32 / CUT_FACE[0] as f32;
                image.set(x, y, cut.color.map(|c| (c as f32 * light).clamp(0.0, 255.0) as u8));
            } else if !buf.is_cut(x, y) {
                let dimmed = |c: usize| (was[c] as f32 * BEHIND_THE_CUT + BACKGROUND[c] as f32 * (1.0 - BEHIND_THE_CUT)).round() as u8;
                image.set(x, y, [dimmed(0), dimmed(1), dimmed(2)]);
            }
        }
    }
}

/// A rectangle of the picture, in pixels: left, top, right, bottom.
pub type Spot = [u32; 4];

/// Write each body's name on its cut face, over none of `taken`, and down the picture's
/// right side, in the `beside` rows of pixels, the names that fit on none. A map of tags has
/// no `beside`: its colours are the tags'.
pub fn name(image: &mut Rgb, buf: &GeometryBuffer, bodies: &[CutBody], beside: Option<Range<u32>>, taken: &[Spot]) {
    // A map of tags is wider than the part it draws, by its key.
    let size = image.width.min(image.height);
    let scale = (size / 256).max(1);
    let finer = buf.size / size;
    let mut taken = taken.to_vec();
    let mut unwritten = Vec::new();
    for cut in bodies.iter().filter(|cut| cut.fraction >= WORTH_NAMING) {
        let wide = crate::font::text_width(&cut.name, scale) + 2 * scale;
        let high = crate::font::text_height(scale) + 2 * scale;
        let round = BODY_ROUND_A_NAME * scale;
        match room_for(size, wide + 2 * round, high + 2 * round, &taken, |x, y| buf.cut_body[(y * finer * buf.size + x * finer) as usize] == cut.body) {
            Some([x, y]) => {
                let [x, y] = [x + round, y + round];
                image.label(x, y, &cut.name, scale, LABEL_INK, LABEL_PLATE);
                taken.push([x, y, x + wide, y + high]);
            }
            None => unwritten.push(cut),
        }
    }
    if let Some(rows) = beside {
        legend(image, &unwritten, rows, scale);
    }
}

/// Where a label of this size lies wholly on the body, the nearest such place to the body's middle.
fn room_for(size: u32, wide: u32, high: u32, taken: &[Spot], on: impl Fn(u32, u32) -> bool) -> Option<[u32; 2]> {
    let across = size as usize + 1;
    let mut filled = vec![0u32; across * across];
    let mut middle = [0u64; 3];
    for y in 0..size {
        for x in 0..size {
            let here = on(x, y);
            if here {
                middle = [middle[0] + x as u64, middle[1] + y as u64, middle[2] + 1];
            }
            let i = (y as usize + 1) * across + x as usize + 1;
            filled[i] = filled[i - 1] + filled[i - across] - filled[i - across - 1] + here as u32;
        }
    }
    if middle[2] == 0 || wide > size || high > size {
        return None;
    }
    let middle = [middle[0] / middle[2], middle[1] / middle[2]];
    let inside = |x: u32, y: u32| {
        let at = |x: u32, y: u32| filled[y as usize * across + x as usize];
        at(x + wide, y + high) + at(x, y) - at(x + wide, y) - at(x, y + high) == wide * high
    };
    let free = |x: u32, y: u32| taken.iter().all(|[left, top, right, bottom]| x >= *right || x + wide <= *left || y >= *bottom || y + high <= *top);
    let off = |x: u32, y: u32| (u64::from(x + wide / 2).abs_diff(middle[0])).pow(2) + (u64::from(y + high / 2).abs_diff(middle[1])).pow(2);
    let places = (0..=size - high).flat_map(|y| (0..=size - wide).map(move |x| (x, y)));
    places.filter(|(x, y)| inside(*x, *y) && free(*x, *y)).min_by_key(|(x, y)| off(*x, *y)).map(|(x, y)| [x, y])
}

/// Colour and name, a row a body, down the picture's right side.
fn legend(image: &mut Rgb, bodies: &[&CutBody], rows: Range<u32>, scale: u32) {
    let swatch = crate::font::text_height(scale);
    let row = swatch + 2 * scale;
    for (cut, y) in bodies.iter().filter(|cut| cut.color != CUT_FACE).zip(rows.clone().step_by(row as usize)) {
        if y + row > rows.end {
            break;
        }
        let wide = swatch + crate::font::text_width(&cut.name, scale) + 4 * scale;
        let x = image.width.saturating_sub(wide);
        image.rect(x, y, x + wide, y + row, LABEL_PLATE);
        image.rect(x + scale, y + scale, x + scale + swatch, y + scale + swatch, cut.color);
        image.text(x + swatch + 3 * scale, y + scale, &cut.name, scale, LABEL_INK);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A name lies wholly on its body, as near the body's middle as what is already drawn lets it.
    #[test]
    fn a_name_is_put_where_it_fits_on_the_body() {
        let bar = |x: u32, y: u32| (10..90).contains(&x) && (40..60).contains(&y);
        let [x, y] = room_for(100, 20, 10, &[], bar).expect("room in the middle");
        assert!(x.abs_diff(40) <= 1 && y.abs_diff(45) <= 1, "{x}, {y} is off the middle");
        let beside = room_for(100, 20, 10, &[[35, 0, 65, 100]], bar).expect("room beside it");
        assert!(beside[0] + 20 <= 35 || beside[0] >= 65, "{beside:?} is over what is drawn there");
        assert_eq!(room_for(100, 20, 30, &[], bar), None, "taller than the bar");
        assert_eq!(room_for(100, 20, 10, &[], |_, _| false), None, "a body that is not in the picture");
    }

    /// A cut through a hundred bodies says a line for each colour and one for the rest.
    #[test]
    fn the_bodies_past_the_palette_are_counted() {
        let bodies: Vec<CutBody> = (0..100).map(|body| CutBody { body, name: format!("b{body}"), color: [1, 2, 255], fraction: 0.01 }).collect();
        let said = bodies_said(&bodies, true);
        assert_eq!((said.len(), said[0].as_str(), said[12].as_str()), (13, "b0 #0102ff", "88 smaller ones #c99454"));
        assert_eq!(bodies_said(&bodies[..2], false), ["b0", "b1"]);
    }
}
