//! What a case says of the part's walls.

use super::*;
use parcad_occt::{ThicknessResult, ThicknessSample, ThinKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ThicknessExpect {
    /// Samples to fire; the sweep's default when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_samples: Option<usize>,
    /// The thinnest sample must be within `tolerance_mm` of this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_mm: Option<f64>,
    /// Or within these bounds, for a minimum whose closed form is a limit the
    /// samples approach rather than land on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_least_mm: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at_most_mm: Option<f64>,
    #[serde(default = "default_thickness_tolerance")]
    pub tolerance_mm: f64,
    /// The nearest tags of the two faces the thinnest wall lies between,
    /// in either order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub between: Option<[String; 2]>,
    /// The process minimum to sweep with; without it the sweep only looks
    /// for the thinnest place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold_mm: Option<f64>,
    /// What the thinnest place is: `wall`, `feather` or `edge`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    /// The angle the two faces enclose there, degrees, to a tenth of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wedge_deg: Option<f64>,
    /// How many places below `threshold_mm` are not edge readings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub places: Option<usize>,
    /// How many of those no other body printed together with theirs carries
    /// (`ThicknessSample::beside`): the walls the print itself is thin at.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bare: Option<usize>,
    /// Whether the thinnest place is a corner one outline drew
    /// (`ThicknessSample::corner`) rather than two features that met.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drawn: Option<bool>,
    /// How far from that corner's point it is narrower than the floor, mm,
    /// within `tolerance_mm`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tip_mm: Option<f64>,
}

fn default_thickness_tolerance() -> f64 {
    0.01
}

/// Thin places that are no edge reading and that `keep` takes.
fn places_of(got: Option<&ThicknessResult>, keep: impl Fn(&ThicknessSample) -> bool) -> usize {
    got.map_or(0, |t| t.thin_spots.iter().filter(|s| s.kind != ThinKind::Edge && keep(s)).count())
}

pub(super) fn compare(out: &mut Vec<Mismatch>, want: &ThicknessExpect, got: Option<&ThicknessResult>) {
    match got.and_then(|t| t.min.as_ref()) {
        None => out.push(Mismatch { field: "perception.thickness".into(), detail: "nothing was measured".into() }),
        Some(min) => {
            if let Some(w) = want.min_mm {
                abs_check(out, "perception.thickness.min_mm", w, min.thickness_mm, want.tolerance_mm);
            }
            if let Some(lo) = want.at_least_mm {
                if min.thickness_mm < lo - want.tolerance_mm {
                    out.push(Mismatch {
                        field: "perception.thickness.at_least_mm".into(),
                        detail: format!("expected at least {lo}, measured {:.4}", min.thickness_mm),
                    });
                }
            }
            if let Some(hi) = want.at_most_mm {
                if min.thickness_mm > hi + want.tolerance_mm {
                    out.push(Mismatch {
                        field: "perception.thickness.at_most_mm".into(),
                        detail: format!("expected at most {hi}, measured {:.4}", min.thickness_mm),
                    });
                }
            }
            if let Some(kind) = &want.kind {
                let got = format!("{:?}", min.kind).to_lowercase();
                if &got != kind {
                    out.push(Mismatch {
                        field: "perception.thickness.kind".into(),
                        detail: format!("expected {kind}, measured {got} at {:?}", min.at),
                    });
                }
            }
            if let Some(w) = want.wedge_deg {
                match min.wedge_deg {
                    Some(got) => abs_check(out, "perception.thickness.wedge_deg", w, got, 0.1),
                    None => out.push(Mismatch {
                        field: "perception.thickness.wedge_deg".into(),
                        detail: "no angle was measured".into(),
                    }),
                }
            }
            if let Some(drawn) = want.drawn {
                if min.corner.is_some() != drawn {
                    out.push(Mismatch {
                        field: "perception.thickness.drawn".into(),
                        detail: format!("expected {}a drawn corner at {:?}, measured {:?}", if drawn { "" } else { "no " }, min.at, min.corner),
                    });
                }
            }
            if let Some(tip) = want.tip_mm {
                match min.corner {
                    Some(c) => abs_check(out, "perception.thickness.tip_mm", tip, c.tip_mm, want.tolerance_mm),
                    None => out.push(Mismatch {
                        field: "perception.thickness.tip_mm".into(),
                        detail: "the thinnest place is no drawn corner".into(),
                    }),
                }
            }
            if let Some(places) = want.places {
                let got = places_of(got, |_| true);
                if got != places {
                    out.push(Mismatch {
                        field: "perception.thickness.places".into(),
                        detail: format!("expected {places} places that are not edges, measured {got}"),
                    });
                }
            }
            if let Some(bare) = want.bare {
                let got = places_of(got, |s| s.beside.is_none());
                if got != bare {
                    out.push(Mismatch {
                        field: "perception.thickness.bare".into(),
                        detail: format!("expected {bare} places no body beside them carries, measured {got}"),
                    });
                }
            }
            if let Some(between) = &want.between {
                let mut got = [
                    min.tags.first().cloned().unwrap_or_default(),
                    min.opposite_tags.first().cloned().unwrap_or_default(),
                ];
                got.sort();
                let mut want_sorted = between.clone();
                want_sorted.sort();
                if got != want_sorted {
                    out.push(Mismatch {
                        field: "perception.thickness.between".into(),
                        detail: format!("expected {between:?}, measured {got:?} at {:?}", min.at),
                    });
                }
            }
        }
    }
}
