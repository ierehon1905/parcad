//! What a printer leaves on a surface: one table of beads, which both tracers read. A bead only
//! turns the surface's normal, and the light draws the line; the shape stays as designed. Between two
//! beads the white of the gloss is lost, as each hides the other's foot, and the plastic keeps its colour.
//!
//! The table comes at every fineness, each half the last. A tracer reads the one whose rows are as
//! wide as its pixels need: lines too fine to draw average out, and what they did to the light
//! stays as a duller gloss, where the denoiser would otherwise smear them into scratches.

use crate::Layers;
use glam::{Vec2, Vec3};

/// Lines before the table comes round again: 51 mm of 0.2 mm layers, so the repeat is not seen.
pub const LINES: usize = 256;
/// Rows across one line, at the finest.
pub const STEPS: usize = 16;
pub const LEVELS: usize = 9;
/// An extruded line on a face that lies flat, for the usual 0.4 mm nozzle.
pub const LINE_WIDE_MM: f32 = 0.42;
/// From this cosine to the way up, a face shows the lines of one layer and no longer the layers.
pub const LIES_FLAT: f32 = 0.998;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    /// The edges of the layers.
    Wall,
    /// The lines of the last one.
    Top,
    /// The same, pressed against the bed or a support.
    Under,
}

impl Side {
    pub const ALL: [Side; 3] = [Side::Wall, Side::Top, Side::Under];

    pub fn of(facing: Vec3, up: Vec3) -> Side {
        match facing.dot(up) {
            c if c > LIES_FLAT => Side::Top,
            c if c < -LIES_FLAT => Side::Under,
            _ => Side::Wall,
        }
    }
}

/// Row by row, the normal's tilt towards the next line (x) and how much of its gloss shows (y): every
/// level of one side, finest first.
pub fn table(side: Side) -> Vec<Vec<Vec2>> {
    let finest = (0..LINES * STEPS).map(|row| bead(side, row / STEPS, ((row % STEPS) as f32 + 0.5) / STEPS as f32)).collect();
    std::iter::successors(Some(finest), |finer: &Vec<Vec2>| {
        Some(finer.chunks_exact(2).map(|two| (two[0] + two[1]) / 2.0).collect())
    })
    .take(LEVELS)
    .collect()
}

/// The middle of a bead that nothing beside it hides, as a share of its half.
const CREST: f32 = 0.3;

fn bead(side: Side, line: usize, across: f32) -> Vec2 {
    let x = 2.0 * across - 1.0;
    // `hidden` is how much of its gloss a bead loses to its neighbour: a flat layer's lines are ironed level.
    let (round, uneven, hidden) = match side {
        Side::Wall => (1.1, 0.03, 0.85),
        Side::Top => (0.34, 0.015, 0.2),
        Side::Under => (0.12, 0.005, 0.1),
    };
    let foot = ((x.abs() - CREST) / (1.0 - CREST)).clamp(0.0, 1.0);
    let shine = 1.0 - hidden * foot * foot * (3.0 - 2.0 * foot);
    Vec2::new(round * x.signum() * x.abs().powf(2.5) + uneven * wander(side, line), shine)
}

/// Each line sits a hair off its neighbours, and whole runs of them drift: flow, heat, the screw.
fn wander(side: Side, line: usize) -> f32 {
    [(1, 1.0), (4, 0.3), (16, 0.15)]
        .iter()
        .map(|&(run, much)| {
            let at = line as f32 / run as f32;
            let (from, t) = (at.floor() as usize, at.fract());
            let next = (from + 1) % (LINES / run);
            much * (chance(side, run, from) * (1.0 - t) + chance(side, run, next) * t)
        })
        .sum()
}

/// Even over −1..1, and the same every time.
fn chance(side: Side, run: usize, at: usize) -> f32 {
    let mut x = (at as u32).wrapping_mul(0x9e37_79b9) ^ (run as u32).wrapping_mul(0x85eb_ca6b) ^ ((side as u32 + 1) << 20);
    x = (x ^ (x >> 15)).wrapping_mul(0x2c1b_3c6d);
    x = (x ^ (x >> 12)).wrapping_mul(0x297a_2d39);
    (x ^ (x >> 15)) as f32 / u32::MAX as f32 * 2.0 - 1.0
}

/// How much of the tilt each level no longer draws, as the variance it adds to the gloss's own.
/// Halved: a bead spreads the light across its line and not along it, and a gloss here is round.
pub fn undrawn(table: &[Vec<Vec2>]) -> Vec<f32> {
    let swing = |level: &Vec<Vec2>| level.iter().map(|bead| bead.x * bead.x).sum::<f32>() / level.len() as f32;
    let whole = swing(&table[0]);
    table.iter().map(|level| (whole - swing(level)) / 2.0).collect()
}

/// The roughness of a gloss with that much more spread.
pub fn duller(roughness: f32, undrawn: f32) -> f32 {
    (roughness.powi(4) + undrawn).powf(0.25).min(1.0)
}

/// A line needs this many pixels before a denoised picture draws it as one.
pub const PIXELS_A_ROW: f32 = 1.3;

/// The level to read where a pixel is `seen_mm` wide, on lines `line_mm` apart.
pub fn level(seen_mm: f32, line_mm: f32) -> f32 {
    (seen_mm * PIXELS_A_ROW * STEPS as f32 / line_mm).max(1.0).log2().min((LEVELS - 1) as f32)
}

/// One row of a level, `lines` lines from where they start.
pub fn row(level: &[Vec2], lines: f32) -> Vec2 {
    level[((lines / LINES as f32).rem_euclid(1.0) * level.len() as f32) as usize % level.len()]
}

impl Layers {
    fn up(&self) -> Vec3 {
        self.up.into()
    }

    /// The bed's own x and y.
    pub fn plane(&self) -> (Vec3, Vec3) {
        let up = self.up();
        let axis = if up.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
        let along = (axis - up * axis.dot(up)).normalize();
        (along, up.cross(along))
    }

    /// Across the lines of an even layer that lies flat, a diagonal of the bed; an odd one's run square to it.
    pub fn across(&self) -> Vec3 {
        let (x, y) = self.plane();
        (x + y).normalize()
    }

    /// How far apart the lines of this side are.
    pub fn line_mm(&self, side: Side) -> f32 {
        if side == Side::Wall { self.height_mm } else { LINE_WIDE_MM }
    }

    /// How many lines fill what shows of each layer where a wall leans, `leans` being the cosine to the
    /// way up, and how much they look like a flat face's lines rather than a wall's edges, 0 to 1.
    pub fn slope(&self, leans: f32) -> (f32, f32) {
        let shows = self.height_mm / (1.0 - leans * leans).max(1e-6).sqrt();
        let flat = (shows - self.height_mm) / (LINE_WIDE_MM - self.height_mm).max(1e-3);
        ((shows / LINE_WIDE_MM).round().max(1.0), flat.clamp(0.0, 1.0))
    }

    /// The leans between which `slope` gives one count of lines, and one of `steps` + 1 even shares.
    pub fn slope_changes(&self, steps: usize) -> Vec<f32> {
        let shares = (0..steps).map(|k| self.height_mm + (LINE_WIDE_MM - self.height_mm).max(1e-3) * (k as f32 + 0.5) / steps as f32);
        let counts = (1..).map(|n| (n as f32 + 0.5) * LINE_WIDE_MM);
        let lean = |shows: f32| (1.0 - (self.height_mm / shows).powi(2)).max(0.0).sqrt();
        shares.map(lean).chain(counts.map(lean).take_while(|lean| *lean < LIES_FLAT)).flat_map(|lean| [lean, -lean]).collect()
    }

    /// The way across the lines at a triangle, and where along it they start.
    pub fn across_at(&self, side: Side, point: Vec3) -> (Vec3, f32) {
        if side == Side::Wall {
            return (self.up(), self.bed_mm);
        }
        let layer = ((point.dot(self.up()) - self.bed_mm) / self.height_mm).round();
        let across = self.across();
        (if layer.rem_euclid(2.0) < 0.5 { across } else { self.up().cross(across) }, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_finer_than_a_pixel_leaves_no_line() {
        let swing = |level: &[Vec2]| level.iter().map(|bead| bead.x.abs()).fold(0.0, f32::max);
        for side in Side::ALL {
            let table = table(side);
            assert_eq!(table[LEVELS - 1].len(), LINES * STEPS >> (LEVELS - 1));
            let whole_line = &table[STEPS.ilog2() as usize];
            assert!(swing(whole_line) < swing(&table[0]) / 3.0, "{side:?}: {} of {}", swing(whole_line), swing(&table[0]));
        }
    }

    #[test]
    fn a_line_shines_along_its_middle_and_not_between() {
        let finest = &table(Side::Wall)[0];
        assert!(finest[STEPS / 2].y > 0.95 && finest[0].y < 0.2 && finest[STEPS - 1].y < 0.2);
    }

    #[test]
    fn a_line_not_drawn_dulls_the_gloss_instead() {
        let undrawn = undrawn(&table(Side::Wall));
        assert_eq!(duller(0.2, undrawn[0]), 0.2);
        assert!(undrawn.windows(2).all(|w| w[1] >= w[0]));
        assert!(duller(0.2, undrawn[LEVELS - 1]) > 1.5 * 0.2);
    }

    #[test]
    fn a_slope_changes_only_where_it_says() {
        let laid = Layers { up: [0.0, 0.0, 1.0], bed_mm: 0.0, height_mm: 0.2 };
        let looks = |lean: f32| {
            let (beads, flat) = laid.slope(lean);
            (beads as u32, (flat * 4.0).round() as u32)
        };
        let mut changes = laid.slope_changes(4);
        changes.sort_by(f32::total_cmp);
        for lean in changes.windows(2).map(|w| (w[0] + 1e-5, w[1] - 1e-5)).filter(|(from, to)| from < to) {
            assert_eq!(looks(lean.0), looks(lean.1), "{lean:?}");
        }
        assert_eq!(looks(0.0), (1, 0));
        assert_eq!(looks(0.9), (1, 4));
    }

    #[test]
    fn the_table_meets_itself_where_it_comes_round() {
        for side in Side::ALL {
            let steps: Vec<f32> = (0..LINES).map(|line| (wander(side, (line + 1) % LINES) - wander(side, line)).abs()).collect();
            assert!(steps[LINES - 1] <= steps[..LINES - 1].iter().copied().fold(0.0, f32::max));
        }
    }

    #[test]
    fn a_flat_layer_runs_square_to_the_one_under_it() {
        for up in [Vec3::Z, Vec3::NEG_Z, Vec3::X, Vec3::new(0.6, 0.0, 0.8)] {
            let layers = Layers { up: up.into(), bed_mm: 0.0, height_mm: 0.2 };
            let (one, _) = layers.across_at(Side::Top, up * 1.0);
            let (next, _) = layers.across_at(Side::Top, up * 1.2);
            assert!(one.dot(next).abs() < 1e-5 && one.dot(up).abs() < 1e-5 && (one.length() - 1.0).abs() < 1e-5);
        }
    }
}
