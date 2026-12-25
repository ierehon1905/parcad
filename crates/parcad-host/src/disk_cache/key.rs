//! What an entry is found by: every input that decides what is in it.

use sha2::{Digest, Sha256};
use std::sync::Mutex;

const FORMAT_TAG: &str = "parcad-build-cache/v2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DeflectionKey {
    Showing(u64),
    Overview,
}

impl DeflectionKey {
    pub fn for_save(deflection_mm: f64, shown: f64) -> Self {
        if deflection_mm <= shown {
            Self::Showing(shown.to_bits())
        } else {
            Self::Overview
        }
    }

    fn write_to(&self, hasher: &mut Sha256) {
        match self {
            Self::Showing(bits) => {
                hasher.update(b"showing:");
                hasher.update(bits.to_le_bytes());
            }
            Self::Overview => hasher.update(b"overview"),
        }
    }
}

/// The two programs an entry came out of. `protocol::BuildId` is not enough: it
/// leaves out OpenCASCADE and its wrapper, which a user may rebuild
/// (NOTICE.md), and the crates that judge a build, so a fixed fillet or a
/// changed verdict would go on being answered from before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct MadeBy {
    /// Every source this host judges a build with, by `build.rs`.
    pub host: String,
    /// The kernel worker's file, by its contents.
    pub worker: String,
}

impl MadeBy {
    /// `None` where the worker's file cannot be read: what cannot be told apart is not kept.
    pub fn this_host() -> Option<MadeBy> {
        let worker = worker_digest();
        // Tests of the files themselves run where no worker is built.
        #[cfg(test)]
        let worker = worker.or_else(|| Some("none built".into()));
        Some(MadeBy { host: env!("PARCAD_JUDGED_WITH").into(), worker: worker? })
    }
}

/// Read once for as long as the file stands: digesting some 40 MB is not free.
fn worker_digest() -> Option<String> {
    static LAST: Mutex<Option<(parcad_occt::WorkerFile, String)>> = Mutex::new(None);
    let file = parcad_occt::worker_file().ok()?;
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, digest)) = last.as_ref().filter(|(of, _)| *of == file) {
        return Some(digest.clone());
    }
    let digest = hex(&Sha256::digest(std::fs::read(&file.path).ok()?));
    *last = Some((file, digest.clone()));
    Some(digest)
}

pub(super) fn cache_hash(made_by: &MadeBy, service_key: &str, deflection: DeflectionKey) -> String {
    let mut hasher = Sha256::new();
    for part in [FORMAT_TAG, &made_by.host, &made_by.worker] {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    deflection.write_to(&mut hasher);
    hasher.update([0]);
    hasher.update(service_key.as_bytes());
    hex(&hasher.finalize())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
