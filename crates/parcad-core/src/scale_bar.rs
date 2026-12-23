//! The ruler on a finished picture.

use crate::cut_bodies::Spot;
use crate::render::{Rgb, LABEL_INK, LABEL_PLATE};
use crate::view::Frame;

/// A drawn ruler, so a dimension can be estimated straight off the image.
///
/// Without one, a render tells you the shape and nothing about the size — and an
/// agent that has to call `measure` to learn whether a boss is 3mm or 30mm will
/// either call it constantly or, worse, guess.
pub struct ScaleBar {
    /// Length of the bar in millimetres — a round number.
    pub mm: f64,
    /// Length of the bar in pixels.
    pub px: u32,
}

impl ScaleBar {
    pub(crate) fn for_frame(frame: Frame, cell: u32) -> ScaleBar {
        let mm_across = frame.across_mm();
        let px_per_mm = cell as f64 / mm_across;

        // Pick the roundest length that covers something like a quarter of the frame.
        let target = mm_across / 4.0;
        let mm = round_1_2_5(target);

        ScaleBar {
            mm,
            px: (mm * px_per_mm).round().max(1.0) as u32,
        }
    }

    pub(crate) fn draw(&self, img: &mut Rgb, scale: u32) {
        let thickness = (2 * scale).max(2);
        let margin = 4 * scale;
        let text = if self.mm >= 1.0 {
            format!("{:.0} MM", self.mm)
        } else {
            format!("{:.2} MM", self.mm)
        };

        let h = crate::font::text_height(scale);
        let y = img.height.saturating_sub(margin + thickness);
        let x = margin;
        let [left, top, right, bottom] = self.covers(img.height, scale);
        img.rect(left, top, right, bottom, LABEL_PLATE);

        // Bar with end ticks, so its extent is unambiguous.
        img.rect(x, y, x + self.px, y + thickness, LABEL_INK);
        let tick = 3 * scale;
        img.rect(x, y.saturating_sub(tick), x + thickness, y + thickness, LABEL_INK);
        img.rect(
            (x + self.px).saturating_sub(thickness),
            y.saturating_sub(tick),
            x + self.px,
            y + thickness,
            LABEL_INK,
        );

        img.text(x, y.saturating_sub(tick + h + scale), &text, scale, LABEL_INK);
    }

    /// The plate the ruler and its number are drawn on, so both read on a pale cut face.
    fn covers(&self, height: u32, scale: u32) -> Spot {
        let tall = 4 * scale + (2 * scale).max(2) + 3 * scale + crate::font::text_height(scale) + 3 * scale;
        let wide = self.px.max(crate::font::text_width("0.05 MM", scale));
        [2 * scale, height.saturating_sub(tall), 6 * scale + wide, height.saturating_sub(2 * scale)]
    }
}

/// Draw the ruler on a finished view, and say what it is worth and what it covers.
///
/// Every render the coin-holder session's user judged was an object floating
/// on black at an unknown scale, and two of that session's six turns were
/// size corrections ("but i said pocket", "its too big"). A picture with no
/// scale in it cannot be the thing a size judgement is made from.
///
/// Only on a shaded view: a region map is an instrument read by colour, and a
/// white bar across it would be a region that is not one.
pub fn draw_scale(image: &mut Rgb, frame: Frame) -> (ScaleBar, Spot) {
    let bar = ScaleBar::for_frame(frame, image.width);
    let scale = (image.width / 160).max(1);
    bar.draw(image, scale);
    let covers = bar.covers(image.height, scale);
    (bar, covers)
}

/// Snap to the nearest 1, 2 or 5 times a power of ten — how rulers are numbered.
fn round_1_2_5(v: f64) -> f64 {
    if v <= 0.0 || !v.is_finite() {
        return 1.0;
    }
    let decade = 10f64.powf(v.log10().floor());
    let n = v / decade;
    let snapped = if n < 1.5 {
        1.0
    } else if n < 3.5 {
        2.0
    } else if n < 7.5 {
        5.0
    } else {
        10.0
    };
    snapped * decade
}
