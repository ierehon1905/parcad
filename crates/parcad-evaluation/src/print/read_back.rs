//! The fixed words of a print check, read back from a build kept on disk. Each
//! is one of ours or the file is refused: a verdict is never a stranger's text.

use super::{ANGLE_FROM_BRIEF, ANGLE_FROM_DEFAULT, PRINT_CHECK_NOTE};
use serde::{Deserialize, Deserializer};

pub(super) fn print_verdict<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        "passed" => Ok("passed"),
        "flagged" => Ok("flagged"),
        "failed" => Ok("failed"),
        other => Err(serde::de::Error::custom(format!("unknown print check verdict {other:?}"))),
    }
}

pub(super) fn angle_from<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        ANGLE_FROM_BRIEF => Ok(ANGLE_FROM_BRIEF),
        ANGLE_FROM_DEFAULT => Ok(ANGLE_FROM_DEFAULT),
        other => Err(serde::de::Error::custom(format!("unknown overhang_deg_from {other:?}"))),
    }
}

pub(super) fn print_note<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        PRINT_CHECK_NOTE => Ok(PRINT_CHECK_NOTE),
        "" => Ok(""),
        other => Err(serde::de::Error::custom(format!("unknown print check note {other:?}"))),
    }
}

pub(super) fn finding_kind<'de, D: Deserializer<'de>>(d: D) -> Result<&'static str, D::Error> {
    match String::deserialize(d)?.as_str() {
        "pieces" => Ok("pieces"),
        "floating" => Ok("floating"),
        "bed" => Ok("bed"),
        "on_edge" => Ok("on_edge"),
        "thin" => Ok("thin"),
        "collision" => Ok("collision"),
        "overhang" => Ok("overhang"),
        "trick" => Ok("trick"),
        other => Err(serde::de::Error::custom(format!("unknown print finding kind {other:?}"))),
    }
}

pub(super) fn thin_kind<'de, D: Deserializer<'de>>(d: D) -> Result<Option<&'static str>, D::Error> {
    match Option::<String>::deserialize(d)?.as_deref() {
        None => Ok(None),
        Some("feather") => Ok(Some("feather")),
        Some("wall") => Ok(Some("wall")),
        Some("edge") => Ok(Some("edge")),
        Some("corner") => Ok(Some("corner")),
        Some("colour") => Ok(Some("colour")),
        Some("thread") => Ok(Some("thread")),
        Some(other) => Err(serde::de::Error::custom(format!("unknown thin_kind {other:?}"))),
    }
}
