//! Where the pieces go on their beds: alike pieces turned alike and side by
//! side, in rows about the middle. For looking at; a slicer packs.

use parcad_core::printers::Bed;

use super::{Piece, GAP_MM};

/// A group this small on its bed stays in one row if it can: past it, rows.
const SMALL_ON_BED: f64 = 0.6;
/// How many row lengths are tried between the widest piece and the bed.
const ROWS_TRIED: usize = 40;

/// Turn each piece the way the first one like it lies, and note which that is.
pub(super) fn turn_alike(pieces: &mut [Piece]) {
    for i in 0..pieces.len() {
        pieces[i].like = i;
        let (before, rest) = pieces.split_at_mut(i);
        let piece = &mut rest[0];
        let Some((like, turned)) = before.iter().enumerate().filter(|(j, first)| first.like == *j).find_map(|(j, first)| Some((j, piece.turned_like(first)?))) else {
            continue;
        };
        (piece.like, piece.squared) = (like, Some(turned));
    }
}

/// The middle of each piece's underside, `(bed, x, y)` from that bed's
/// middle, and how many beds that takes. `alone` has a bed to itself.
pub(super) fn arrange(pieces: &[Arranged], bed: &Bed) -> (usize, Vec<(usize, [f64; 2])>) {
    let room = [bed.x - 2.0 * GAP_MM, bed.y - 2.0 * GAP_MM];
    let mut order: Vec<usize> = (0..pieces.len()).collect();
    // The deepest first, and alike pieces together in the script's order.
    order.sort_by(|a, b| {
        let [first, second] = [a, b].map(|i| pieces[*i].like);
        pieces[second].size[1].total_cmp(&pieces[first].size[1]).then(first.cmp(&second)).then(a.cmp(b))
    });
    let mut plates: Vec<Vec<usize>> = Vec::new();
    for i in order {
        let joins = |plate: &&mut Vec<usize>| {
            let with: Vec<usize> = plate.iter().copied().chain([i]).collect();
            let [wide, deep] = extent(pieces, &rows(pieces, &with, room[0]));
            !with.iter().any(|j| pieces[*j].alone) && wide <= room[0] && deep <= room[1]
        };
        match plates.iter_mut().find(joins) {
            Some(plate) => plate.push(i),
            None => plates.push(vec![i]),
        }
    }
    let mut at = vec![(0, [0.0; 2]); pieces.len()];
    for (n, plate) in plates.iter().enumerate() {
        let mut rows = best_rows(pieces, plate, bed, room);
        // The tallest at the back, where it hides nothing.
        let tall = |row: &[usize]| row.iter().map(|i| pieces[*i].size[2]).fold(0.0, f64::max);
        rows.sort_by(|a, b| tall(b).total_cmp(&tall(a)));
        let mut back = extent(pieces, &rows)[1] / 2.0;
        for row in &rows {
            let [wide, deep] = extent(pieces, std::slice::from_ref(row));
            let mut left = -wide / 2.0;
            for i in row {
                at[*i] = (n, [left + pieces[*i].size[0] / 2.0, back - deep / 2.0]);
                left += pieces[*i].size[0] + GAP_MM;
            }
            back -= deep + GAP_MM;
        }
    }
    (plates.len(), at)
}

/// A piece as [`arrange`] places it.
pub(super) struct Arranged {
    pub size: [f64; 3],
    /// The first piece it is like, or itself.
    pub like: usize,
    pub alone: bool,
}

fn rows(pieces: &[Arranged], plate: &[usize], length: f64) -> Vec<Vec<usize>> {
    let mut rows: Vec<Vec<usize>> = Vec::new();
    let mut used = f64::INFINITY;
    for i in plate {
        let wide = pieces[*i].size[0];
        if used + GAP_MM + wide > length + 1e-9 {
            rows.push(Vec::new());
            used = -GAP_MM;
        }
        used += GAP_MM + wide;
        rows.last_mut().expect("the first piece opens a row").push(*i);
    }
    rows
}

/// Width and depth of rows one behind another.
fn extent(pieces: &[Arranged], rows: &[Vec<usize>]) -> [f64; 2] {
    let wide = |row: &Vec<usize>| row.iter().map(|i| pieces[*i].size[0] + GAP_MM).sum::<f64>() - GAP_MM;
    let deep = |row: &Vec<usize>| row.iter().map(|i| pieces[*i].size[1]).fold(0.0, f64::max) + GAP_MM;
    [rows.iter().map(wide).fold(0.0, f64::max), rows.iter().map(deep).sum::<f64>() - GAP_MM]
}

/// The rows that keep the group furthest from the bed's edges.
fn best_rows(pieces: &[Arranged], plate: &[usize], bed: &Bed, room: [f64; 2]) -> Vec<Vec<usize>> {
    let widest = plate.iter().map(|i| pieces[*i].size[0]).fold(0.0, f64::max);
    let share = |rows: &[Vec<usize>]| {
        let [wide, deep] = extent(pieces, rows);
        if deep > room[1] { f64::INFINITY } else { (wide / bed.x).max(deep / bed.y).max(SMALL_ON_BED) }
    };
    (0..=ROWS_TRIED)
        .map(|i| rows(pieces, plate, room[0] + (widest - room[0]).min(0.0) * i as f64 / ROWS_TRIED as f64))
        .min_by(|a, b| share(a).total_cmp(&share(b)).then(a.len().cmp(&b.len())))
        .expect("a row length was tried")
}
