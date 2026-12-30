//! `parcad stats DIR`: a hosted server's daily totals, printed.

use anyhow::{Context, Result};
use std::path::PathBuf;

/// `parcad stats DIR [--days N]`: the daily totals a hosted server keeps
/// with `--stats-dir DIR`, a line a day, then the calls, failures and
/// refusals summed, the last two also by the tool or route they were of, and
/// the mistakes behind the failures by how many people made each.
pub(crate) fn stats(args: impl Iterator<Item = String>) -> Result<()> {
    const USAGE: &str = "usage: parcad stats DIR [--days N]   # DIR is the server's --stats-dir";
    let mut args = args;
    let mut dir = None;
    let mut days = 30usize;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--days" => days = args.next().context("--days needs a count")?.parse().context("--days must be a count of days")?,
            "-h" | "--help" => {
                eprintln!("{USAGE}");
                return Ok(());
            }
            other if other.starts_with('-') => anyhow::bail!("unknown argument {other:?}\n{USAGE}"),
            other => dir = Some(PathBuf::from(other)),
        }
    }
    let dir = dir.context(USAGE)?;
    let all = parcad_host::stats::read(&dir).map_err(anyhow::Error::msg)?;
    let shown = &all[all.len().saturating_sub(days)..];
    if shown.is_empty() {
        println!("no totals in {} yet: the server writes them once it has served a call", dir.display());
        return Ok(());
    }
    println!(
        "{:<10} {:>6} {:>6} {:>8} {:>6} {:>7} {:>6}",
        "day", "calls", "builds", "build s", "failed", "limited", "starts"
    );
    let mut tools = std::collections::BTreeMap::<String, u64>::new();
    let mut routes = std::collections::BTreeMap::<String, u64>::new();
    let mut failures = std::collections::BTreeMap::<String, u64>::new();
    let mut refused = std::collections::BTreeMap::<String, u64>::new();
    let mut timed_out = std::collections::BTreeMap::<String, u64>::new();
    let mut limits = std::collections::BTreeMap::<String, u64>::new();
    let mut causes = std::collections::BTreeMap::<String, std::collections::BTreeMap<String, u64>>::new();
    let mut limited = causes.clone();
    let mut times = causes.clone();
    let mut stuck_offers = 0u64;
    let mut written_after_refusal = 0u64;
    let mut kept_unjudged = 0u64;
    let mut guests = std::collections::BTreeMap::<String, u64>::new();
    let mut guests_asked = 0u64;
    let mut guests_kept = 0u64;
    let mut viewer = causes.clone();
    let mut ended = causes.clone();
    let mut loops = causes.clone();
    let mut trouble = std::collections::BTreeMap::<String, u64>::new();
    let mut page_ms = 0u64;
    let mut people = std::collections::BTreeMap::<String, (u64, u64)>::new();
    let mut mistakes = std::collections::BTreeMap::<String, (u64, u64)>::new();
    for day in shown {
        stuck_offers += day.stuck_offers;
        written_after_refusal += day.written_after_refusal;
        kept_unjudged += day.kept_unjudged;
        guests_asked += day.guest_sign_ins_asked;
        guests_kept += day.guest_parts_kept;
        page_ms += day.page_build_ms;
        for (tool, count) in &day.people_by_tool {
            let (most, days) = people.entry(tool.clone()).or_default();
            *most = (*most).max(*count);
            *days += 1;
        }
        for (mistake, count) in &day.mistakes {
            let (people, calls) = mistakes.entry(mistake.clone()).or_default();
            *people += day.people_by_mistake.get(mistake).copied().unwrap_or(0);
            *calls += count;
        }
        let sum = |map: &std::collections::BTreeMap<String, u64>| map.values().sum::<u64>();
        println!(
            "{:<10} {:>6} {:>6} {:>8.0} {:>6} {:>7} {:>6}",
            day.day,
            sum(&day.calls),
            day.builds,
            day.build_ms as f64 / 1000.0,
            sum(&day.failed),
            sum(&day.limited),
            day.starts
        );
        for (into, from) in [(&mut tools, &day.calls), (&mut routes, &day.calls_by_route), (&mut failures, &day.failed), (&mut refused, &day.refused_by_op), (&mut timed_out, &day.timed_out_at), (&mut limits, &day.limited), (&mut trouble, &day.people_by_trouble), (&mut guests, &day.guest_calls)] {
            for (name, count) in from {
                *into.entry(name.clone()).or_default() += count;
            }
        }
        for (into, from) in [(&mut causes, &day.failed_by_tool), (&mut limited, &day.limited_by_tool), (&mut times, &day.seconds_by_tool), (&mut viewer, &day.viewer), (&mut ended, &day.ended_by_client), (&mut loops, &day.loops)] {
            for (tool, by_name) in from {
                for (name, count) in by_name {
                    *into.entry(tool.clone()).or_default().entry(name.clone()).or_default() += count;
                }
            }
        }
    }
    let ranked = |map: std::collections::BTreeMap<String, u64>| {
        let mut ranked: Vec<_> = map.into_iter().collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        let list: Vec<String> = ranked.iter().map(|(name, count)| format!("{name} {count}")).collect();
        if list.is_empty() { "none".to_string() } else { list.join(", ") }
    };
    // Under a total, the tools and routes it was of, the most first.
    let by_tool = |map: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u64>>| {
        let mut by_tool: Vec<_> = map.into_iter().map(|(tool, by_name)| (by_name.values().sum::<u64>(), tool, by_name)).collect();
        by_tool.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, tool, by_name) in by_tool {
            println!("  {tool}: {}", ranked(by_name));
        }
    };
    let feedback = tools.get("send_feedback").copied().unwrap_or(0);
    println!("\noffers:   {stuck_offers} refusals offered send_feedback; {feedback} messages sent");
    println!("door:     {written_after_refusal} saves, edits or exports went through after a failing verdict refused one");
    println!("waiting:  {kept_unjudged} saves or edits were kept with a verdict still to come");
    println!("guests:   asked to sign in {guests_asked} times, {guests_kept} parts came into an account; their calls: {}", ranked(guests));
    println!("\ncalls:    {}", ranked(tools));
    println!("window:   {}", ranked(routes));
    println!("people:   the most in one day, and the days anyone called it");
    let mut people: Vec<_> = people.into_iter().collect();
    people.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (tool, (most, days)) in people {
        println!("  {tool}: {most}, {days} days");
    }
    println!("failed:   {}", ranked(failures));
    by_tool(causes);
    println!("mistakes: the people who made each, counted again each day, and the calls it cost");
    println!("  {:<20} {:>6} {:>6}", "", "people", "calls");
    let mut mistakes: Vec<_> = mistakes.into_iter().collect();
    mistakes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    for (mistake, (people, calls)) in mistakes {
        println!("  {mistake:<20} {people:>6} {calls:>6}");
    }
    println!("refused:  {}", ranked(refused));
    println!("timeout:  {}", ranked(timed_out));
    println!("limited:  {}", ranked(limits));
    by_tool(limited);
    println!("trouble:  {}   (people who met each, counted again each day)", ranked(trouble));
    println!("circles:  the same call over and over, by tool and client");
    by_tool(loops);
    println!("clients:  how their calls ended");
    by_tool(ended);
    println!("page:     {:.0} build s of the above, spent by the viewer in a chat", page_ms as f64 / 1000.0);
    println!("\nviewer, by what people did, then by chat:");
    by_tool(viewer);
    if !times.is_empty() {
        println!("\ntime to answer, by tool:");
        let bands = ["under_1s", "1_to_5s", "5_to_20s", "20_to_60s", "over_60s"];
        let mut tools: Vec<_> = times.into_iter().map(|(tool, by)| (by.values().sum::<u64>(), tool, by)).collect();
        tools.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, tool, by) in tools {
            let line: Vec<String> = bands.iter().filter_map(|band| by.get(*band).map(|n| format!("{band} {n}"))).collect();
            println!("  {tool}: {}", line.join(", "));
        }
    }
    Ok(())
}
