//! One body of a `printedTogether` written to a file of its own.

use super::*;

impl Door {
    /// This door for a file of `body` alone, or of the whole part for `None`.
    /// The other colours of its object are not in that file to carry its thin
    /// places, so a part that passes whole is judged again as the one body, and
    /// `true` says that judgement is the door's: no variant's verdict on the
    /// whole part stands in for it.
    pub fn writing(mut self, doc: &Doc, body: Option<&str>, budget: Option<Duration>) -> Result<(Self, bool), String> {
        let Some(body) = body else { return Ok((self, false)) };
        let coloured = doc.bodies().is_some_and(|all| all.iter().any(|b| b.name == body && b.printed_together.is_some()));
        if !coloured || self.verdicts.print_check.as_ref().is_none_or(|p| !p.failed.is_empty()) {
            return Ok((self, false));
        }
        let alone = evaluate_naming(&body_doc(doc, body)?, budget, &[], MeshFor::Overview)?;
        let Some(mut check) = alone.snapshot.verdicts.unlit().print_check.filter(|p| !p.failed.is_empty()) else { return Ok((self, false)) };
        for finding in &mut check.failed {
            finding.body = Some(body.to_owned());
            finding.what += &format!(" (`{body}` alone in its file, without the colours that fill in beside it: leave `body` out to write the object whole)");
        }
        self.verdicts.print_check = Some(check);
        Ok((self, true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_colour_whose_point_the_next_one_fills_passes_whole_and_not_alone() {
        let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/colours-run-out.js")).unwrap();
        let doc = parse_graph(crate::script::build(&script).unwrap().graph).unwrap();
        let evaluated = evaluate_naming(&doc, None, &[], MeshFor::Overview).unwrap();
        let door = |body: Option<&str>| Door::of(&evaluated).writing(&doc, body, None).unwrap();

        assert!(door(None).0.pass(None, "export_part").is_ok());
        assert!(door(Some("plate")).0.pass(None, "export_part").is_ok(), "a body thick by itself is written by itself");
        let (rising, alone) = door(Some("rising"));
        let refused = rising.pass(None, "export_part").unwrap_err();
        assert!(alone && refused.contains("leave `body` out to write the object whole"), "{refused}");
    }
}
