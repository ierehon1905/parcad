//! What the print check says of a piece the bed does not take, and of an
//! overhang for a user who prints with supports.

use super::*;

/// What a user who prints with supports is told in place of the flag.
pub(super) fn held_up(bodies: &[BodyPrint]) -> Option<String> {
    let hanging: Vec<String> = bodies
        .iter()
        .filter(|b| b.unsupported_mm2 > 0.0)
        .map(|b| {
            let plastic = b.support_mm3.map(|v| format!(", a support prism of {:.1} cm³", v / 1000.0)).unwrap_or_default();
            format!("`{}` has {} mm² facing down{plastic}", b.body, b.unsupported_mm2)
        })
        .collect();
    (!hanging.is_empty()).then(|| format!("{}. The user prints with supports, so keep the shape and tell them how much", hanging.join("; ")))
}

impl PrintFinding {
    /// A piece bigger than the bed it is stood on.
    pub(super) fn off_the_bed(piece: &crate::print_layout::LaidPiece, bed: &crate::print_layout::LaidBed) -> Option<Self> {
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
}
