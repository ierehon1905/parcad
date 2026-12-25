//! A pin pressed into a printed hole, told once nothing fails: how far the
//! bore is stretched, against what, and what the user has to say. Silent for
//! most parts. docs/NEXT.md, "A press fit that cracks its hole".

use parcad_core::brief::Brief;
use serde::Serialize;

/// Below this stretch the note stays silent whatever the filament: the lowest
/// strain any datasheet read on 2026-12-12 allows (Polymaker ASA, at break,
/// printed across layers).
pub const SILENT_BELOW_PCT: f64 = 1.65;

/// How much smaller than drawn desktop printers have made holes, on the
/// diameter, mm (Popescu et al., Appl. Sci. 13(1):41, 2023).
const PRINTERS_MEASURED_SMALLER_MM: (f64, f64) = (0.12, 0.5);

/// At most this many notes in one reply; the deepest first.
const MOST: usize = 3;

/// A round body sunk coaxially into a printed body's bore, as measured.
#[derive(Debug, Clone, PartialEq)]
pub struct PressRing {
    pub hole: String,
    pub pin: String,
    pub bore_radius_mm: f64,
    pub interference_mm: f64,
    /// False when a slit opens the bore to the outside: no hoop to stretch.
    pub ring_closed: bool,
    /// Whether the axis runs with the way the hole's body prints.
    pub axis_along_print: Option<bool>,
    /// Whether the pin is printed too, so it gives a little itself.
    pub pin_printed: bool,
}

/// The press fits a build is told about: a sentence for each pressed bore
/// that stretches past its limit, in one string.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(transparent)]
pub struct PressFitReport {
    pub note: String,
}

impl PressFitReport {
    /// The report for a build's bodies and pairs: a bore counts when its body
    /// is printed, and the pin is printed too unless it is bought, made from
    /// a sheet, or a reference.
    pub fn of_bodies(brief: Option<&Brief>, bodies: &[crate::BodyReport], pairs: &[crate::BodyFit]) -> Option<Self> {
        let printed = |name: &str| {
            bodies.iter().find(|b| b.name == name).is_some_and(|b| !b.reference && b.made.is_none() && b.bought.is_none())
        };
        let rings: Vec<PressRing> = pairs
            .iter()
            .filter_map(|pair| pair.press_fit.as_ref())
            .filter(|seat| printed(&seat.hole))
            .map(|seat| PressRing {
                hole: seat.hole.clone(),
                pin: seat.pin.clone(),
                bore_radius_mm: seat.bore_radius_mm,
                interference_mm: seat.interference_mm,
                ring_closed: seat.ring_closed,
                axis_along_print: seat.axis_along_print,
                pin_printed: printed(&seat.pin),
            })
            .collect();
        Self::of(&rings, brief)
    }

    /// None when no bore is stretched past its limit, or the user has said a
    /// test print settled the fits.
    pub fn of(rings: &[PressRing], brief: Option<&Brief>) -> Option<Self> {
        if brief.and_then(|b| b.fits_test_printed) == Some(true) {
            return None;
        }
        let mut rings: Vec<&PressRing> = rings.iter().collect();
        rings.sort_by(|a, b| b.interference_mm.total_cmp(&a.interference_mm));
        let notes: Vec<String> = rings.into_iter().filter_map(|ring| note(ring, brief)).take(MOST).collect();
        (!notes.is_empty()).then(|| Self { note: notes.join(" ") })
    }
}

fn note(ring: &PressRing, brief: Option<&Brief>) -> Option<String> {
    if !ring.ring_closed || ring.bore_radius_mm <= 0.0 || ring.interference_mm <= 0.0 {
        return None;
    }
    let smaller = brief.and_then(|b| b.holes_print_smaller_by_mm);
    let limit = brief.and_then(|b| b.material.as_ref()).and_then(|m| m.strain_limit());
    let threshold = limit.as_ref().map_or(SILENT_BELOW_PCT, |l| l.pct);
    let stretch = |shrink_mm: f64| (ring.interference_mm + shrink_mm / 2.0) / ring.bore_radius_mm * 100.0;
    let stated = stretch(smaller.unwrap_or(0.0));
    if stated <= threshold {
        return None;
    }

    let up_to = if ring.pin_printed { "up to " } else { "" };
    let mut out = format!(
        "press fit: {} in {}'s Ø{:.2} bore, {:.2} mm a side. ",
        ring.pin,
        ring.hole,
        ring.bore_radius_mm * 2.0,
        ring.interference_mm
    );
    match smaller {
        Some(mm) => out += &format!(
            "With holes printing {mm} mm small, as stated, the bore stretches {up_to}{stated:.1} %"
        ),
        None => {
            let (lo, hi) = PRINTERS_MEASURED_SMALLER_MM;
            out += &format!(
                "How tight it prints depends on how much smaller this printer makes holes, which nothing here knows \
                 (desktop printers measured {lo}–{hi} mm). The bore stretches {up_to}{stated:.1} % as drawn, {:.1}–{:.1} % \
                 printed",
                stretch(lo),
                stretch(hi)
            )
        }
    }
    match &limit {
        Some(l) => out += &format!(", over the {:.1} % limit: {} ({}).", l.pct, l.from, l.source),
        None => out += &format!(", over {SILENT_BELOW_PCT} %, the lowest strain any filament datasheet allows."),
    }
    if ring.axis_along_print == Some(false) {
        out += " Its hoop runs across the layers, where a print is weakest.";
    }
    let mut ask = Vec::new();
    if smaller.is_none() {
        ask.push("how much smaller their holes print (a coupon, or their slicer's hole compensation)");
    }
    if limit.is_none() {
        ask.push("which filament, with its datasheet's strain at yield or break and the URL");
    }
    if !ask.is_empty() {
        out += &format!(
            " Ask the user {}, then state it as `brief: {{ holesPrintSmallerByMm, material: {{ name, strainAtYieldPct, source }} }}`.",
            ask.join(" and ")
        );
    }
    out += &format!(
        " {} a slit from the bore to the edge, a bore of Ø{:.2} or more, or a test coupon; \
         fitsTestPrinted: true once a print settles it.",
        if ask.is_empty() { "Offer" } else { "Or offer" },
        loosest_bore(ring, threshold, smaller.unwrap_or(0.0))
    );
    Some(out)
}

/// The drawn bore at which the printed one stretches exactly `threshold_pct`,
/// rounded up to the next hundredth.
fn loosest_bore(ring: &PressRing, threshold_pct: f64, shrink_mm: f64) -> f64 {
    let pin_radius = ring.bore_radius_mm + ring.interference_mm;
    let printed = 2.0 * pin_radius / (1.0 + threshold_pct / 100.0);
    ((printed + shrink_mm) * 100.0).ceil() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use parcad_core::brief::{Material, StatedMaterial};

    fn dowel() -> PressRing {
        PressRing {
            hole: "plate".into(),
            pin: "pin".into(),
            bore_radius_mm: 2.4,
            interference_mm: 0.1,
            ring_closed: true,
            axis_along_print: Some(true),
            pin_printed: false,
        }
    }

    fn bearing() -> PressRing {
        PressRing { hole: "block".into(), pin: "bearing".into(), bore_radius_mm: 10.9, ..dowel() }
    }

    fn brief(material: Option<Material>, smaller: Option<f64>) -> Brief {
        Brief { material, holes_print_smaller_by_mm: smaller, ..Brief::default() }
    }

    fn prusament() -> Material {
        Material::Stated(StatedMaterial {
            name: "Prusament PLA".into(),
            strain_at_yield_pct: Some(2.9),
            strain_at_break_pct: None,
            source: "https://prusament.com/tds".into(),
        })
    }

    #[test]
    fn a_dowel_in_a_small_bore_is_told_and_asks_for_both_numbers() {
        let report = PressFitReport::of(&[dowel()], None).expect("4.2 % is past every datasheet");
        let note = &report.note;
        assert!(note.contains("Ø4.80 bore, 0.10 mm a side"), "{note}");
        assert!(note.contains("stretches 4.2 % as drawn, 6.7–14.6 % printed"), "{note}");
        assert!(note.contains("how much smaller their holes print") && note.contains("which filament"), "{note}");
        assert!(note.contains("a bore of Ø4.92 or more"), "{note}");
    }

    #[test]
    fn a_bearing_seat_is_silent() {
        assert!(PressFitReport::of(&[bearing()], None).is_none(), "0.9 % is under the lowest datasheet");
    }

    #[test]
    fn a_slit_ring_and_a_settled_fit_are_silent() {
        assert!(PressFitReport::of(&[PressRing { ring_closed: false, ..dowel() }], None).is_none());
        let settled = Brief { fits_test_printed: Some(true), ..Brief::default() };
        assert!(PressFitReport::of(&[dowel()], Some(&settled)).is_none());
    }

    #[test]
    fn a_stated_material_and_printer_are_quoted_with_their_source() {
        let stated = brief(Some(prusament()), Some(0.15));
        let note = &PressFitReport::of(&[dowel()], Some(&stated)).expect("7.3 % over 2.0 %").note;
        assert!(note.contains("With holes printing 0.15 mm small, as stated, the bore stretches 7.3 %"), "{note}");
        assert!(note.contains("over the 2.0 % limit: 70 % of the 2.9 % strain at yield stated for Prusament PLA"), "{note}");
        assert!(note.contains("(https://prusament.com/tds)"), "{note}");
        assert!(!note.contains("Ask the user") && note.contains(" Offer a slit"), "nothing left to ask: {note}");
        assert!(note.contains("a bore of Ø5.06 or more"), "{note}");
    }

    #[test]
    fn a_stated_stretchy_filament_takes_the_dowel_silently() {
        let tpu = Material::Stated(StatedMaterial {
            name: "TPU 95A".into(),
            strain_at_yield_pct: None,
            strain_at_break_pct: Some(580.0),
            source: "https://example.com/tpu".into(),
        });
        assert!(PressFitReport::of(&[dowel()], Some(&brief(Some(tpu), Some(0.2)))).is_none());
    }

    #[test]
    fn a_printed_pin_and_a_bore_across_layers_say_so() {
        let ring = PressRing { pin_printed: true, axis_along_print: Some(false), ..dowel() };
        let note = &PressFitReport::of(&[ring], None).unwrap().note;
        assert!(note.contains("stretches up to 4.2 %"), "{note}");
        assert!(note.contains("across the layers"), "{note}");
    }
}
