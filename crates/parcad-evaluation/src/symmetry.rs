//! Alike holes that stand unmirrored: a flag until the script says the pair
//! is meant. docs/PERCEPTION.md §38.

use crate::round_mm;
use parcad_occt::protocol::Unmirrored;
use serde::Serialize;

const AXES: [&str; 3] = ["x", "y", "z"];
/// An offset under this is the same place, mm: `mirror::PLACE_MM`.
const SAME_PLACE_MM: f64 = 0.01;

/// What the kernel found, the task, and the way out that leaves the choice
/// with the user. Never a door.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct SymmetryReport {
    /// `flagged`, then how many pairs and what is asked; `stated`, then the
    /// brief's own words.
    pub verdict: String,
    /// The script's `brief: { asymmetric }`: the reason these pairs are meant.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stated: Option<String>,
    pub unmirrored: Vec<UnmirroredPair>,
}

#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
pub struct UnmirroredPair {
    /// The pair in one sentence, with its measurements.
    pub what: String,
    /// The named body it is on, for a part in several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<String>,
    /// The two places, mm.
    pub at: [[f64; 3]; 2],
    /// For a window's own line: whether both are holes, how many of the body's
    /// round faces are like them, and their diameters, mm, least first.
    #[schemars(skip)]
    pub holes: bool,
    #[schemars(skip)]
    pub alike: usize,
    #[schemars(skip)]
    pub diameters_mm: Vec<f64>,
    /// The round faces there, in the kernel's face numbers, for a window to light.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[schemars(skip)]
    pub faces: Vec<u32>,
}

/// What a pair's members are called: holes where their rims say so.
fn noun(holes: bool) -> &'static str {
    if holes {
        "holes"
    } else {
        "round faces"
    }
}

impl UnmirroredPair {
    fn of(found: &Unmirrored) -> Self {
        let diameters: Vec<String> = found.diameters_mm.iter().map(|d| format!("Ø{}", round_mm(*d))).collect();
        let along = (0..3).find(|&k| found.axis[k].abs() > 0.999).map(|k| format!(" along {}", AXES[k])).unwrap_or_default();
        let of = if found.alike == 2 { "the 2".to_string() } else { format!("2 of the {}", found.alike) };
        let whose = found.body.as_ref().map(|body| format!(" in body `{body}`")).unwrap_or_default();
        let mut image = found.places[0];
        image[found.about] = 2.0 * found.at_mm - image[found.about];
        let off: Vec<String> = (0..3)
            .map(|k| (k, (found.places[1][k] - image[k]).abs()))
            .filter(|(_, d)| *d > SAME_PLACE_MM)
            .map(|(k, d)| format!("{} mm along {}", round_mm(d), AXES[k]))
            .collect();
        let at = found.places.map(crate::round_point);
        Self {
            what: format!(
                "{of} alike {} {}{along}{whose} have no mirror partner about {} = {}, where {} other pairs of round faces \
                 mirror: one at {:?} and one at {:?}, which is {} from the first's mirror place",
                noun(found.holes),
                diameters.join(" and "),
                AXES[found.about],
                round_mm(found.at_mm),
                found.mirrored_pairs,
                at[0],
                at[1],
                off.join(" and "),
            ),
            body: found.body.clone(),
            at,
            holes: found.holes,
            alike: found.alike,
            diameters_mm: found.diameters_mm.iter().map(|d| round_mm(*d)).collect(),
            faces: found.faces.clone(),
        }
    }
}

impl SymmetryReport {
    /// The verdict for the pairs the kernel found; none for a part with none.
    /// `stated` is the brief's `asymmetric`.
    pub fn of(found: &[Unmirrored], stated: Option<&str>) -> Option<Self> {
        if found.is_empty() {
            return None;
        }
        let (pairs, stand, are, on) = match found.len() {
            1 => ("1 pair".to_string(), "stands", "is", "on"),
            n => (format!("{n} pairs"), "stand", "are", "each on"),
        };
        let what = noun(found.iter().all(|pair| pair.holes));
        let verdict = match stated {
            Some(reason) => format!("stated: {pairs} of alike {what} {stand} unmirrored and {are} meant, as the brief says: \"{reason}\""),
            None => format!(
                "flagged: {pairs} of alike {what} {stand} unmirrored, {on} a body whose other round faces mirror. Tell the user \
                 where they stand, and why if you placed them, before saying the part is done. If the user says it is meant, \
                 write their reason as `brief: {{ asymmetric: \"…\" }}`: their word, never one written to clear this flag. \
                 Otherwise mirror the pair"
            ),
        };
        Some(Self { verdict, stated: stated.map(str::to_owned), unmirrored: found.iter().map(UnmirroredPair::of).collect() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screws() -> Unmirrored {
        Unmirrored {
            body: Some("base".into()),
            diameters_mm: vec![3.4, 6.6],
            axis: [0.0, 0.0, 1.0],
            alike: 4,
            about: 0,
            at_mm: 0.0,
            mirrored_pairs: 9,
            places: [[-28.8, 18.55, 2.75], [31.0, 2.193, 2.75]],
            holes: true,
            faces: vec![60, 62, 74, 76],
        }
    }

    #[test]
    fn a_pair_is_flagged_until_the_brief_says_it_is_meant() {
        assert!(SymmetryReport::of(&[], Some("the cable")).is_none());
        let flagged = SymmetryReport::of(&[screws()], None).unwrap();
        assert!(flagged.verdict.starts_with("flagged: 1 pair of alike holes stands unmirrored"), "{}", flagged.verdict);
        assert_eq!(
            flagged.unmirrored[0].what,
            "2 of the 4 alike holes Ø3.4 and Ø6.6 along z in body `base` have no mirror partner about x = 0, where 9 other \
             pairs of round faces mirror: one at [-28.8, 18.55, 2.75] and one at [31.0, 2.193, 2.75], which is 2.2 mm along x and 16.357 mm \
             along y from the first's mirror place"
        );
        let posts = Unmirrored { holes: false, ..screws() };
        let stated = SymmetryReport::of(&[screws(), posts], Some("the front screws clear the power cable")).unwrap();
        assert!(stated.unmirrored[1].what.starts_with("2 of the 4 alike round faces Ø3.4"), "{}", stated.unmirrored[1].what);
        assert_eq!(
            stated.verdict,
            "stated: 2 pairs of alike round faces stand unmirrored and are meant, as the brief says: \"the front screws clear the power cable\""
        );
        assert_eq!(stated.stated.as_deref(), Some("the front screws clear the power cable"));
    }
}
