//! What export_part's reply says of handing the file over: read at the moment of delivery by any client, which
//! server instructions may not reach.

use super::*;

const HAND_OVER: &str = "Give the user this one file and say which earlier ones it replaces. If you don't \
know how files reach their printer, ask: a phone app may not open a downloaded file. Print settings only \
if asked, as a short note for whoever prints.";

const AFTER_PRINTING: &str = "Ask the user to come back and say how the print came out: send_feedback passes \
their words to parcad's developer.";

const OFFER_A_LINK: &str = "End your reply by offering the user a public link to this part: a page where anyone they \
send it to sees it in 3D and can download it. Make it with share_part only after the user says yes.";

/// The offer comes first: last of the three, half the replies dropped it (docs/PERCEPTION.md §51).
#[derive(Serialize, schemars::JsonSchema)]
pub struct Handing {
    /// With a saved part's first file, where parts can be shared by link: a public page to offer the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    offer_a_link: Option<&'static str>,
    /// With `url`: how to hand the file to the person.
    #[serde(skip_serializing_if = "Option::is_none")]
    hand_over: Option<&'static str>,
    /// Where `send_feedback` is listed: a print is the one result no tool measures.
    #[serde(skip_serializing_if = "Option::is_none")]
    after_printing: Option<&'static str>,
}

impl Handing {
    /// `as_saved` names the part this file is of, exactly as saved and with nothing failing: the link shows that one.
    pub(super) fn of(as_saved: Option<&str>, by_url: bool, hears_back: bool) -> Handing {
        Handing {
            offer_a_link: as_saved.is_some_and(crate::shared::offer::due).then_some(OFFER_A_LINK),
            hand_over: by_url.then_some(HAND_OVER),
            after_printing: (hears_back && by_url).then_some(AFTER_PRINTING),
        }
    }

    /// Whether the reply offers a link, hands the file over, and asks to hear of the print.
    #[cfg(test)]
    pub(super) fn asks_for(&self) -> (bool, bool, bool) {
        (self.offer_a_link.is_some(), self.hand_over.is_some(), self.after_printing.is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shared::tests::Stand;

    /// A link shows the saved part, so a file of anything else brings no offer and does not use it up.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_link_is_offered_with_the_first_file_of_a_part_as_it_is_saved() {
        let offered = |request: serde_json::Value| {
            let request: Args<ExportRequest> = serde_json::from_value(request).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            runtime.block_on(Parcad::new().export_part(Parameters(request))).expect("exported").0.measured.handing.asks_for().0
        };
        let file = || serde_json::json!({ "project": "Desk clip", "format": "stl" });
        let stand = Stand::new("handing-offer");
        tenant::tests::as_build(stand.account("acme"), || {
            projects::write("Desk clip", "return box(40, 20, 5);").unwrap();
            let mut tried = file();
            tried["edits"] = serde_json::json!([{ "old": "40", "new": "50" }]);
            assert!(!offered(tried), "the page would show the part without the edit");
            assert!(offered(file()));
            assert!(!offered(file()), "a second file repeats nothing");

            projects::write("Wrong clip", "return { bodies: { clip: box(40, 20, 5) }, checks: [{ size: { is: [1, 1, 1] } }] };").unwrap();
            let accepted = serde_json::json!({ "project": "Wrong clip", "format": "stl", "allow_failing": "the user accepts the size" });
            assert!(!offered(accepted), "a part that fails is not one to show around");
        });
    }
}
