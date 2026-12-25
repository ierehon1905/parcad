//! One build as a file: how it is written, read back and evicted.

use super::{CachedBuild, LoadedBuild};
use parcad_evaluation::checks::ChecksReport;
use parcad_evaluation::{MeshMeasures, PrintCheck};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

const MAGIC: [u8; 4] = *b"PCBC";
const FORMAT_VERSION: u32 = 1;
const ZSTD_LEVEL: i32 = 3;
const EXTENSION: &str = ".pcbc.zst";
const TMP_PREFIX: &str = ".tmp-";
/// A file still unfinished after this long was left by a process that ended while writing it.
const ABANDONED_AFTER: Duration = Duration::from_secs(3600);

/// Upper bounds on header counts, so a corrupted file cannot ask for all of memory.
const MAX_JSON_BYTES: usize = 128 * 1024 * 1024;
const MAX_ARRAY_ELEMS: usize = 128 * 1024 * 1024;

pub(super) static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) fn entry_path(dir: &Path, hash: &str) -> PathBuf {
    dir.join(format!("{hash}{EXTENSION}"))
}

/// Three-state wrapper so `Some(None)` (judged, no print check, e.g. a surface)
/// survives JSON round-tripping distinctly from `None` (not yet judged).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "state", content = "value", rename_all = "snake_case")]
enum CachedPrintCheck {
    Unjudged,
    None,
    Some(PrintCheck),
}

impl From<&Option<Option<PrintCheck>>> for CachedPrintCheck {
    fn from(value: &Option<Option<PrintCheck>>) -> Self {
        match value {
            None => Self::Unjudged,
            Some(None) => Self::None,
            Some(Some(pc)) => Self::Some(pc.clone()),
        }
    }
}

impl From<CachedPrintCheck> for Option<Option<PrintCheck>> {
    fn from(value: CachedPrintCheck) -> Self {
        match value {
            CachedPrintCheck::Unjudged => None,
            CachedPrintCheck::None => Some(None),
            CachedPrintCheck::Some(pc) => Some(Some(pc)),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CachedMeta {
    success: parcad_occt::Success,
    wall_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    measures: Option<MeshMeasures>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    checks: Option<ChecksReport>,
    #[serde(default = "unjudged")]
    print_check: CachedPrintCheck,
}

fn unjudged() -> CachedPrintCheck {
    CachedPrintCheck::Unjudged
}

pub(super) fn write_entry(
    dir: &Path,
    hash: &str,
    build: &CachedBuild,
    max_bytes: u64,
    max_files: usize,
) -> io::Result<()> {
    fs::create_dir_all(dir)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp_path = dir.join(format!("{TMP_PREFIX}{}-{seq}", std::process::id()));
    let final_path = entry_path(dir, hash);

    let write_result = (|| -> io::Result<()> {
        let file = File::create(&tmp_path)?;
        let mut encoder = zstd::stream::Encoder::new(BufWriter::new(file), ZSTD_LEVEL)?;
        encode_build(&mut encoder, build)?;
        let mut inner = encoder.finish()?;
        inner.flush()?;
        Ok(())
    })();

    if let Err(err) = write_result {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    if let Err(err) = fs::rename(&tmp_path, &final_path) {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    evict_if_needed(dir, &final_path, max_bytes, max_files);
    Ok(())
}

fn encode_build<W: Write>(writer: &mut W, build: &CachedBuild) -> io::Result<()> {
    let meta = CachedMeta {
        success: build.success.without_mesh_arrays(),
        wall_ms: build.wall_ms,
        measures: build.measures.as_deref().cloned(),
        checks: build.checks.clone(),
        print_check: CachedPrintCheck::from(&build.print_check),
    };
    let json = serde_json::to_vec(&meta)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    let json_len = u32::try_from(json.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "json exceeds u32"))?;
    let pos_len = u32::try_from(build.success.positions.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "positions exceeds u32"))?;
    let norm_len = u32::try_from(build.success.normals.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "normals exceeds u32"))?;
    let idx_len = u32::try_from(build.success.indices.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "indices exceeds u32"))?;

    let mut header = [0u8; 24];
    header[0..4].copy_from_slice(&MAGIC);
    header[4..8].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
    header[8..12].copy_from_slice(&json_len.to_le_bytes());
    header[12..16].copy_from_slice(&pos_len.to_le_bytes());
    header[16..20].copy_from_slice(&norm_len.to_le_bytes());
    header[20..24].copy_from_slice(&idx_len.to_le_bytes());

    writer.write_all(&header)?;
    writer.write_all(&json)?;
    write_f32_le(writer, &build.success.positions)?;
    write_f32_le(writer, &build.success.normals)?;
    write_u32_le(writer, &build.success.indices)?;
    Ok(())
}

fn write_f32_le<W: Write>(writer: &mut W, values: &[f32]) -> io::Result<()> {
    let mut buf = [0u8; 8192];
    for chunk in values.chunks(buf.len() / 4) {
        let byte_len = chunk.len() * 4;
        for (slot, v) in buf[..byte_len].chunks_exact_mut(4).zip(chunk) {
            slot.copy_from_slice(&v.to_le_bytes());
        }
        writer.write_all(&buf[..byte_len])?;
    }
    Ok(())
}

fn write_u32_le<W: Write>(writer: &mut W, values: &[u32]) -> io::Result<()> {
    let mut buf = [0u8; 8192];
    for chunk in values.chunks(buf.len() / 4) {
        let byte_len = chunk.len() * 4;
        for (slot, v) in buf[..byte_len].chunks_exact_mut(4).zip(chunk) {
            slot.copy_from_slice(&v.to_le_bytes());
        }
        writer.write_all(&buf[..byte_len])?;
    }
    Ok(())
}

pub(super) fn read_entry(path: &Path) -> Option<LoadedBuild> {
    let file = File::open(path).ok()?;
    let mut decoder = zstd::stream::Decoder::new(BufReader::new(file)).ok()?;
    decode_build(&mut decoder).ok()
}

fn decode_build<R: Read>(reader: &mut R) -> io::Result<LoadedBuild> {
    let mut header = [0u8; 24];
    reader.read_exact(&mut header)?;
    if header[0..4] != MAGIC {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "bad magic"));
    }
    let version = u32::from_le_bytes(header[4..8].try_into().expect("4 bytes"));
    if version != FORMAT_VERSION {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "unsupported version"));
    }
    let json_len = u32::from_le_bytes(header[8..12].try_into().expect("4 bytes")) as usize;
    let pos_len = u32::from_le_bytes(header[12..16].try_into().expect("4 bytes")) as usize;
    let norm_len = u32::from_le_bytes(header[16..20].try_into().expect("4 bytes")) as usize;
    let idx_len = u32::from_le_bytes(header[20..24].try_into().expect("4 bytes")) as usize;

    if json_len > MAX_JSON_BYTES
        || pos_len > MAX_ARRAY_ELEMS
        || norm_len > MAX_ARRAY_ELEMS
        || idx_len > MAX_ARRAY_ELEMS
    {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "length exceeds cap"));
    }

    let mut json = vec![0u8; json_len];
    reader.read_exact(&mut json)?;
    let mut meta: CachedMeta = serde_json::from_slice(&json)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

    let positions = read_f32_le(reader, pos_len)?;
    let normals = read_f32_le(reader, norm_len)?;
    let indices = read_u32_le(reader, idx_len)?;

    let mut trailing = [0u8; 1];
    if reader.read(&mut trailing)? != 0 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "trailing bytes"));
    }

    meta.success.positions = positions;
    meta.success.normals = normals;
    meta.success.indices = indices;

    Ok(LoadedBuild {
        success: meta.success,
        measures: meta.measures,
        checks: meta.checks,
        print_check: meta.print_check.into(),
        wall_ms: meta.wall_ms,
    })
}

fn read_f32_le<R: Read>(reader: &mut R, count: usize) -> io::Result<Vec<f32>> {
    let mut out = Vec::with_capacity(count);
    let mut buf = [0u8; 65536];
    let mut remaining = count;
    while remaining > 0 {
        let take = remaining.min(buf.len() / 4);
        let byte_len = take * 4;
        reader.read_exact(&mut buf[..byte_len])?;
        out.extend(
            buf[..byte_len]
                .chunks_exact(4)
                .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        );
        remaining -= take;
    }
    Ok(out)
}

fn read_u32_le<R: Read>(reader: &mut R, count: usize) -> io::Result<Vec<u32>> {
    let mut out = Vec::with_capacity(count);
    let mut buf = [0u8; 65536];
    let mut remaining = count;
    while remaining > 0 {
        let take = remaining.min(buf.len() / 4);
        let byte_len = take * 4;
        reader.read_exact(&mut buf[..byte_len])?;
        out.extend(
            buf[..byte_len]
                .chunks_exact(4)
                .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
        );
        remaining -= take;
    }
    Ok(out)
}

pub(super) fn touch_mtime(path: &Path) {
    if let Ok(file) = OpenOptions::new().write(true).open(path) {
        let _ = file.set_modified(SystemTime::now());
    }
}

fn is_abandoned(meta: &fs::Metadata) -> bool {
    meta.modified().is_ok_and(|at| at.elapsed().is_ok_and(|age| age > ABANDONED_AFTER))
}

fn evict_if_needed(dir: &Path, keep: &Path, max_bytes: u64, max_files: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(PathBuf, u64, SystemTime)> = Vec::new();
    let mut total_bytes: u64 = 0;

    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        if name.starts_with(TMP_PREFIX) && is_abandoned(&meta) {
            let _ = fs::remove_file(&path);
        }
        if !name.ends_with(EXTENSION) {
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        let len = meta.len();
        let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        total_bytes = total_bytes.saturating_add(len);
        files.push((path, len, mtime));
    }

    let mut total_files = files.len();
    if total_bytes <= max_bytes && total_files <= max_files {
        return;
    }

    let target_bytes = (max_bytes * 4) / 5;
    let target_files = ((max_files * 4) / 5).max(1).min(max_files);
    files.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(&b.0)));

    for (path, len, _) in files {
        if total_bytes <= target_bytes && total_files <= target_files {
            break;
        }
        if path == keep {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            total_bytes = total_bytes.saturating_sub(len);
            total_files = total_files.saturating_sub(1);
        }
    }
}
