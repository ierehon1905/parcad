//! What a run of a script read besides its own source: other saved parts, fonts, files of its project.

use super::Meter;

/// A part's name and what [`crate::projects::read`] gave for it.
pub(super) type PartRead = (String, Result<String, String>);

/// A font's part and file, and what [`crate::fonts::digest`] gave for it.
pub(super) type FontRead = ((String, String), Result<String, String>);

/// A project and one of its files, and what [`crate::projects::read_file`] gave for it.
pub(super) type FileRead = ((String, String), Result<String, String>);

pub(super) fn read_part(name: &str) -> Result<String, String> {
    crate::projects::read(name).map_err(|e| format!("importPart({name:?}): {e}"))
}

/// What a run read besides its source, each with what reading it gave.
pub(super) struct Reads {
    pub(super) parts: Vec<PartRead>,
    pub(super) fonts: Vec<FontRead>,
    pub(super) files: Vec<FileRead>,
}

impl Reads {
    pub(super) fn still_read_the_same(&self) -> bool {
        self.parts.iter().all(|(name, read)| read_part(name) == *read)
            && self.fonts.iter().all(|((part, file), read)| crate::fonts::digest(part, file) == *read)
            && self.files.iter().all(|((part, file), read)| crate::projects::read_file(part, file) == *read)
    }
}

/// The saved parts a script imported and the font files it read: what of the part is not in its own files.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct LeansOn {
    pub parts: Vec<String>,
    pub fonts: Vec<String>,
}

impl LeansOn {
    pub(super) fn of(meter: &Meter) -> LeansOn {
        let mut parts: Vec<String> =
            meter.parts.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|(name, _)| name.clone()).collect();
        let mut fonts: Vec<String> =
            meter.fonts.lock().unwrap_or_else(|e| e.into_inner()).iter().map(|((_, file), _)| file.clone()).collect();
        for read in [&mut parts, &mut fonts] {
            read.sort();
            read.dedup();
        }
        LeansOn { parts, fonts }
    }
}
