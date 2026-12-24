//! The bed a part is held to. What the brief states is what counts; the names
//! known here only save a user looking up the size of a common printer, and
//! nothing else in ParCAD knows any of them.

use serde::{Deserialize, Serialize};

/// What a printer prints, in mm.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Bed {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

impl Bed {
    fn new(name: &str, [x, y, z]: [f64; 3]) -> Self {
        Self { name: name.to_owned(), x, y, z }
    }
}

/// The printer a brief is for: its name, or its bed as the user gives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Printer {
    Named(String),
    Stated(StatedPrinter),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatedPrinter {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub bed: [f64; 3],
}

/// What a `printer` takes, as a refusal says: `app/src/dsl/brief.ts` says the same.
pub const PRINTER_RULE: &str = "its name, \"Bambu P1S\", or its own size, { name: \"Voron 2.4\", bed: [300, 300, 280] }, bed the largest [x, y, z] it prints in mm";

impl Printer {
    /// As the author wrote it, for a reply.
    pub fn given(&self) -> String {
        match self {
            Printer::Named(name) => name.clone(),
            Printer::Stated(StatedPrinter { name: Some(name), .. }) => name.clone(),
            Printer::Stated(StatedPrinter { bed: [x, y, z], .. }) => format!("{x} × {y} × {z} mm"),
        }
    }

    /// Its bed: the stated one, or a known printer's; none for a name nobody here knows.
    pub fn bed(&self) -> Option<Bed> {
        match self {
            Printer::Named(name) => known(name),
            Printer::Stated(stated) => Some(Bed::new(&self.given(), stated.bed)),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        match self {
            Printer::Stated(StatedPrinter { bed, .. }) if !bed.iter().all(|side| *side > 0.0 && side.is_finite()) => {
                Err(format!("brief printer is {PRINTER_RULE}, each side above zero; got [{}, {}, {}]", bed[0], bed[1], bed[2]))
            }
            _ => Ok(()),
        }
    }
}

/// Printers of one maker that print one size.
struct Model {
    maker: &'static str,
    /// Each as its maker writes it; the first names the bed in a reply.
    names: &'static [&'static str],
    bed: [f64; 3],
}

/// Each size is the maker's own figure for one nozzle, read on their pages in
/// December 2026. A printer whose maker states two sizes is left out: the user
/// is asked for theirs.
const MODELS: &[Model] = &[
    Model { maker: "Bambu", names: &["A1 mini"], bed: [180.0, 180.0, 180.0] },
    Model { maker: "Bambu", names: &["A1", "P1S", "P1P", "P1", "P2S", "X1C", "X1 Carbon", "X1E", "X1"], bed: [256.0, 256.0, 256.0] },
    Model { maker: "Bambu", names: &["H2S"], bed: [340.0, 320.0, 340.0] },
    Model { maker: "Bambu", names: &["H2D", "H2D Pro"], bed: [325.0, 320.0, 325.0] },
    Model { maker: "Bambu", names: &["H2C"], bed: [325.0, 320.0, 320.0] },
    Model { maker: "Prusa", names: &["MINI"], bed: [180.0, 180.0, 180.0] },
    Model { maker: "Prusa", names: &["MK3S", "i3 MK3S"], bed: [250.0, 210.0, 210.0] },
    Model { maker: "Prusa", names: &["MK4S"], bed: [250.0, 210.0, 220.0] },
    Model { maker: "Prusa", names: &["CORE One"], bed: [250.0, 220.0, 270.0] },
    Model { maker: "Prusa", names: &["CORE One L"], bed: [300.0, 300.0, 330.0] },
    Model { maker: "Prusa", names: &["XL"], bed: [360.0, 360.0, 360.0] },
    Model { maker: "Creality", names: &["Ender-3 V2", "Ender-3 V3", "Ender-3 V3 SE", "K1", "K1C"], bed: [220.0, 220.0, 250.0] },
    Model { maker: "Creality", names: &["Ender-3 V3 KE"], bed: [220.0, 220.0, 240.0] },
    Model { maker: "Creality", names: &["K1 Max", "K2 Pro"], bed: [300.0, 300.0, 300.0] },
    Model { maker: "Creality", names: &["K2"], bed: [260.0, 260.0, 260.0] },
    Model { maker: "Creality", names: &["K2 Plus"], bed: [350.0, 350.0, 350.0] },
    Model { maker: "Elegoo", names: &["Centauri Carbon", "Centauri Carbon 2"], bed: [256.0, 256.0, 256.0] },
    Model { maker: "Elegoo", names: &["Neptune 4", "Neptune 4 Pro"], bed: [225.0, 225.0, 265.0] },
    Model { maker: "Elegoo", names: &["Neptune 4 Plus"], bed: [320.0, 320.0, 385.0] },
    Model { maker: "Elegoo", names: &["Neptune 4 Max"], bed: [420.0, 420.0, 480.0] },
    Model { maker: "Anycubic", names: &["Kobra 3"], bed: [250.0, 250.0, 260.0] },
    Model { maker: "Anycubic", names: &["Kobra 3 Max"], bed: [420.0, 420.0, 500.0] },
    Model { maker: "Anycubic", names: &["Kobra S1"], bed: [250.0, 250.0, 250.0] },
    Model { maker: "Flashforge", names: &["Adventurer 5M", "Adventurer 5M Pro", "AD5X"], bed: [220.0, 220.0, 220.0] },
];

/// Words after a model's name that make it another machine, whose size is not this one's.
const ANOTHER_SIZE: [&str; 9] = ["mini", "max", "plus", "pro", "xl", "l", "large", "se", "ke"];

fn words(text: &str) -> Vec<String> {
    text.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect()
}

/// The bed of the printer `given` names, however it is written: "Bambu Lab
/// P1S", "a1 mini with AMS". The longest model wins, and a name that goes on
/// into another size, as "K1 Max" does from "K1", is not the shorter one's.
fn known(given: &str) -> Option<Bed> {
    let mut given = words(given);
    given.retain(|word| !matches!(word.as_str(), "my" | "the" | "a" | "an" | "lab" | "bambulab" | "research" | "original"));
    let mut best: Option<(usize, Bed)> = None;
    for model in MODELS {
        let rest: &[String] = given.strip_prefix(&[model.maker.to_lowercase()]).unwrap_or(&given);
        for name in model.names {
            let name_run: String = words(name).concat();
            let taken = (1..=rest.len()).find(|n| rest[..*n].concat() == name_run);
            let Some(taken) = taken else { continue };
            if rest.get(taken).is_some_and(|next| ANOTHER_SIZE.contains(&next.as_str())) {
                continue;
            }
            if best.as_ref().is_none_or(|(length, _)| name_run.len() > *length) {
                best = Some((name_run.len(), Bed::new(&format!("{} {}", model.maker, name), model.bed)));
            }
        }
    }
    best.map(|(_, bed)| bed)
}

/// A small, a usual and a large bed: what a part is told against when nobody
/// has said which printer it is for.
pub fn usual_beds() -> [Bed; 3] {
    [
        Bed::new("Bambu A1 mini", [180.0, 180.0, 180.0]),
        usual_bed(),
        Bed::new("Bambu H2D, one nozzle", [325.0, 320.0, 325.0]),
    ]
}

/// The size most people have.
pub fn usual_bed() -> Bed {
    Bed::new("Bambu A1 / P1 / X1 (256 mm)", [256.0, 256.0, 256.0])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bed(given: &str) -> Option<[f64; 3]> {
        Printer::Named(given.into()).bed().map(|b| [b.x, b.y, b.z])
    }

    #[test]
    fn a_printer_is_known_however_it_is_written() {
        for given in ["Bambu A1", "a1", "Bambu Lab P1S", "bambulab X1C", "Bambu A1 / P1 / X1 (256 mm)", "P2S", "A1 Combo", "my bambu p1s"] {
            assert_eq!(bed(given), Some([256.0; 3]), "{given}");
        }
        for given in ["Bambu A1 mini", "A1mini", "bambu lab a1-mini with AMS"] {
            assert_eq!(bed(given), Some([180.0; 3]), "{given}");
        }
        assert_eq!(bed("H2D"), Some([325.0, 320.0, 325.0]), "one nozzle's reach, not both together");
        assert_eq!(bed("Prusa MK4S"), Some([250.0, 210.0, 220.0]));
        assert_eq!(bed("Original Prusa MK4S"), Some([250.0, 210.0, 220.0]));
    }

    #[test]
    fn a_name_that_is_not_one_of_them_is_no_bed() {
        for given in ["Sidewinder X1", "Bambu", "", "generic FDM", "Prusa A1", "A1 Max", "Ender-3 V3 Plus", "Kobra S1 Max", "Voron 2.4"] {
            assert_eq!(bed(given), None, "{given}");
        }
    }

    #[test]
    fn the_users_own_size_wins_over_a_known_name() {
        let own = Printer::Stated(StatedPrinter { name: Some("Bambu P1S".into()), bed: [200.0, 200.0, 190.0] });
        assert_eq!(own.bed(), Some(Bed::new("Bambu P1S", [200.0, 200.0, 190.0])));
        let unnamed = Printer::Stated(StatedPrinter { name: None, bed: [300.0, 300.0, 280.0] });
        assert_eq!(unnamed.given(), "300 × 300 × 280 mm");
        assert!(Printer::Stated(StatedPrinter { name: None, bed: [300.0, 0.0, 280.0] }).validate().unwrap_err().contains("each side above zero"));
    }

    #[test]
    fn every_model_is_found_by_its_own_name() {
        for model in MODELS {
            for name in model.names {
                let full = format!("{} {name}", model.maker);
                assert_eq!(bed(&full), Some(model.bed), "{full}");
            }
        }
    }
}
