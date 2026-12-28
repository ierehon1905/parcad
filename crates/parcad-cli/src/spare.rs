//! What the environment of `parcad serve --hosted` says of a spare.

use anyhow::Result;
use parcad_host::spare::Spare;
use tokio::runtime::Runtime;

/// The key leaves the environment here, before anything is started that would inherit it.
#[cfg(feature = "bucket")]
pub(crate) fn spare(runtime: &mut Option<Runtime>) -> Result<Spare> {
    if runtime.is_none() {
        *runtime = Some(crate::runtime()?);
    }
    let handle = runtime.as_ref().expect("made above").handle().clone();
    let spare = parcad_host::far::spare(|name| std::env::var(name).ok(), handle).map_err(anyhow::Error::msg)?;
    std::env::remove_var("PARCAD_FAR_KEY");
    if spare.far.is_some() {
        eprintln!("parcad: a build that finds no place here for a second may run on the spare (PARCAD_FAR)");
    }
    if spare.stands_in {
        eprintln!("parcad: this server is a spare and tidies nothing (PARCAD_SPARE)");
    }
    Ok(spare)
}

#[cfg(not(feature = "bucket"))]
pub(crate) fn spare(_: &mut Option<Runtime>) -> Result<Spare> {
    let set = ["PARCAD_FAR", "PARCAD_SPARE"].into_iter().find(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    match set {
        Some(name) => anyhow::bail!("{name} is set, and {}", crate::WITHOUT_BUCKET),
        None => Ok(Spare::default()),
    }
}
