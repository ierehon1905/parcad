//! A part's own font: the file `text(…, { font })` names, read in Rust into the
//! glyph table the DSL lays out (`parcad_font`). The sandbox's `readFont` and
//! the window's `/api/font` — ParCAD web's too — both read through here, so a
//! part builds the same letters wherever it runs.

use crate::projects;
use std::sync::{LazyLock, Mutex};

/// A font larger than this is refused rather than read: a whole CJK family is
/// about half of it, and a part needs only the characters it draws.
const FONT_BYTES_MAX: u64 = 50 * 1024 * 1024;

/// Measured glyphs by font, keyed by the font's bytes: a second read of the
/// same file — the next keystroke's build — measures nothing again.
static CACHE: LazyLock<Mutex<parcad_font::Cache>> = LazyLock::new(|| Mutex::new(parcad_font::Cache::default()));

/// One font read for a part.
pub struct Read {
    pub table: parcad_font::Table,
    /// What measuring the glyphs cost, the same on every read; the sandbox charges it.
    pub work: u64,
    /// The file's SHA-256, so a cached build is reused only while the file reads the same.
    pub digest: String,
}

fn bytes(part: &str, file: &str) -> Result<Vec<u8>, String> {
    let path = projects::font_path(part, file)?;
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if size > FONT_BYTES_MAX {
        return Err(format!(
            "text's font {file:?} is {} MB, past the {} MB a font may be; subset it to the characters the part draws \
             (pyftsubset {file} --text=\"…\")",
            size / 1024 / 1024,
            FONT_BYTES_MAX / 1024 / 1024
        ));
    }
    std::fs::read(&path).map_err(|e| format!("text's font {file:?} could not be read ({e})"))
}

/// The table of `characters` in the font `file` beside `part`'s script.
pub fn read(part: &str, file: &str, characters: &str) -> Result<Read, String> {
    let bytes = bytes(part, file)?;
    let digest = parcad_font::digest(&bytes);
    let (table, work) = CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .table(&digest, &bytes, characters)
        .map_err(|e| format!("text's font {file:?} {e}"))?;
    Ok(Read { table, work, digest })
}

/// What reading `file` beside `part` gives now: its digest, or why it cannot be read.
pub fn digest(part: &str, file: &str) -> Result<String, String> {
    bytes(part, file).map(|bytes| parcad_font::digest(&bytes))
}
