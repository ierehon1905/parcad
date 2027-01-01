//! `parcad bucket`: the storage that keeps a hosted server's accounts, for whoever runs it.

use anyhow::{Context, Result};
use parcad_host::bucket::{Bucket, Settings};
use parcad_host::tenant::TenantId;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const USAGE: &str = "usage: parcad bucket check --tenants-dir DIR [--stats-dir DIR]    # read every account out of storage and hold it to this disk\n\
     \x20      parcad bucket fetch --tenants-dir DIR [--stats-dir DIR]    # bring this disk to what storage has, as a starting server does\n\
     \x20      parcad bucket delete ACCOUNT --tenants-dir DIR             # take an account out for good, here and in storage\n\
     Where storage is: PARCAD_BUCKET and the names beside it in docs/HOSTING.md, \"Parts in storage\". A server may be running.";

/// What the environment names, or that it names nothing. The secrets leave the environment here, before anything is started that would inherit them.
fn settings() -> Result<Option<Settings>> {
    let settings = Settings::from(|name| std::env::var(name).ok()).map_err(anyhow::Error::msg)?;
    for secret in ["PARCAD_BUCKET_KEY_ID", "PARCAD_BUCKET_SECRET", "PARCAD_BUCKET_SEAL"] {
        std::env::remove_var(secret);
    }
    Ok(settings)
}

/// The storage `parcad serve --hosted` keeps its accounts in, with this disk as storage has it. On the server's own
/// runtime, which the connections it opens belong to.
pub(crate) fn for_a_server(tenants: &Path, stats: Option<&Path>, runtime: impl FnOnce() -> Result<tokio::runtime::Handle>) -> Result<Option<Arc<Bucket>>> {
    let Some(settings) = settings()? else { return Ok(None) };
    let bucket = Bucket::open(&settings, tenants, stats).map_err(anyhow::Error::msg)?;
    let how = if settings.first { "a save is told of once it is there" } else { "a save does not wait for it (PARCAD_BUCKET_FIRST=1 makes it)" };
    let began = std::time::Instant::now();
    match runtime()?.block_on(bucket.arrive_all()) {
        Ok(arrived) => {
            eprintln!(
                "parcad: accounts are kept in the bucket {}: {} on this disk already, {} fetched, {} not sent yet, looked over in {} ms; {how}",
                settings.bucket,
                arrived.here,
                arrived.fetched,
                arrived.unsent,
                began.elapsed().as_millis()
            );
            for broken in &arrived.broken {
                eprintln!("parcad: did not come from storage: {broken}");
            }
        }
        Err(e) if !bucket.is_whole() => {
            anyhow::bail!("this disk was never held against the bucket as a whole, and storage does not answer: {e}. Serving now could show somebody an empty account, so this server does not start")
        }
        Err(e) => eprintln!("parcad: the bucket {} was not reached, and this disk is served as it is until it is: {e}", settings.bucket),
    }
    Ok(Some(bucket))
}

pub(crate) fn bucket(mut args: impl Iterator<Item = String>) -> Result<()> {
    let mut words = Vec::new();
    let (mut tenants, mut stats) = (None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--tenants-dir" => tenants = args.next().map(PathBuf::from),
            "--stats-dir" => stats = args.next().map(PathBuf::from),
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => anyhow::bail!("unknown argument {other:?}\n{USAGE}"),
            _ => words.push(arg),
        }
    }
    let tenants = tenants.with_context(|| format!("--tenants-dir is missing\n{USAGE}"))?;
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let settings = settings()?.context("PARCAD_BUCKET is not set, so this server keeps its accounts on its own disk alone")?;
    let bucket = Bucket::open(&settings, &tenants, stats.as_deref()).map_err(anyhow::Error::msg)?;
    let runtime = crate::runtime()?;
    match words[..] {
        ["check"] => {
            let compared = runtime.block_on(bucket.compare()).map_err(anyhow::Error::msg)?;
            println!("{} of {} are in storage as they are here, {} files read back", compared.same, compared.same + compared.different.len(), compared.files);
            for different in &compared.different {
                println!("{different}");
            }
            anyhow::ensure!(compared.different.is_empty(), "{} differ. What was saved in the last minute goes on its own; look again then", compared.different.len());
            Ok(())
        }
        ["fetch"] => {
            std::fs::create_dir_all(&tenants).with_context(|| format!("creating {}", tenants.display()))?;
            let arrived = runtime.block_on(bucket.arrive_all()).map_err(anyhow::Error::msg)?;
            println!("{} here already, {} fetched, {} here and not in storage", arrived.here, arrived.fetched, arrived.unsent);
            for broken in &arrived.broken {
                println!("{broken}");
            }
            anyhow::ensure!(arrived.broken.is_empty(), "{} did not come", arrived.broken.len());
            Ok(())
        }
        ["delete", account] => {
            let id = TenantId::new(account).map_err(anyhow::Error::msg)?;
            let was = runtime.block_on(bucket.delete(&id)).map_err(anyhow::Error::msg)?;
            println!("{}", if was { format!("{id} is deleted here and in storage. The sealed copies let go of it as they expire") } else { format!("there is no {id}, here or in storage") });
            Ok(())
        }
        _ => anyhow::bail!(USAGE),
    }
}
