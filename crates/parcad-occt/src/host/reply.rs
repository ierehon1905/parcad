//! What a worker left behind: a reply, or how it died.

use super::OcctError;
use crate::protocol::Response;

/// Decode a worker reply written either as a binary packet (`packet::pack_response`)
/// or as plain JSON (used by shell shims and error fallbacks).
///
/// A binary packet starts with the little-endian `json_len` u32, whose low byte
/// can legitimately be `0x7b` (`{`) once in 256 replies; when the first byte is
/// `{` we try JSON first and fall back to binary unpacking if JSON fails.
pub(super) fn decode_reply(raw: &[u8]) -> Result<Response, OcctError> {
    if raw.first() == Some(&b'{') {
        match serde_json::from_slice::<Response>(raw) {
            Ok(response) => return Ok(response),
            Err(json_err) => {
                if let Ok((response, _)) = crate::packet::unpack_response(raw) {
                    return Ok(response);
                }
                return Err(OcctError::Host(format!(
                    "the kernel wrote {} bytes this host could not read ({json_err})",
                    raw.len()
                )));
            }
        }
    }
    crate::packet::unpack_response(raw)
        .map(|(response, _)| response)
        .map_err(|e| {
            OcctError::Host(format!(
                "the kernel wrote {} bytes this host could not read ({e})",
                raw.len()
            ))
        })
}

/// Turn an exit status into something worth reading.
pub(super) fn describe_exit(status: &std::process::ExitStatus, noise: &[String]) -> String {
    let mut detail = match status.code() {
        Some(c) => windows_crash_text(c).unwrap_or_else(|| format!("exit code {c}")),
        None => signal_text(status),
    };

    // OCCT names its own exception types on the way down; that line is worth
    // far more than the exit status.
    if let Some(line) = noise
        .iter()
        .rev()
        .find(|l| l.contains("Standard_") || l.contains("terminating") || l.contains("abort"))
    {
        detail.push_str(&format!(", {}", line.trim()));
    }
    detail
}

#[cfg(unix)]
fn signal_text(status: &std::process::ExitStatus) -> String {
    use std::os::unix::process::ExitStatusExt;
    match status.signal() {
        Some(6) => "killed by SIGABRT, which is how an uncaught C++ exception ends".into(),
        Some(11) => "killed by SIGSEGV".into(),
        Some(s) => format!("killed by signal {s}"),
        None => "stopped for an unknown reason".into(),
    }
}

#[cfg(not(unix))]
fn signal_text(_status: &std::process::ExitStatus) -> String {
    "stopped for an unknown reason".into()
}

/// Windows has no signals: a process that faults exits with the NTSTATUS of the
/// fault as its code, which as a decimal integer names nothing.
fn windows_crash_text(code: i32) -> Option<String> {
    if !cfg!(windows) {
        return None;
    }
    let what = match code as u32 {
        0xC000_0005 => "an access violation, the Windows SIGSEGV",
        0xC000_00FD => "a stack overflow",
        0xC000_0409 => "a fast-fail abort, which is how an uncaught C++ exception ends",
        0xC000_001D => "an illegal instruction",
        // abort() under the MSVC runtime.
        3 => "abort(), which is how an uncaught C++ exception ends",
        _ => return None,
    };
    Some(format!("killed by {what} (exit code {:#010X})", code as u32))
}
