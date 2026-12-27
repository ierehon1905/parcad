//! `parcad shared`: a hosted server's shared parts, for whoever runs it.

use anyhow::Result;
use std::path::PathBuf;

const USAGE: &str = "usage: parcad shared list DIR [--json]             # DIR is the server's --tenants-dir\n\
     \x20      parcad shared take-down DIR LINK --why TEXT    # close a link; its owner reads why, and cannot open it again\n\
     \x20      parcad shared put-back DIR LINK                # undo that\n\
    \x20      parcad shared check DIR --tell URL             # have Claude look at what is shared; --help says more\n\
     LINK is the page's address, or its last 12 letters. A running server needs no restart.";

pub(crate) fn shared(args: impl Iterator<Item = String>) -> Result<()> {
    let mut words = Vec::new();
    let mut why = None;
    let mut json = false;
    let mut args = args.peekable();
    if args.next_if(|word| word == "check").is_some() {
        return check(args);
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--why" => why = args.next(),
            "--json" => json = true,
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => anyhow::bail!("unknown argument {other:?}\n{USAGE}"),
            _ => words.push(arg),
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words[..] {
        ["list", dir] => list(&PathBuf::from(dir), json),
        ["take-down", dir, link] => {
            let Some(why) = why.filter(|why| !why.trim().is_empty()) else {
                anyhow::bail!("--why is missing: the owner is shown the reason. Write it to them, such as --why \"It copies a protected design.\"\n{USAGE}");
            };
            let slug = parcad_host::shared::take_down(&PathBuf::from(dir), link, Some(&why)).map_err(anyhow::Error::msg)?;
            println!("{slug} is taken down: its page says so, and its files are gone from it. `parcad shared put-back {dir} {slug}` undoes it");
            Ok(())
        }
        ["put-back", dir, link] => {
            let slug = parcad_host::shared::take_down(&PathBuf::from(dir), link, None).map_err(anyhow::Error::msg)?;
            println!("{slug} is as its owner left it");
            Ok(())
        }
        _ => anyhow::bail!(USAGE),
    }
}

#[cfg(feature = "check-shares")]
use crate::shared_check::check;

#[cfg(not(feature = "check-shares"))]
fn check(_: impl Iterator<Item = String>) -> Result<()> {
    anyhow::bail!("this parcad was built without the check of shared parts, which only a server needs. Its image has it; a build of your own takes --features check-shares")
}

fn list(tenants: &std::path::Path, json: bool) -> Result<()> {
    let found = parcad_host::shared::list(tenants);
    if json {
        println!("{}", serde_json::to_string(&found)?);
        return Ok(());
    }
    if found.is_empty() {
        println!("no part under {} has ever been shared", tenants.display());
    }
    for link in found {
        let state = match (&link.taken_down, link.open, link.in_search) {
            (Some(down), _, _) => format!("taken down: {}", down.why),
            (None, false, _) => "stopped".to_string(),
            (None, true, true) => "open, in search".to_string(),
            (None, true, false) => "open".to_string(),
        };
        println!("{}  {}  {}  {}", link.slug, link.account, state, link.title.unwrap_or_default());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(words: &[&str]) -> String {
        shared(words.iter().map(|word| word.to_string())).err().expect("refused").to_string()
    }

    #[test]
    fn a_link_is_taken_down_only_with_a_reason_its_owner_can_read() {
        let none = std::env::temp_dir().join(format!("parcad-no-shares-{}", std::process::id()));
        let none = none.to_str().unwrap();
        for unsaid in [&["take-down", none, "vase-4kuwusdc5q47"][..], &["take-down", none, "vase-4kuwusdc5q47", "--why", "  "]] {
            assert!(said(unsaid).contains("the owner is shown the reason"), "{}", said(unsaid));
        }
        let unknown = said(&["take-down", none, "vase-4kuwusdc5q47", "--why", "It copies a protected design."]);
        assert!(unknown.contains("4kuwusdc5q47"), "{unknown}");
        assert!(said(&["take-down", none]).contains("usage: parcad shared"));
        assert!(said(&["take-away", none, "x"]).contains("usage: parcad shared"));
        shared(["list", none].map(String::from).into_iter()).expect("a server nothing was shared on lists nothing");
    }
}
