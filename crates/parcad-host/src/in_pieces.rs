//! What is too long for one reply to the chat viewer, sent in several: the
//! first carries its own piece and says how many there are, and the page asks
//! for the rest by the name the whole goes under, a hash of its bytes.

use crate::service;
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// The most of a reply one piece may be. Claude's app drops a reply over 4 MiB,
/// and the page is told only that the call failed.
pub(crate) const PIECE_BYTES: usize = 3 * 1024 * 1024;
/// The most pieces a page is asked to fetch.
pub(crate) const MOST_PIECES: usize = 5;
/// How many wholes are kept for the pieces still to be asked for; one crowded out is made again from its first.
const KEPT: usize = 3;

static WHOLES: Mutex<VecDeque<(String, Arc<str>)>> = Mutex::new(VecDeque::new());

/// Which piece the page wants.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Asked {
    of: String,
    at: usize,
}

/// What the page needs to ask for the pieces after the first.
#[derive(Debug, PartialEq, serde::Serialize)]
pub(crate) struct Rest {
    of: String,
    pieces: usize,
}

fn piece_at(whole: &str, at: usize) -> Option<&str> {
    let from = at.checked_mul(PIECE_BYTES).filter(|from| *from < whole.len())?;
    whole.get(from..whole.len().min(from + PIECE_BYTES))
}

/// The first piece of `whole`, which is ASCII, and how to ask for the others where there are any.
pub(crate) fn first(whole: String) -> (String, Option<Rest>) {
    let pieces = whole.len().div_ceil(PIECE_BYTES);
    if pieces <= 1 {
        return (whole, None);
    }
    let of = service::script_sha256(&whole);
    let piece = whole[..PIECE_BYTES].to_string();
    let mut wholes = WHOLES.lock().unwrap_or_else(|e| e.into_inner());
    wholes.retain(|(name, _)| *name != of);
    wholes.push_back((of.clone(), whole.into()));
    if wholes.len() > KEPT {
        wholes.pop_front();
    }
    (piece, Some(Rest { of, pieces }))
}

/// The piece `asked` for, of a whole whose first was sent before.
pub(crate) fn later(asked: &Asked) -> Result<serde_json::Value, String> {
    let whole = WHOLES.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(name, _)| *name == asked.of).map(|(_, whole)| whole.clone());
    let piece = whole.as_deref().and_then(|whole| piece_at(whole, asked.at));
    piece.map(|piece| serde_json::json!({ "piece": piece })).ok_or_else(|| "the rest of it is no longer kept here; ask for it again from the start".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_make_the_whole_again() {
        let whole: String = (0..2 * PIECE_BYTES + 7).map(|i| char::from(b'a' + (i % 23) as u8)).collect();
        let (mut joined, rest) = first(whole.clone());
        let rest = rest.expect("two pieces and a bit are three");
        assert_eq!(rest.pieces, 3);
        for at in 1..rest.pieces {
            let reply = later(&Asked { of: rest.of.clone(), at }).unwrap();
            joined.push_str(reply["piece"].as_str().unwrap());
        }
        assert!(joined == whole);
        assert!(later(&Asked { of: rest.of, at: 3 }).is_err());
        assert!(later(&Asked { of: "unknown".into(), at: 1 }).is_err());
    }

    #[test]
    fn what_fits_one_reply_is_one_piece() {
        assert_eq!(first("short".into()), ("short".into(), None));
    }
}
