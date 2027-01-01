//! What the environment of `parcad serve --hosted` says of a spare.

use anyhow::Result;
use crate::HostedFlags;
use parcad_host::bucket::Bucket;
use parcad_host::spare::Spare;
use tokio::runtime::Runtime;

/// The key leaves the environment here, before anything is started that would inherit it.
#[cfg(feature = "bucket")]
pub(crate) fn spare(flags: &mut HostedFlags, bucket: Option<&Bucket>, runtime: &mut Option<Runtime>) -> Result<Spare> {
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
    if let Some(bucket) = bucket {
        doors(flags, bucket, spare.stands_in, runtime)?;
    }
    Ok(spare)
}

/// A spare opens to whom the server it stands in for does, and takes that from storage: a copy of its own would go stale.
#[cfg(feature = "bucket")]
fn doors(flags: &mut HostedFlags, bucket: &Bucket, stands_in: bool, runtime: &Option<Runtime>) -> Result<()> {
    use anyhow::Context;
    use parcad_host::bucket::Doors;
    let doors = if stands_in {
        let doors = runtime.as_ref().expect("made before").block_on(bucket.doors()).map_err(anyhow::Error::msg)?;
        std::fs::write(&flags.tokens, &doors.tokens).with_context(|| format!("writing the tokens file {}", flags.tokens.display()))?;
        flags.revoked = doors.revoked.iter().map(|id| parcad_host::tenant::TenantId::new(id)).collect::<Result<_, _>>().map_err(anyhow::Error::msg)?;
        doors
    } else {
        let tokens = std::fs::read_to_string(&flags.tokens).with_context(|| format!("reading the tokens file {}", flags.tokens.display()))?;
        Doors::new(tokens, &flags.revoked)
    };
    bucket.opens_to(doors);
    Ok(())
}

#[cfg(not(feature = "bucket"))]
pub(crate) fn spare(_: &mut HostedFlags, _: Option<&Bucket>, _: &mut Option<Runtime>) -> Result<Spare> {
    let set = ["PARCAD_FAR", "PARCAD_SPARE"].into_iter().find(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
    match set {
        Some(name) => anyhow::bail!("{name} is set, and {}", crate::WITHOUT_BUCKET),
        None => Ok(Spare::default()),
    }
}
