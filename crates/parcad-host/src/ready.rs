//! Whether this server can do its work: it has built one part and measured it as recorded.
//!
//! A release sends nobody to a new server before this says so (docs/HOSTING.md, "Upgrading"). It asks
//! no account, spends nobody's limits and is in no count. Built once; a failure is tried again at the next asking.

use crate::tenant::{self, Tenant};
use std::sync::{Arc, OnceLock};

const SCRIPT: &str = include_str!("../../../examples/bracket.js");
/// What the corpus holds the same part to.
const RECORDED: &str = include_str!("../../../eval/cases/bracket.json");

pub(crate) async fn ready() -> Result<(), String> {
    static READY: OnceLock<()> = OnceLock::new();
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _one = ONE_AT_A_TIME.lock().await;
    if READY.get().is_some() {
        return Ok(());
    }
    // Kept by the build itself: whoever asked may have stopped waiting.
    let built = tokio::task::spawn_blocking(|| tenant::scope(Arc::new(Tenant::local()), build).map(|()| READY.get_or_init(|| ())));
    built.await.map_err(|e| e.to_string())?.map(|_| ())
}

fn build() -> Result<(), String> {
    let recorded: serde_json::Value = serde_json::from_str(RECORDED).map_err(|e| e.to_string())?;
    let graph = crate::script::build_graph(SCRIPT)?;
    let doc = serde_json::from_value(graph).map_err(|e| e.to_string())?;
    let built = parcad_occt::evaluate(&doc, &parcad_occt::Options::default()).map_err(|e| e.to_string())?;
    let faces = built.faces.len() as u64;
    let volume = built.mass.as_ref().and_then(|mass| mass.volume_mm3).unwrap_or(0.0);
    let (faces_recorded, volume_recorded) = (recorded["brep"]["faces"].as_u64(), recorded["brep"]["volume_mm3"].as_f64());
    if Some(faces) != faces_recorded || volume_recorded.is_none_or(|recorded| (volume - recorded).abs() > recorded * 1e-4) {
        return Err(format!("the bracket measures {volume:.2} mm³ in {faces} faces, and {volume_recorded:?} in {faces_recorded:?} are recorded"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    #[ignore = "needs the kernel worker"]
    async fn a_server_with_a_kernel_is_ready() {
        super::ready().await.unwrap();
    }
}
