//! What the print check says of a piece the bed does not take, of one its
//! script leaves on an edge, and of an overhang for a user who prints with supports.

use super::*;
use crate::print_layout::{written, LaidPiece, OnEdge, PrintLayout};

/// Ways up offered for a piece, and pieces offered them by name.
const WAYS: usize = 2;
const PIECES_OFFERED: usize = 6;

/// Before everything else flagged: a piece the bed does not take is not
/// printed at all, and one on an edge falls over or lies on a side nobody chose.
pub(super) fn on_the_bed(layout: Option<&PrintLayout>) -> impl Iterator<Item = PrintFinding> + '_ {
    layout.into_iter().flat_map(|laid| {
        let edges = [true, false].into_iter().filter_map(|given| PrintFinding::on_edge(&laid.pieces, given));
        laid.pieces.iter().filter_map(|piece| PrintFinding::off_the_bed(piece, &laid.bed)).chain(edges)
    })
}

/// Whether what hangs of this body says nothing yet: it waits for its way up.
pub(super) fn waits_for_a_way_up(layout: Option<&PrintLayout>, body: &str) -> bool {
    let its = |piece: &&LaidPiece| piece.bodies.is_empty() || piece.bodies.iter().any(|b| b == body);
    layout.and_then(|laid| laid.pieces.iter().find(its)).and_then(|piece| piece.on_edge.as_ref()).is_some_and(|edge| edge.given.is_none())
}

/// What a user who prints with supports is told in place of the flag.
pub(super) fn held_up(bodies: &[BodyPrint], layout: Option<&PrintLayout>) -> Option<String> {
    let hanging: Vec<String> = bodies
        .iter()
        .filter(|b| b.unsupported_mm2 > 0.0 && !waits_for_a_way_up(layout, &b.body))
        .map(|b| {
            let plastic = b.support_mm3.map(|v| format!(", a support prism of {:.1} cm³", v / 1000.0)).unwrap_or_default();
            format!("`{}` has {} mm² facing down{plastic}", b.body, b.unsupported_mm2)
        })
        .collect();
    (!hanging.is_empty()).then(|| format!("{}. The user prints with supports, so keep the shape and tell them how much", hanging.join("; ")))
}

impl PrintFinding {
    /// Every piece with nothing flat on the bed, `given` a way up or with
    /// none: one flag, since one answer settles them all.
    fn on_edge(pieces: &[LaidPiece], given: bool) -> Option<Self> {
        let standing: Vec<(&LaidPiece, &OnEdge)> =
            pieces.iter().filter_map(|piece| Some((piece, piece.on_edge.as_ref()?))).filter(|(_, edge)| edge.given.is_some() == given).collect();
        let (first, _) = *standing.first()?;
        let one_solid = first.bodies.is_empty();
        // Alike pieces have the same ways up, and are read as one line.
        let mut offers: Vec<(Vec<String>, String)> = Vec::new();
        for (piece, edge) in &standing {
            let ways: Vec<String> = edge
                .ways
                .iter()
                .take(WAYS)
                .map(|way| format!("{} rests it on {} mm², {} mm tall", way.call(), round_tenth(way.area_mm2), round_tenth(way.tall_mm)))
                .collect();
            let ways = ways.join("; or ");
            match offers.iter_mut().find(|(_, other)| *other == ways) {
                Some((names, _)) => names.push(format!("`{}`", piece.name)),
                None => offers.push((vec![format!("`{}`", piece.name)], ways)),
            }
        }
        let more = offers.len().saturating_sub(PIECES_OFFERED);
        let listed: Vec<String> = offers.iter().take(PIECES_OFFERED).map(|(names, ways)| format!("{}: {ways}", names.join(", "))).collect();
        let offered = format!("{}{}", listed.join(". "), if more > 0 { format!(". {more} more are named once these are given") } else { String::new() });
        let named = |of: &dyn Fn(&LaidPiece, &OnEdge) -> String| standing.iter().map(|(piece, edge)| of(piece, edge)).collect::<Vec<_>>().join(", ");
        let nothing_flat = "on an edge or a point, with nothing flat on the bed";
        let (what, fix) = if given {
            let given = named(&|piece, edge| format!("`{}` {}", piece.name, edge.given.map(|up| format!(".printedUp({})", written(up))).unwrap_or_default()));
            (
                format!("the way up given leaves {given} {nothing_flat}"),
                format!("give the direction square to a flat face. {offered}. If it is meant to print on that edge, it needs supports: `brief: {{ supports: true }}`, on the user's word"),
            )
        } else {
            let names = if one_solid { "the part".to_owned() } else { named(&|piece, _| format!("`{}`", piece.name)) };
            let (has, stands, lies) = if standing.len() == 1 { ("has", "it stands", "it lies") } else { ("have", "each stands", "each lies") };
            let left: Vec<String> = standing.iter().filter(|(_, edge)| edge.laid.is_none()).map(|(piece, _)| format!("`{}`", piece.name)).collect();
            let so = match left.len() {
                0 => format!("so {lies} on its largest flat side until the script says which"),
                n if n == standing.len() => "and is left so: no flat side of it goes on the bed".to_owned(),
                _ => format!("so {lies} on its largest flat side until the script says which, and {} is left as drawn: no flat side of it goes on the bed", left.join(", ")),
            };
            let call = if one_solid { "return the part as a body with its way up, `return { part: shape.printedUp(...) }`" } else { "add its way up to each body" };
            (
                format!("{names} {has} no .printedUp(): as drawn {stands} {nothing_flat}, {so}"),
                format!(
                    "{call}, build again, and tell the user which side is down. {offered}. \
                     The side on the bed prints smooth and supports mark the one over it, so put the side people see on the bed. \
                     What hangs is measured once it has a way up. To print it as drawn, on supports and on the user's word: .printedUp(\"+z\") and `brief: {{ supports: true }}`"
                ),
            )
        };
        Some(Self {
            kind: "on_edge",
            what,
            fix,
            body: first.bodies.first().cloned(),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: Vec::new(),
        })
    }

    /// A piece bigger than the bed it is stood on.
    pub(super) fn off_the_bed(piece: &LaidPiece, bed: &crate::print_layout::LaidBed) -> Option<Self> {
        let over = piece.over_by.as_ref()?;
        let whose = match bed.stated {
            true => format!("the user's {} bed", bed.name),
            false => format!("the usual {} × {} mm bed", bed.x, bed.y),
        };
        let how = match piece.cut.as_deref() {
            Some(cut) if cut.contains("seam:") => format!(
                "{cut}, and return each side as a body: the cut is a jigsaw edge, both sides print flat and drop into each other, so draw no peg or tab. \
                 A seam of the user's own is seam: [[out, across], ...] (read_docs dsl, splitAt)"
            ),
            Some(cut) => format!("{cut}, and return each side as a body with a joint you draw between them"),
            None => "make it smaller, or cut it into bodies that fit".to_owned(),
        };
        let ask = if bed.stated { "" } else { "; ask which printer it is for: `brief: { printer }` judges it on that one, by name or as { bed: [x, y, z] }" };
        Some(Self {
            kind: "bed",
            what: format!("`{}` does not go on {whose}: {over}", piece.name),
            fix: format!("{how}{ask}"),
            body: piece.bodies.first().cloned(),
            thickness_mm: None,
            thin_kind: None,
            removed_mm3: None,
            unsupported_mm2: None,
            at: None,
            opposite: None,
            between: None,
            pieces: Vec::new(),
            faces: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{snapshot, sweep_of};
    use super::*;

    #[test]
    fn a_piece_off_the_bed_is_the_first_thing_flagged_and_says_where_to_cut() {
        use crate::print_layout::{LaidBed, LaidPiece, PrintLayout};
        let mut long = snapshot();
        long.print_layout = Some(PrintLayout {
            bed: LaidBed { name: "Bambu A1 mini".into(), x: 180.0, y: 180.0, z: 180.0, stated: true },
            beds: vec![[0.0; 3]],
            pieces: vec![LaidPiece {
                name: "rail".into(),
                bodies: vec!["rail".into()],
                size: [300.0, 20.0, 10.0],
                pose: [0.0; 16],
                over_by: Some("300.0 mm long against 180".into()),
                cut: Some("cut it into 2 of 150 mm: shape.splitAt(0, { up: \"x\" })".into()),
                turned: false,
                on_edge: None,
            }],
        });
        let check = judge(&long, OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        let f = &check.flagged[0];
        assert_eq!((check.verdict, f.kind, f.body.as_deref()), ("flagged", "bed", Some("rail")));
        assert_eq!(f.what, "`rail` does not go on the user's Bambu A1 mini bed: 300.0 mm long against 180");
        assert_eq!(f.fix, "cut it into 2 of 150 mm: shape.splitAt(0, { up: \"x\" }), and return each side as a body with a joint you draw between them");

        long.print_layout.as_mut().unwrap().pieces[0].cut = Some("cut it into 2 of 150 mm that lock: shape.splitAt(0, { up: \"x\", seam: \"puzzle\" })".into());
        let check = judge(&long, OverhangAngle::DEFAULT, &[], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        assert!(check.flagged[0].fix.contains("seam: \"puzzle\" }), and return each side as a body: the cut is a jigsaw edge"), "{}", check.flagged[0].fix);
        assert!(!check.flagged[0].fix.contains("a joint you draw"));
    }

    #[test]
    fn pieces_on_an_edge_are_one_flag_that_offers_each_its_ways_up_and_silences_their_overhang() {
        use crate::print_layout::{LaidBed, Way};
        let way = |up: [f64; 3], area_mm2: f64| Way { up, area_mm2, tall_mm: 12.84 };
        let laid = |name: &str, given: Option<[f64; 3]>, ways: Vec<Way>| LaidPiece {
            name: name.into(),
            bodies: vec![name.into()],
            size: [10.0; 3],
            pose: [0.0; 16],
            over_by: None,
            cut: None,
            turned: false,
            on_edge: (!ways.is_empty()).then(|| OnEdge { given, laid: ways.first().copied().filter(|_| given.is_none()), ways }),
        };
        let face_down = way([0.0, 0.20791, -0.97815], 799.4);
        let keys = || vec![face_down, way([1.0, 0.0, 0.0], 106.0), way([-1.0, 0.0, 0.0], 90.0)];
        let mut part = snapshot();
        part.collisions.clear();
        part.print_layout = Some(PrintLayout {
            bed: LaidBed { name: "usual".into(), x: 256.0, y: 256.0, z: 256.0, stated: false },
            beds: vec![[0.0; 3]],
            pieces: vec![laid("base", None, Vec::new()), laid("dial", None, vec![way([0.0, 0.0, 1.0], 1987.9)]), laid("key0", None, keys()), laid("key1", None, keys())],
        });
        let hangs = |body: &str| Overhang { body: Some(body.into()), unsupported_mm2: 400.0, ..super::super::tests::as_drawn() };
        let judged = |part: &EvaluationSnapshot| judge(part, OverhangAngle::DEFAULT, &[hangs("dial")], &[], &mut sweep_of(Vec::new())).unwrap().unwrap();
        let check = judged(&part);
        assert_eq!((check.verdict, check.flagged.len(), check.flagged[0].kind), ("flagged", 1, "on_edge"), "{:?}", check.flagged);
        let f = &check.flagged[0];
        assert_eq!(f.what, "`dial`, `key0`, `key1` have no .printedUp(): as drawn each stands on an edge or a point, with nothing flat on the bed, so each lies on its largest flat side until the script says which");
        assert!(f.fix.contains("`dial`: .printedUp(\"+z\") rests it on 1987.9 mm², 12.8 mm tall. `key0`, `key1`: .printedUp([0, 0.20791, -0.97815]) rests it on 799.4 mm², 12.8 mm tall; or .printedUp(\"+x\")"), "{}", f.fix);
        assert!(!f.fix.contains("\"-x\""), "two ways are enough: {}", f.fix);
        // On supports too: what hangs of the dial as drawn is not what will.
        let on_supports = |hanging: &str| judge(&part, OverhangAngle { supports: true, ..OverhangAngle::DEFAULT }, &[hangs(hanging)], &[], &mut sweep_of(Vec::new())).unwrap().unwrap().supports;
        assert_eq!(on_supports("dial"), None);
        assert!(on_supports("base").unwrap().starts_with("`base` has 400 mm² facing down"));

        for piece in &mut part.print_layout.as_mut().unwrap().pieces[2..] {
            piece.on_edge.as_mut().unwrap().given = Some([0.0, 0.208, -0.978]);
        }
        let check = judged(&part);
        assert_eq!(check.flagged.iter().map(|f| f.kind).collect::<Vec<_>>(), ["on_edge", "on_edge"]);
        assert_eq!(check.flagged[0].what, "the way up given leaves `key0` .printedUp([0, 0.208, -0.978]), `key1` .printedUp([0, 0.208, -0.978]) on an edge or a point, with nothing flat on the bed");
    }
}
