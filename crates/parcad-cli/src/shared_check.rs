//! `parcad shared check`: the automatic check of shared parts
//! (`parcad_host::shared::check`) with its two ways out, the question to Claude
//! and the message to the edge, which passes it on to the developer's chat.
//! docs/HOSTING.md, "Checking shared parts".

use anthropic::types::messages::{
    Base64ImageSourceMediaType, EffortLevel, ImageBlockParam, JsonOutputFormat, MessageCreateParams, MessageParam, OutputConfig, StopReason,
    TextBlockParam, Tool, ToolChoice, ToolInputSchema, ToolResultBlockParam, ToolUseBlockParam,
};
use anthropic::types::messages::{ContentBlockParam, Message as Reply};
use anthropic::{CallError, Client, ClientBuilder};
use anyhow::{Context, Result};
use parcad_host::shared::check::{Answer, Caps, Check, Developer, Judged, Message, Model, Next, Question, Settings, Tokens, LONGEST_ANSWER, MODEL, MOST_OF_ONE, TOOL, TOOL_SAYS};
use parcad_host::tenant::TenantId;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(crate) const USAGE: &str = "usage: parcad shared check DIR --tell URL [--contact ADDRESS] [--daily-usd 1] [--monthly-usd 15]\n\
    \x20      parcad shared check DIR --rehearse [--daily-usd 1] [--monthly-usd 15]\n\
    DIR is the server's --tenants-dir. It runs until it is stopped and asks Claude about every version put on a link.\n\
    --tell       the edge's address for its messages, such as https://parcad.dev/p/checked\n\
    --contact    where the owner of a closed link writes if that was wrong\n\
    --rehearse   judge every open link once, print a line of JSON for each, and close and send nothing\n\
    ANTHROPIC_API_KEY pays for the questions; PARCAD_SHARED_CHECK_KEY is the edge's SHARED_CHECK_KEY;\n\
    PARCAD_REVOKED names the accounts the server refuses, separated by spaces or commas: their parts are not checked.";

const KEY: &str = "ANTHROPIC_API_KEY";
const EDGE_KEY: &str = "PARCAD_SHARED_CHECK_KEY";
const REVOKED: &str = "PARCAD_REVOKED";
const DAILY_USD: f64 = 1.0;
const MONTHLY_USD: f64 = 15.0;
const LEAST_USD: f64 = MOST_OF_ONE as f64 / 1e6;
const EFFORT: EffortLevel = EffortLevel::Medium;
/// An answer takes 5 to 20 s.
const ANSWER_WAIT: Duration = Duration::from_secs(180);
const EDGE_WAIT: Duration = Duration::from_secs(30);

#[derive(Debug, PartialEq)]
struct Asked {
    tenants: PathBuf,
    tell: Option<String>,
    contact: Option<String>,
    daily_usd: f64,
    monthly_usd: f64,
    rehearse: bool,
}

fn asked(args: impl Iterator<Item = String>) -> Result<Asked> {
    // `--name=value` is `--name value`.
    let mut args = args.flat_map(|arg| match arg.split_once('=') {
        Some((name, value)) if name.starts_with("--") => vec![name.to_string(), value.to_string()],
        _ => vec![arg],
    });
    let mut words = Vec::new();
    let mut asked = Asked { tenants: PathBuf::new(), tell: None, contact: None, daily_usd: DAILY_USD, monthly_usd: MONTHLY_USD, rehearse: false };
    while let Some(arg) = args.next() {
        let mut value = || args.next().filter(|value| !value.trim().is_empty()).with_context(|| format!("{arg} needs a value\n{USAGE}"));
        match arg.as_str() {
            "--tell" => asked.tell = Some(value()?),
            // Empty is what an unset variable of the compose file gives, and it is optional.
            "--contact" => asked.contact = args.next().filter(|contact| !contact.trim().is_empty()),
            "--daily-usd" => asked.daily_usd = dollars(&arg, &value()?)?,
            "--monthly-usd" => asked.monthly_usd = dollars(&arg, &value()?)?,
            "--rehearse" => asked.rehearse = true,
            other if other.starts_with('-') => anyhow::bail!("unknown argument {other:?}\n{USAGE}"),
            _ => words.push(arg),
        }
    }
    let [tenants] = &words[..] else { anyhow::bail!(USAGE) };
    asked.tenants = PathBuf::from(tenants);
    if asked.tell.is_none() && !asked.rehearse {
        anyhow::bail!("--tell is missing: without it nobody hears what the check finds. Give the edge's address, or --rehearse to print instead\n{USAGE}");
    }
    Ok(asked)
}

fn dollars(name: &str, text: &str) -> Result<f64> {
    let usd: f64 = text.parse().ok().filter(|usd: &f64| usd.is_finite()).with_context(|| format!("{name} is a sum in dollars, such as {name} 1.5, and not {text:?}"))?;
    anyhow::ensure!(usd >= LEAST_USD, "{name} {text} would check nothing: one long question may cost nearly ${LEAST_USD}. Give at least {LEAST_USD}, or do not run the check");
    Ok(usd)
}

fn secret(name: &str, whose: &str) -> Result<String> {
    let set = std::env::var(name).ok().map(|key| key.trim().to_string()).filter(|key| !key.is_empty());
    set.with_context(|| format!("{name} is not set: it is {whose}"))
}

/// As the server's container takes them.
fn revoked(names: &str) -> Result<Vec<TenantId>> {
    let names = names.split([' ', ',']).filter(|name| !name.is_empty());
    names.map(|name| TenantId::new(name).map_err(|e| anyhow::anyhow!("{REVOKED}: {e}"))).collect()
}

pub(crate) fn check(args: impl Iterator<Item = String>) -> Result<()> {
    let args: Vec<String> = args.collect();
    if args.iter().any(|arg| arg == "-h" || arg == "--help") {
        eprintln!("{USAGE}");
        return Ok(());
    }
    let asked = asked(args.into_iter())?;
    let claude = Claude::new(ClientBuilder::from_env().api_key(secret(KEY, "the key of the Claude account that pays for the questions")?))?;
    let micro = |usd: f64| (usd * 1e6) as u64;
    let settings = Settings {
        tenants: asked.tenants,
        revoked: revoked(&std::env::var(REVOKED).unwrap_or_default())?,
        caps: Caps { day: micro(asked.daily_usd), month: micro(asked.monthly_usd) },
        contact: asked.contact,
    };
    if asked.rehearse {
        return rehearse(settings, &claude);
    }
    let edge = Edge::new(asked.tell.unwrap_or_default(), secret(EDGE_KEY, "the edge's secret SHARED_CHECK_KEY, and the edge takes no message without it")?)?;
    let mut check = Check::new(settings, &claude, &edge).map_err(anyhow::Error::msg)?;
    eprintln!("parcad shared check: asking {MODEL} about parts shared by link, for at most ${} a day and ${} a month", asked.daily_usd, asked.monthly_usd);
    loop {
        if let Next::In(seconds) = check.round(parcad_host::limits::unix_now()) {
            std::thread::sleep(Duration::from_secs(seconds));
        }
    }
}

/// Every open link judged once, a line of JSON each: what eval/shares measures.
fn rehearse(settings: Settings, claude: &Claude) -> Result<()> {
    let mut check = Check::new(settings, claude, &Nobody).map_err(anyhow::Error::msg)?;
    let mut since = Instant::now();
    let done = check.rehearse(|judged: Judged| {
        let mut line = serde_json::json!(judged);
        line["seconds"] = serde_json::json!((since.elapsed().as_secs_f64() * 10.0).round() / 10.0);
        println!("{line}");
        since = Instant::now();
    });
    done.map_err(anyhow::Error::msg)
}

struct Nobody;

impl Developer for Nobody {
    fn tell(&self, _: &Message) -> Result<(), String> {
        Ok(())
    }
}

fn runtime() -> Result<tokio::runtime::Runtime> {
    // Every other TLS here is ring's; without this the clients find no provider.
    let _ = rustls::crypto::ring::default_provider().install_default();
    tokio::runtime::Builder::new_current_thread().enable_all().build().context("starting the network")
}

struct Claude {
    client: Client,
    runtime: tokio::runtime::Runtime,
}

impl Claude {
    fn new(client: ClientBuilder) -> Result<Claude> {
        let runtime = runtime()?;
        // Trying again is the check's: it counts what each try may cost.
        let client = client.max_retries(0).timeout(ANSWER_WAIT).build().context("the client for Claude")?;
        Ok(Claude { client, runtime })
    }
}

impl Model for Claude {
    fn ask(&self, question: &Question) -> Answer {
        match self.runtime.block_on(async { self.client.messages().create(request(question)).await }) {
            Ok(reply) => read(&reply),
            Err(e) => failed(e),
        }
    }
}

/// The part arrives as a tool's answer, which is where Claude expects what strangers wrote; our own words stand outside it.
fn request(question: &Question) -> MessageCreateParams {
    const CALL: &str = "toolu_shared_part";
    let mut part = ToolResultBlockParam::new(CALL);
    for picture in &question.pictures {
        part = part.add_block(TextBlockParam::new(format!("Picture: {}.", picture.shows)));
        part = part.add_block(ImageBlockParam::from_bytes(&picture.jpeg, Base64ImageSourceMediaType::Jpeg));
    }
    part = part.add_block(TextBlockParam::new(question.part.clone()));
    let call = ToolUseBlockParam::builder().id(CALL).name(TOOL).input(serde_json::json!({})).build();
    let turns = [
        MessageParam::user(question.asks),
        MessageParam::assistant([call]),
        MessageParam::user([ContentBlockParam::from(part), ContentBlockParam::from(TextBlockParam::new(question.after))]),
    ];
    MessageCreateParams::new(MODEL, turns, i64::from(LONGEST_ANSWER))
        .system(question.rules)
        .add_tool(Tool::new(TOOL, ToolInputSchema::new()).description(TOOL_SAYS))
        .tool_choice(ToolChoice::none())
        .output_config(OutputConfig::new().effort(EFFORT).format(JsonOutputFormat::new(question.form.clone())))
}

fn read(reply: &Reply) -> Answer {
    let count = |tokens: Option<i64>| tokens.and_then(|tokens| u64::try_from(tokens).ok()).unwrap_or(0);
    let usage = &reply.usage;
    let tokens = Tokens {
        input: count(Some(usage.input_tokens)) + count(usage.cache_creation_input_tokens) + count(usage.cache_read_input_tokens),
        output: count(Some(usage.output_tokens)),
    };
    match &reply.stop_reason {
        Some(StopReason::EndTurn) => Answer::Said { text: reply.text(), tokens },
        Some(StopReason::Refusal) => Answer::Declined { tokens },
        other => Answer::Nothing { why: format!("it stopped for {other:?}"), tokens: Some(tokens) },
    }
}

/// The credit of the account, and the limit set on it or on the key's workspace.
const NO_MONEY: [&str; 2] = ["credit balance", "usage limits"];

fn failed(error: CallError) -> Answer {
    let why = error.to_string();
    match &error {
        // Said of this one question. An account with no money left is told so with the same 400.
        CallError::Api(said) if matches!(said.status().as_u16(), 400 | 413 | 422) && !NO_MONEY.iter().any(|words| why.contains(words)) => {
            Answer::Nothing { why, tokens: Some(Tokens::default()) }
        }
        CallError::Api(_) | CallError::Request(_) => Answer::Down { why },
        CallError::Timeout(e) if e.is_connect() => Answer::Down { why },
        CallError::Connection(e) if e.is_connect() => Answer::Down { why },
        CallError::Timeout(_) | CallError::Connection(_) => Answer::Lost { why },
        // It was answered, and billed.
        _ => Answer::Nothing { why, tokens: None },
    }
}

struct Edge {
    at: String,
    key: String,
    client: reqwest::Client,
    runtime: tokio::runtime::Runtime,
}

impl Edge {
    fn new(at: String, key: String) -> Result<Edge> {
        let runtime = runtime()?;
        // A redirect would drop the message and answer as if it had arrived.
        let client = reqwest::Client::builder().timeout(EDGE_WAIT).redirect(reqwest::redirect::Policy::none()).build().context("the client for the edge")?;
        Ok(Edge { at, key, client, runtime })
    }
}

impl Developer for Edge {
    fn tell(&self, message: &Message) -> Result<(), String> {
        self.runtime.block_on(async {
            let sent = self.client.post(&self.at).bearer_auth(&self.key).json(message).send().await;
            let reply = sent.map_err(|e| format!("{e:#}"))?;
            let status = reply.status();
            if status == reqwest::StatusCode::NO_CONTENT {
                return Ok(());
            }
            let said: String = reply.text().await.unwrap_or_default().chars().take(200).collect();
            Err(format!("{} answered {status} {said}", self.at))
        })
    }
}

#[cfg(test)]
#[path = "shared_check_tests.rs"]
mod tests;
