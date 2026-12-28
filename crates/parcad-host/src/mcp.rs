//! parcad as a tool an agent can use.
//!
//! Mounted at `/mcp` on the port the app already hosts, so the desktop window,
//! a browser, and a model all reach the same `service` functions. Nothing here
//! evaluates geometry itself — that would be a fourth place for the meaning of
//! an operation to live.
//!
//! Two rules shape the tool surface, both from CLAUDE.md and both worth more
//! here than anywhere else in the codebase, because the caller cannot ask a
//! follow-up question and cannot look at the screen:
//!
//! - **Report measured values, not requested ones.** Every tool returns what the
//!   kernel actually produced — the deflection it meshed at, bounds taken from
//!   the geometry — so a model never has to infer a result from its own input.
//! - **Errors name the fix.** A refusal that says only what failed forces a
//!   model to guess, and it will guess plausibly and wrongly. The refusals here
//!   are the service layer's own, passed through whole.
//!
//! Scripts arrive from a model and run in `script`'s sandbox, never in the
//! webview. That is the precondition this server was blocked on.

use crate::close_up::{Picture, Shot};
use crate::{arguments::Args, assets::Assets, limits, projects, reply_budget, saving, script, service, session, stats, stopped, tenant, variants};
use rmcp::{
    handler::server::{router::tool::ToolRouter, wrapper::Parameters},
    model::{Implementation, ProtocolVersion, ServerCapabilities, ServerInfo},
    schemars, tool, tool_handler, tool_router, ErrorData, ServerHandler,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    sync::{Arc, LazyLock, Mutex},
    time::{Duration, Instant},
};

#[derive(Clone)]
pub struct Parcad {
    // Named in the `#[tool_handler(router = …)]` attribute below, which is what
    // makes this the router that is served rather than the macro's own.
    tool_router: ToolRouter<Self>,
    /// The frontend build, which carries the in-chat viewer's page.
    assets: Option<Arc<dyn Assets>>,
    /// What this host can do beyond its version, told at `initialize`.
    capability: service::Capability,
}

impl Parcad {
    pub fn new() -> Self {
        Self {
            tool_router: surface(),
            assets: None,
            capability: service::capability(false),
        }
    }

    pub fn with_assets(mut self, assets: Arc<dyn Assets>) -> Self {
        self.capability.viewer = assets.contains("viewer.html");
        self.assets = Some(assets);
        self
    }

    pub fn with_capability(mut self, mut capability: service::Capability) -> Self {
        if capability.hosted {
            for tool in ONLY_ON_YOUR_MACHINE {
                self.tool_router.map.remove(*tool);
            }
            if let Some(route) = self.tool_router.map.get_mut("export_part") {
                route.attr.input_schema = Arc::new(without_property(&route.attr.input_schema, "open"));
                if let Some(description) = route.attr.description.as_mut() {
                    *description = description.replace(OPENS_ON_THIS_MACHINE, "").into();
                }
            }
        }
        if !capability.photo {
            self.tool_router.map.remove("photograph_part");
        }
        if !capability.courier {
            for tool in ONLY_BEHIND_AN_EDGE {
                self.tool_router.map.remove(*tool);
            }
        } else if let Some(description) = self.tool_router.map.get_mut("evaluate_part").and_then(|route| route.attr.description.as_mut()) {
            *description = format!("{description}{STUCK_IN_A_DESCRIPTION}").into();
        }
        if !capability.sharing {
            self.tool_router.map.remove(share::NAME);
        }
        capability.viewer = self.assets.as_ref().is_some_and(|a| a.contains("viewer.html"));
        self.capability = capability;
        self
    }
}

/// Tools a hosted server could only refuse, so it does not list them: each
/// reads a file on the caller's own disk, which a server cannot see.
const ONLY_ON_YOUR_MACHINE: &[&str] = &["probe_step_export"];

/// Tools whose work the edge finishes, so a host with none in front does not
/// list them: the host sends nothing out itself (docs/HOSTING.md, "A message to the developer").
const ONLY_BEHIND_AN_EDGE: &[&str] = &["send_feedback"];

/// What a refusal opens with from [`STUCK_AFTER`] on, said where the server
/// speaks for itself: ChatGPT's model drops a request found in a tool result,
/// and passes this on (docs/PERCEPTION.md §37).
const STUCK_IN_A_DESCRIPTION: &str =
    " From the third build refused in a row, a refusal opens with a line meant for the user: say it to them in your reply.";

/// export_part's `open`, which a hosted server ignores: offered there, a model
/// passed it and ChatGPT asked the user to approve opening a local app.
const OPENS_ON_THIS_MACHINE: &str = "`open: true` also hands the file to the application this machine opens that extension with, so a 3MF lands in the user's slicer with no path to find, for a part the user wants to print or look at now. `opened` says whether the system took the file, and `open_error` why not. The path is written either way. ";

/// `schema` with one argument taken out of its properties and its required list.
fn without_property(schema: &rmcp::model::JsonObject, name: &str) -> rmcp::model::JsonObject {
    let mut schema = schema.clone();
    if let Some(serde_json::Value::Object(properties)) = schema.get_mut("properties") {
        properties.remove(name);
    }
    if let Some(serde_json::Value::Array(required)) = schema.get_mut("required") {
        required.retain(|field| field != name);
    }
    schema
}

mod share;
#[cfg(test)]
pub(crate) use share::builds as sharing_builds;

use crate::chat_viewer::{VIEWER_MIME, VIEWER_URI, VIEWER_URI_BEFORE};
use crate::viewer_pack::*;

/// The tool surface, with each title written once.
///
/// A title is authored in the `annotations(...)` of its tool and copied onto
/// the tool itself, because the 2025-06-18 spec moved the field and a client
/// reads whichever one it knows about. The alternative is the same string typed
/// twice per tool, fifteen times over, with nothing to keep the pair honest.
fn surface() -> ToolRouter<Parcad> {
    let mut router = Parcad::tool_router() + Parcad::share_router();
    for (name, route) in router.map.iter_mut() {
        route.attr.title = route
            .attr
            .annotations
            .as_ref()
            .and_then(|annotations| annotations.title.clone());
        if route.attr.output_schema.is_some() {
            route.attr.output_schema = Some(reply_schema(name));
        }
        route.attr.input_schema = std::sync::Arc::new(without_number_formats(&route.attr.input_schema));
        if let Some(output) = route.attr.output_schema.take() {
            route.attr.output_schema = Some(std::sync::Arc::new(without_prose(&without_number_formats(&output))));
        }
        route.attr.meta = match crate::chat_viewer::tool_meta(name) {
            Some(viewer) => Some(rmcp::model::MetaObject(meta(viewer))),
            None => route.attr.meta.take(),
        };
    }
    router
}

/// A schema less the number formats schemars writes — `uint32`, `double`.
/// JSON Schema defines none, so a client that checks `format` warns about
/// every one on each start or refuses the schema; `minimum: 0` still says a
/// count is unsigned.
fn without_number_formats(schema: &rmcp::model::JsonObject) -> rmcp::model::JsonObject {
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                let numeric = |kind: &serde_json::Value| kind == "integer" || kind == "number";
                let is_number = match map.get("type") {
                    Some(serde_json::Value::Array(kinds)) => kinds.iter().any(numeric),
                    Some(kind) => numeric(kind),
                    None => false,
                };
                if is_number {
                    map.remove("format");
                }
                map.values_mut().for_each(strip);
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::Value::Object(schema.clone());
    strip(&mut value);
    match value {
        serde_json::Value::Object(object) => object,
        _ => unreachable!("an object stays an object"),
    }
}

/// What `tools/list` may cost, in characters of compact JSON. A tool's
/// description stays under the 4,096 Claude Code cuts it at (16,384 for a
/// tool it loads by search); what a model reads of the whole list — every
/// tool less its output schema, which no client shows a model — stays near
/// 14k tokens; the wire, output schemas and all, is the looser bound.
/// docs/WRITING_FOR_MODELS.md, rule 11.
pub const TOOL_DESCRIPTION_LIMIT_CHARS: usize = 4_000;
pub const INPUT_SCHEMA_BUDGET_CHARS: usize = 4_000;
pub const OUTPUT_SCHEMA_BUDGET_CHARS: usize = 13_900;
pub const TOOL_LIST_READ_BUDGET_CHARS: usize = 58_000;
pub const TOOL_LIST_WIRE_BUDGET_CHARS: usize = 96_000;

/// An output schema less its descriptions and titles. No client shows an
/// output schema to its model — Claude Code, Codex and opencode send the
/// input schema and drop this one (docs/WRITING_FOR_MODELS.md, "Client
/// limits") — so the prose was 45 KB of `tools/list` nobody read, and what a
/// client checks a reply against is its types, which stay.
fn without_prose(schema: &rmcp::model::JsonObject) -> rmcp::model::JsonObject {
    const NAMES_SCHEMAS: [&str; 4] = ["properties", "$defs", "definitions", "patternProperties"];
    fn strip(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(map) => {
                map.retain(|key, value| !(matches!(key.as_str(), "description" | "title") && value.is_string()));
                for (key, value) in map.iter_mut() {
                    match value {
                        serde_json::Value::Object(named) if NAMES_SCHEMAS.contains(&key.as_str()) => named.values_mut().for_each(strip),
                        _ => strip(value),
                    }
                }
            }
            serde_json::Value::Array(items) => items.iter_mut().for_each(strip),
            _ => {}
        }
    }
    let mut value = serde_json::Value::Object(schema.clone());
    strip(&mut value);
    match value {
        serde_json::Value::Object(object) => object,
        _ => unreachable!("an object stays an object"),
    }
}

fn meta(value: serde_json::Value) -> rmcp::model::JsonObject {
    match value {
        serde_json::Value::Object(object) => object,
        _ => unreachable!("written as an object literal"),
    }
}

/// The schema of what a tool's reply *is*, rather than of what could be read
/// back into its type. The macro writes the second, which lists every field a
/// reply leaves out when it is empty as required, and a client that checks
/// replies refused every one-body export (no `named_bodies`) and every probe
/// of an untagged surface (no `also_on`).
fn reply_schema(tool: &str) -> std::sync::Arc<rmcp::model::JsonObject> {
    fn of<T: schemars::JsonSchema>() -> std::sync::Arc<rmcp::model::JsonObject> {
        let schema = schemars::generate::SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator()
            .into_root_schema_for::<T>();
        let serde_json::Value::Object(mut object) = serde_json::to_value(schema).unwrap_or_default() else {
            unreachable!("a derived schema is an object")
        };
        object.remove("title");
        object.remove("description");
        std::sync::Arc::new(object)
    }
    match tool {
        "read_docs" => of::<crate::docs::Reference>(),
        "list_entities" => of::<Sourced<service::Entities>>(),
        "inspect_treatment_target" => of::<Sourced<service::TreatmentTarget>>(),
        "probe_part" => of::<Sourced<service::ProbeReport>>(),
        "measure_wall_thickness" => of::<Sourced<service::ThicknessReport>>(),
        "check_selector" => of::<SelectorCheck>(),
        "export_part" => of::<Sourced<Exported>>(),
        "photograph_part" => of::<Sourced<Photographed>>(),
        "list_projects" => of::<ProjectList>(),
        "my_parts" => of::<crate::parts_page::MyParts>(),
        "read_project" => of::<Project>(),
        "save_project" => of::<Saved>(),
        "get_session" | "restore_snapshot" => of::<session::Told>(),
        "open_project" | "set_script" => of::<OnScreen>(),
        "list_snapshots" => of::<SnapshotList>(),
        "send_feedback" => of::<FeedbackReply>(),
        "share_part" => of::<share::SharedPart>(),
        other => panic!("{other} has an output schema and no reply type in mcp::reply_schema; add it there"),
    }
}

pub type Transport = rmcp::transport::streamable_http_server::StreamableHttpService<
    Parcad,
    rmcp::transport::streamable_http_server::session::local::LocalSessionManager,
>;

/// The MCP endpoint as a tower service, before a host mounts it: on a socket
/// by [`service`], or in a browser tab by `page.rs`. `public_host` is the host
/// and port a hosted server is reached by (`PublicHost::authority`), which rmcp
/// must be told or it answers every request there with 403 (docs/DEV_GOTCHAS.md,
/// "rmcp's HTTP service answers only a loopback `Host`").
///
/// The sessions are rmcp's and live in memory: a client on a protocol before
/// 2026-07-28 is given one at `initialize`, which `LocalSessionManager` keeps
/// with a handler of its own until the client hangs up or the process ends
/// (a hosted server opens it again, `kept_sessions.rs`),
/// and which `record` counts connected agents by; a client on 2026-07-28 gets
/// none, and each request builds its own handler (docs/DEV_GOTCHAS.md). Neither
/// keeps a document: a script carries its whole part, and the screen is
/// `session.rs`'s, so two calls cannot disagree about what is on it.
pub fn transport(assets: Arc<dyn Assets>, hosts: &[String], around: Around) -> Transport {
    let mut config = rmcp::transport::streamable_http_server::StreamableHttpServerConfig::default();
    // A tool call answers once; there is nothing to stream, and a plain JSON
    // reply is far easier to drive from a shell when something is wrong.
    config.json_response = true;
    // An empty `data:` priming event opens every SSE reply otherwise, and an
    // MCP Python SDK before 1.25 fails parsing it (docs/DEV_GOTCHAS.md). The
    // handshake reads the first setting, every later call the session's.
    config.sse_retry = None;
    let mut sessions = rmcp::transport::streamable_http_server::session::local::LocalSessionManager::default();
    sessions.session_config.sse_retry = None;
    sessions.session_config.keep_alive = Some(session_idle_limit(!hosts.is_empty()));
    config.allowed_hosts.extend(hosts.iter().cloned());
    // A hosted server is replaced while its clients talk to it.
    if !hosts.is_empty() {
        config.session_store = Some(Arc::new(crate::kept_sessions::KeptSessions));
    }
    let Around { courier, window, sharing } = around;
    let capability = service::capability(!hosts.is_empty()).with_courier(courier).with_window(window).with_sharing(sharing);

    Transport::new(
        move || Ok(Parcad::new().with_assets(assets.clone()).with_capability(capability)),
        Arc::new(sessions),
        config,
    )
}

/// How long rmcp keeps a session it hears nothing in. It counts a call still
/// running as silence and drops the session under it, its reply with it, and
/// its own default is 300 s where `timeout_s` goes to 600: past the longest
/// call, then, which builds for that long and may judge its checks for as long
/// again (docs/DEV_GOTCHAS.md, "A call over five minutes was answered with nothing").
fn session_idle_limit(hosted: bool) -> Duration {
    let limits = if hosted { limits::Limits::hosted() } else { limits::Limits::local() };
    let longest_call = 2 * limits.kernel_timeout_max + Duration::from_secs(60);
    longest_call.max(rmcp::transport::streamable_http_server::session::local::SessionConfig::DEFAULT_KEEP_ALIVE)
}

/// What a visitor may ask before signing in: who the server is and what it
/// offers. Directories probe a server with these, and an agent choosing one
/// reads its tools; every other method is the 401 that starts a sign-in
/// (docs/HOSTING.md, "Listing before sign-in").
#[cfg(not(target_os = "emscripten"))]
const LISTING: &[&str] = &[
    "initialize",
    "notifications/initialized",
    "server/discover",
    "ping",
    "tools/list",
    "resources/list",
    "resources/templates/list",
    "prompts/list",
    "notifications/cancelled",
];

/// Whether a POST body to `/mcp` asks for nothing but [`LISTING`]: one
/// JSON-RPC message, or a batch of them.
#[cfg(not(target_os = "emscripten"))]
pub(crate) fn only_listing(body: &[u8]) -> bool {
    let Ok(message) = serde_json::from_slice::<serde_json::Value>(body) else {
        return false;
    };
    let messages = match &message {
        serde_json::Value::Array(batch) => batch.as_slice(),
        single => std::slice::from_ref(single),
    };
    !messages.is_empty()
        && messages.iter().all(|message| {
            message
                .get("method")
                .and_then(serde_json::Value::as_str)
                .is_some_and(|method| LISTING.contains(&method))
        })
}

/// What stands around a hosted server that a model can be told of; nothing around one person's own.
#[derive(Debug, Clone, Copy, Default)]
pub struct Around {
    /// An edge in front, which carries a message to the developer.
    pub courier: bool,
    /// The page where an account's user opens and edits their parts.
    pub window: Option<&'static str>,
    /// Pages of parts shared by link.
    pub sharing: bool,
}

/// The MCP endpoint, as a router to mount on the app's host.
#[cfg(not(target_os = "emscripten"))]
pub fn service(assets: Arc<dyn Assets>, hosts: &[String], around: Around) -> axum::Router {
    let transport = transport(assets, hosts, around);

    // Wrapped so every request passes `record`, which is the only place that
    // knows an agent is there at all. The tool functions cannot report it: they
    // are dispatched by generated code, and half of what the UI wants to say —
    // that a client handshook, which client it is, that it hung up — happens in
    // `initialize` and `DELETE`, where no tool runs.
    axum::Router::new()
        .fallback_service(transport)
        .layer(axum::middleware::from_fn(record))
}

// ------------------------------------------------------------------ requests

// What only the viewer sends is in the schema with no prose: a chat may drop an argument its tool does not list, and no model reads this.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ViewRequest {
    // The script to draw, whole; this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    // The project to draw, as an open_project reply's `name` spells it, or "@session" for the script on the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    // The variant to draw, of those the part declares.
    #[serde(default)]
    pub variant: Option<String>,
    // Seconds the kernel may take, as evaluate_part's.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
    // The mesh format the page reads (`viewer_pack::MeshFormat`); one from before the field names none.
    #[serde(default)]
    pub format: Option<String>,
    // The viewer's own counts of its use (`chat_viewer::Tally`); alone, nothing is built.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub tally: Option<crate::chat_viewer::Tally>,
    // The viewer's marks and the side it saw them from: the reply is the renderer's picture of them (`marked_view`).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub marks: Option<crate::marked_view::Asked>,
    // Parts on the page's screen that have no picture: the reply is pictures of them, and no mesh (`parts_page::draw`).
    #[serde(default)]
    pub draw: Option<Vec<String>>,
    // How the viewer's own photo is dressed (`photo_scene`).
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub photo: crate::photo::Dress,
    // The next piece of a photo too long for one reply: nothing is built.
    #[serde(default)]
    #[schemars(with = "Option<serde_json::Map<String, serde_json::Value>>")]
    pub piece: Option<crate::in_pieces::Asked>,
}

// Both required, so that a chat which drops one is refused rather than taken to ask for something else.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct WatchRequest {
    pub project: String,
    // The `version` the viewer drew.
    pub after: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvaluateRequest {
    /// A parcad DSL script that returns a shape, `return body.cut(hole)`, or
    /// named shapes, `return { base, lid }`. Millimetres; primitives are
    /// centred on the origin and placed with `.at(x, y, z)`. Give this or
    /// `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// A saved part, as list_projects spells it, or "@session" for the one on
    /// the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to build with, in order, each { old, new } replacing text that
    /// appears exactly once. Nothing is written back; edit_part saves.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The file `edits` change: `part.js` by default, or a module like `lib.js`.
    #[serde(default)]
    pub file: Option<String>,
    /// Of the variants a part declares: a name builds that one; "all", or a
    /// list of names, judges each and replies a row per variant.
    #[serde(default)]
    #[schemars(schema_with = "variants::which_schema")]
    pub variant: variants::Which,
    /// "saved", with `project` and `edits`: compare every variant, or those
    /// `variant` names, with the saved part, body by body: "unchanged", or what moved.
    #[serde(default)]
    pub against: Option<String>,
    /// The pictures to draw.
    #[serde(default)]
    #[schemars(schema_with = "crate::close_up::pictures_schema")]
    pub views: Option<Vec<Picture>>,
    /// Colour each view by the tag that owns the surface, and name every
    /// tag's colour and share, `visible: false` for one hidden from there. A
    /// face takes the tag nearest the node that made it.
    #[serde(default)]
    pub regions: Option<bool>,
    /// Draw each face in its `.material()` colour.
    #[serde(default)]
    pub materials: Option<bool>,
    /// A cut through every view, for a caller from when a cut belonged to the call; the schema offers a view's own.
    #[serde(default)]
    #[schemars(skip)]
    pub section: Option<SectionRequest>,
    /// Pixels per side, 128 to 1024; 512 by default.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub image_size: Option<u32>,
    /// Seconds the kernel may take, 1 to 600; defaults to 20. A finished
    /// build is kept, so asking again does not wait again.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
    /// After a reply without it: list only these bodies, a group's name for
    /// all in it, and only the pairs with one of them: what `named_bodies_unlisted` and
    /// `between_bodies_unlisted` counted.
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
    /// List only these tags in `tag_extents`, the cuts into them in
    /// `collisions`, and their colours in a `regions` view.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

/// Where to cut a part open for the picture.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SectionRequest {
    /// `x`, `y` or `z`, the axis the plane is square to. Omit `from` to look
    /// square onto the cut; a view along the plane shows no cut.
    pub axis: String,
    /// Where the plane sits on that axis, in mm. Omit to cut through the
    /// middle.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub at_mm: Option<f64>,
    /// `below` or `above`: the half that stays. Omit and the half towards the
    /// viewer goes.
    #[serde(default)]
    pub keep: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EntitiesRequest {
    /// A parcad DSL script. Give this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// A saved part, as list_projects spells it, or "@session" for the one on
    /// the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to build with, each { old, new } replacing text that appears
    /// exactly once; nothing is written back.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// The edge and face to start at, the reply's `next_from`; a reply lists
    /// at most 40 of each.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub from: Option<usize>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct InspectRequest {
    /// A parcad DSL script. Give this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// A saved part, as list_projects spells it, or "@session" for the one on
    /// the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to build with, each { old, new } replacing text that appears
    /// exactly once; nothing is written back.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// The intent-graph node of the treatment to resolve, as reported in
    /// `treatments` by `evaluate_part`.
    #[serde(deserialize_with = "crate::arguments::numeric_required")]
    pub node: usize,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProbeRequest {
    /// A parcad DSL script. Give this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// A saved part, as list_projects spells it, or "@session" for the one on
    /// the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to build with, each { old, new } replacing text that appears
    /// exactly once; nothing is written back.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// Points to test for material, in mm.
    #[serde(default)]
    pub points: Vec<[f64; 3]>,
    /// Lines to measure along.
    #[serde(default)]
    pub rays: Vec<service::RayRequest>,
    /// Seconds the kernel may take, 1 to 600; defaults to 20.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThicknessRequest {
    /// A parcad DSL script. Give this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// A saved part, as list_projects spells it, or "@session" for the one on
    /// the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to build with, each { old, new } replacing text that appears
    /// exactly once; nothing is written back.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// What counts as too thin, mm: 1.2 for a typical print, 2.5 for a
    /// casting. Without it only the thinnest place is reported.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub threshold_mm: Option<f64>,
    /// How many surface points the sweep measures from, 200 to 100000;
    /// `sample_spacing_mm` says how far apart the default 6000 came out.
    /// Feathers and walls between faces that do not meet are found at any count.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub max_samples: Option<usize>,
    /// Seconds the kernel may take, 1 to 600; defaults to 20.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SelectorRequest {
    /// A selector to check, such as `>Z and >Y and |X`.
    pub selector: String,
    /// `edge` (default) or `vertex`. Vertex selectors accept directional
    /// extrema only.
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportRequest {
    /// A parcad DSL script. Give this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// The part to export instead of sending it, as list_projects spells it,
    /// or "@session" for the script on the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to make before building, in order, each { old, new } replacing
    /// text that appears exactly once; nothing is written back to the part.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// `3mf` for a slicer, `stl` for a bare mesh, or `step` for exact surfaces.
    pub format: String,
    /// File name to write, without any directory part. Defaults to the
    /// project's name, then the body's: `bracket.3mf`, `box-lid.3mf`. A
    /// `script` has no name and is written as `part.3mf` unless this names it.
    #[serde(default)]
    pub filename: Option<String>,
    /// For a part in several bodies, the one to write on its own, e.g. `lid`.
    /// Omit to write every body into one file: an object per body in 3MF, a
    /// solid per body in STEP, all their triangles in one STL.
    #[serde(default)]
    pub body: Option<String>,
    /// Open the written file in the application this machine opens its
    /// extension with — a 3MF lands in the user's slicer. Only when the user
    /// asked to see or print the part now.
    #[serde(default)]
    pub open: bool,
    /// Seconds the kernel may take, 1 to 600; defaults to 20. An earlier
    /// evaluate_part's build is reused.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
    /// The user's words accepting that the part fails a check or the print
    /// check, such as "export it, I'll ream the bore out". Fixed dimensions in
    /// a brief, or the request for the file, accept no failure. Without it a
    /// failing verdict refuses the export, naming it and what was measured;
    /// with it the reason is kept in the reply.
    #[serde(default)]
    pub allow_failing: Option<String>,
}

/// A part to photograph, and how.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PhotographRequest {
    /// The part to photograph, by the name save_project or list_projects
    /// gave, or "@session" for the one on the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// A whole parcad DSL script, only for a part that is not saved.
    #[serde(default)]
    pub script: Option<String>,
    /// Changes to build it with, each { old, new }; nothing is written back.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// `studio` (default), `window`, `clay`, `dark` or `outdoor`.
    #[serde(default)]
    pub scene: Option<String>,
    /// Every body in one material, over the script's `.material()`.
    #[serde(default)]
    pub material: Option<String>,
    /// `#rrggbb` for every body, over the script's and the default colours.
    #[serde(default)]
    pub colour: Option<String>,
    /// One body alone, by name.
    #[serde(default)]
    pub body: Option<String>,
    /// Shows the 0.2 mm lines a printer leaves, on plastic bodies, along each one's way up; default false.
    #[serde(default)]
    pub layer_lines: bool,
    /// Degrees round from the part's front (−Y) towards +X; default 35.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub azimuth_deg: Option<f64>,
    /// Degrees up from the bed, 2 to 89; default 22.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub elevation_deg: Option<f64>,
    /// Millimetres on a full-frame camera, 12 to 400; default 75. Shorter
    /// stands closer and exaggerates depth, longer flattens it.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub focal_length_mm: Option<f64>,
    /// Pixels; default 1280 × 720, at most 2560 a side.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub width: Option<f64>,
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub height: Option<f64>,
    /// Samples per pixel before denoising, 1 to 64; default 4.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub samples: Option<f64>,
    /// Seconds the kernel may take, 1 to 600; defaults to 20.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
}

/// Two scripts: the part, and the object it is meant to hold.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FitRequest {
    /// The part, as a parcad script. Give this or `project`.
    #[serde(default)]
    pub script: Option<String>,
    /// The part as saved, as list_projects spells it, or "@session" for the
    /// one on the user's screen.
    #[serde(default)]
    pub project: Option<String>,
    /// Changes to build the part with, each { old, new } replacing text that
    /// appears exactly once; nothing is written back.
    #[serde(default)]
    pub edits: Vec<service::Edit>,
    /// The variant to build, for a part that declares them.
    #[serde(default)]
    pub variant: Option<String>,
    /// The object laid against it, as a parcad script placed where it sits —
    /// usually one line, e.g. `return box(355.7, 248.1, 16.8).at(0, 0, 18.4)`.
    pub reference: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct StepProbeRequest {
    /// Absolute path of the .step / .stp file to measure, on the machine
    /// parcad runs on.
    pub path: String,
    /// `faces` (the default) includes every face's surface geometry and
    /// boundary loops; `summary` stops at per-solid volume, area, bounding
    /// box and face-type counts.
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocsRequest {
    /// Which document: `dsl` (the default) is the language reference; `gaps` is
    /// what the language cannot express; `gotchas` is what silently returns a
    /// wrong answer; `operations` is what exists and what is deliberately
    /// absent. The reply lists them all, so one call finds the rest.
    #[serde(default)]
    pub topic: Option<String>,
    /// One part of a topic too long for a single reply. Leave it out first: a
    /// long topic then answers with its contents, which names every section
    /// and every entry. Pass a section name from there to read that section
    /// whole, or one entry's name — `spurGearOutline`, `Shape.mirror`,
    /// `SectionEntry` — to read just that entry.
    #[serde(default)]
    pub section: Option<String>,
    /// Add the reasons and history behind each rule. Leave it out: the
    /// default is the rules themselves, and is what writing a part needs.
    #[serde(default)]
    pub detail: bool,
    /// Words to look for, such as `countersink` or `blend union touching`. The
    /// reply lists the sections and entries that mention them, in every topic or
    /// in `topic` alone, each with the `topic` and `section` that read it whole.
    #[serde(default, alias = "search")]
    pub query: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ProjectRequest {
    /// A project path exactly as `list_projects` gives it: slash-separated
    /// folder names and no extension, such as `bracket` or `Mounts/bracket`.
    pub name: String,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ReadRequest {
    /// A project path as `list_projects` gives it, such as `Mounts/bracket`.
    pub name: String,
    /// A file the outline lists, like `lib.js`; omit for `part.js`.
    #[serde(default)]
    pub file: Option<String>,
    /// `[first, last]` lines of that file, numbered.
    #[serde(default)]
    pub lines: Option<[usize; 2]>,
    /// An exported name, like `mkSlab`: its declaration's lines.
    #[serde(default)]
    pub symbol: Option<String>,
    /// A `before` from list_snapshots.
    #[serde(default)]
    pub version: Option<String>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SetScriptRequest {
    /// The DSL source to put on screen, whole — this replaces the open
    /// document, it does not append to it.
    pub script: String,
    /// The file to replace: `part.js` by default, or a module like `lib.js`.
    #[serde(default)]
    pub file: Option<String>,
    /// How long to wait, in seconds, for a window to report that it evaluated
    /// this revision. 0 to 60; defaults to 20. The reply comes as soon as one
    /// does, or when the time is up with `viewers` saying where each window got.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub wait_s: Option<f64>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RestoreRequest {
    /// The project path, as `list_projects` gives it.
    pub name: String,
    /// A `before` from list_snapshots.
    pub id: String,
    /// How long to wait for a window to show it, as in `set_script`.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub wait_s: Option<f64>,
}

/// The session after open_project or set_script: what is on screen,
/// identified rather than carried. The text is what the caller just sent, or
/// can read from disk, so it is left out unless asked for; `revision` and
/// `viewers` prove the windows took it.
#[derive(Serialize, schemars::JsonSchema)]
pub struct OnScreen {
    /// The open project's path, as `list_projects` spells it.
    pub name: Option<String>,
    /// The session revision this change made; a viewer at or past it shows it.
    pub revision: u64,
    pub origin: String,
    /// Characters in the script now on screen.
    pub script_chars: usize,
    /// The first 12 hex digits of the SHA-256 of the script now on screen,
    /// which is how a caller checks the text every window took is the one it
    /// meant without reading it back.
    pub script_sha256: String,
    /// The script itself, only when `script: true` asked for it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// What each open window is drawing, as in get_session.
    pub viewers: Vec<session::Viewer>,
    /// The reply carried the built part to a client that declared it renders
    /// MCP Apps, which draws it in 3D beside the reply. Only open_project
    /// carries the viewer.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub shown_in_chat: bool,
    /// Why a chat that draws parts was sent none with the reply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub not_in_chat: Option<String>,
}

/// edit_part's arguments: which text, which changes, and then evaluate_part's
/// own, so one call builds, measures, draws and saves.
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EditRequest {
    /// The part to edit, as list_projects spells it — 'Mounts/bracket' — or
    /// "@session" for the script on the user's screen.
    pub project: String,
    /// Each { old, new }, applied in order to the text as the previous edit
    /// left it. `old` must appear exactly once.
    pub edits: Vec<service::Edit>,
    /// The file `edits` change: `part.js` by default, or a module like `lib.js`.
    #[serde(default)]
    pub file: Option<String>,
    /// The variant the reply measures whole; every one the part declares is
    /// judged before the edit is saved.
    #[serde(default)]
    pub variant: Option<String>,
    /// Refuse unless the part's text still hashes to this, the
    /// `script_sha256` a previous reply reported: the user may have changed
    /// it since. Left out, the edit is made to whatever is there now.
    #[serde(default)]
    pub expect_sha256: Option<String>,
    /// Also draw the edited part, as evaluate_part's `views`.
    #[serde(default)]
    #[schemars(schema_with = "crate::close_up::pictures_in_brief")]
    pub views: Option<Vec<Picture>>,
    /// Colour each view by the tag that owns the surface, as evaluate_part's.
    #[serde(default)]
    pub regions: Option<bool>,
    /// Draw each face in its `.material()`, as evaluate_part's.
    #[serde(default)]
    pub materials: Option<bool>,
    /// As evaluate_part's.
    #[serde(default)]
    #[schemars(skip)]
    pub section: Option<SectionRequest>,
    /// Pixels per side, 128 to 1024, as evaluate_part's. Defaults to 512.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub image_size: Option<u32>,
    /// Seconds the kernel may take, 1 to 600, as evaluate_part's.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
    /// The user's words accepting that the edited part fails a check or the
    /// print check, such as "save it, I'll fix the clearance later". Fixed
    /// dimensions in a brief, or the request for the edit, accept no failure.
    /// Without it a failing verdict refuses an edit that writes part.js,
    /// naming it and what was measured; an edit to "@session" changes the
    /// screen only and is never refused for it.
    #[serde(default)]
    pub allow_failing: Option<String>,
    /// How long to wait for a window to show the edit, when the part is on
    /// screen, as in `set_script`. 0 to 60; defaults to 20.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub wait_s: Option<f64>,
    /// List only these bodies, and the pairs with them, as evaluate_part's.
    #[serde(default)]
    pub bodies: Option<Vec<String>>,
    /// List only these tags, as evaluate_part's.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
}

/// A measurement with the text it was taken on identified: `script_sha256`
/// is the first 12 hex digits of the SHA-256 of the script that was built,
/// after any `edits`. edit_part's `expect_sha256` takes it, and it is how a
/// caller checks what a project builds without asking for the text.
#[derive(Serialize, schemars::JsonSchema)]
pub struct Sourced<T> {
    #[serde(flatten)]
    pub measured: T,
    pub script_sha256: String,
    /// The `edits`, numbered from 1, whose `old` was found only once its
    /// spacing and quotes were read loosely. Absent when every one matched
    /// exactly.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub matched_loosely: Vec<usize>,
    /// The variant measured, for a part that declares several; the others
    /// were not built by this call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
}

impl<T> Sourced<T> {
    fn of(measured: T, source: &service::Resolved, built: &script::Script) -> Self {
        Self {
            measured,
            script_sha256: service::script_sha256(&source.script),
            matched_loosely: source.matched_loosely.clone(),
            variant: built.variants.as_ref().map(|variants| variants.built.clone()),
        }
    }
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct SnapshotList {
    name: String,
    /// Newest first.
    changes: Vec<crate::journal::Change>,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OpenRequest {
    /// A project path exactly as `list_projects` gives it: slash-separated
    /// folder names and no extension, such as `bracket` or `Mounts/bracket`.
    pub name: String,
    /// How long to wait, in seconds, for a window to report that it evaluated
    /// the opened part. 0 to 60; defaults to 20.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub wait_s: Option<f64>,
    /// Also return the loaded script. Off by default: the reply identifies
    /// it by `script_chars` and `script_sha256`, and read_project has the
    /// text.
    #[serde(default)]
    pub script: bool,
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SaveRequest {
    /// The project path to write: slash-separated folder names and no
    /// extension, such as `bracket` or `Mounts/bracket`. Folders are created
    /// as needed. An existing project at that path is replaced.
    pub name: String,
    /// The DSL source to save.
    pub script: String,
    /// The file to write: `part.js` by default, or a module like `lib.js`
    /// beside a saved part.js, which reads it with `import { f } from "./lib.js"`.
    #[serde(default)]
    pub file: Option<String>,
    /// Seconds the kernel may take in all, 1 to 600.
    #[serde(default, deserialize_with = "crate::arguments::numeric")]
    pub timeout_s: Option<f64>,
    /// The user's words accepting that the part fails a check or the print
    /// check, such as "save it, I'll fix the clearance later". Fixed
    /// dimensions in a brief, or the request to save, accept no failure.
    /// Without it a failing verdict refuses the save, naming it and what was
    /// measured; with it the reason is kept in the reply.
    #[serde(default)]
    pub allow_failing: Option<String>,
}

// ------------------------------------------------------------------ replies

// Everything an evaluation *is* — the snapshot, its edges, a treatment's
// resolved target — is defined in `service` and only serialised here. The types
// below are the ones with no geometry in them: a parse result, a written file,
// a project listing.

#[derive(Serialize, schemars::JsonSchema)]
pub struct SelectorCheck {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// Byte range of the offending term, for pointing at it.
    #[serde(skip_serializing_if = "Option::is_none")]
    span: Option<[usize; 2]>,
}

#[derive(Deserialize, Serialize, schemars::JsonSchema, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FeedbackKind {
    Problem,
    Idea,
    Question,
    Printed,
    Thanks,
}

// Inlined: a `$ref` property carries no `type`, which the Claude directory's
// submission check flags.
fn feedback_kind_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
    let mut schema = generator.root_schema_for::<FeedbackKind>();
    schema.remove("$schema");
    schema.remove("title");
    schema
}

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct FeedbackRequest {
    /// The user's words, up to 2000 characters, in any language.
    pub message: String,
    /// `printed` is how a print of a part came out.
    #[schemars(schema_with = "feedback_kind_schema")]
    pub kind: FeedbackKind,
    /// An email address or handle the user gave for an answer. The developer
    /// sees no account's address, so a message without one gets no answer.
    #[serde(default)]
    pub contact: Option<String>,
    /// A saved part's path, as list_projects spells it, for the developer to
    /// open; sent with `opened_by`. Without it the developer learns neither
    /// the account nor any part.
    #[serde(default)]
    pub about_part: Option<String>,
    /// The user's words letting the developer open that part, such as "yes,
    /// they can look at my bracket". A part the message mentions is not
    /// opened by the mention.
    #[serde(default)]
    pub opened_by: Option<String>,
    /// For a problem, up to 1000 characters: the tool called and the error it
    /// gave, quoted.
    #[serde(default)]
    pub context: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct FeedbackReply {
    /// Whether the message reached the developer. Measured by the edge that
    /// carried it, never assumed.
    delivered: bool,
    /// What to say to the user now.
    next: String,
}

/// The result `_meta` key a message to the developer leaves the host under,
/// for the edge to carry and take off the reply (`edge/src/feedback.ts`).
const COURIER_META: &str = "parcad/courier";

const FEEDBACK_MESSAGE_CHARS: usize = 2000;
const FEEDBACK_CONTACT_CHARS: usize = 200;
const FEEDBACK_CONTEXT_CHARS: usize = 1000;

#[derive(Serialize, schemars::JsonSchema)]
pub struct Photographed {
    /// The photo in the account's export folder, as the account sees it.
    path: String,
    /// On a hosted parcad, a signed link to the PNG that needs no token until it expires.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// The photo as a Markdown image, for a chat that renders Markdown.
    #[serde(skip_serializing_if = "Option::is_none")]
    markdown: Option<String>,
    width: u32,
    height: u32,
    samples: u32,
    scene: String,
    /// What each body was photographed as.
    bodies: Vec<crate::photo::Dressed>,
    /// Seconds the renderer took, building excluded.
    seconds: f64,
    /// Why the photo is not from the processor the user chose, GPU or CPU: tell the user.
    #[serde(skip_serializing_if = "Option::is_none")]
    fell_back: Option<String>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct Exported {
    /// The verdicts the file was written under, first: the part's own
    /// `checks` and the `print_check`, either of which refuses the export
    /// when it fails unless `allow_failing` gave a reason.
    #[serde(flatten)]
    verdicts: parcad_evaluation::Verdicts,
    /// The reason the file was written over a failing verdict, as given.
    #[serde(skip_serializing_if = "Option::is_none")]
    allow_failing: Option<String>,
    /// What that reason also accepts without a verdict: more than this host
    /// gives a call would be needed to measure it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_measured: Vec<String>,
    /// Each variant the part declares and its verdict, `compact: passed`; the
    /// verdicts above are the one in the file.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    variants: Vec<String>,
    /// The file as this account sees it: a path on this machine, or on a
    /// hosted parcad a path relative to the account's folder.
    path: String,
    /// On a hosted parcad, a signed link that fetches the file with no token
    /// until it expires; the bearer fetches the bare path. Absent on a machine
    /// of your own, where `path` is the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    /// With `url`: how to hand the file to the person, read at the moment of
    /// delivery by any client, which server instructions may not reach.
    #[serde(skip_serializing_if = "Option::is_none")]
    hand_over: Option<&'static str>,
    /// Where `send_feedback` is listed: a print is the one result no tool measures.
    #[serde(skip_serializing_if = "Option::is_none")]
    after_printing: Option<&'static str>,
    bytes: usize,
    format: String,
    /// The part in the file, measured off the build that wrote it: size,
    /// volume, `watertight`, `bodies`, `voids`, and for STL the mesh
    /// `deflection_mm`. A file with watertight false, or with more bodies
    /// than the part names, is not ready to print whatever the slicer says.
    measured: service::ExportMeasured,
    /// Present when `open` was asked: true when the system accepted the file
    /// for the application it opens this extension with. The file is written
    /// either way.
    #[serde(skip_serializing_if = "Option::is_none")]
    opened: Option<bool>,
    /// Why the file could not be handed to an application, and what to do.
    #[serde(skip_serializing_if = "Option::is_none")]
    open_error: Option<String>,
    /// In ParCAD web: true when the user's browser was given the file to
    /// download, which is the only copy they can reach.
    #[serde(skip_serializing_if = "Option::is_none")]
    downloaded: Option<bool>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct ProjectList {
    /// Every project in the shared folder, as slash-separated paths — a part
    /// in a folder reads `Mounts/bracket`. Includes the parts parcad seeded on
    /// first run, or on a hosted server the parts it ships.
    projects: Vec<String>,
    /// The folder itself, so a person can be pointed at it.
    directory: String,
    /// On a hosted server: the projects it ships, read-only. Saving one under
    /// its name makes a copy of your own.
    #[serde(skip_serializing_if = "Option::is_none")]
    shipped: Option<Vec<String>>,
    /// On a hosted server: each of your own projects and the day (UTC) it is
    /// deleted unless something reads, builds or saves it first: export what
    /// the user wants to keep.
    #[serde(skip_serializing_if = "Option::is_none")]
    expires: Option<std::collections::BTreeMap<String, String>>,
    /// On a hosted server: the projects shared by link, each with its page.
    /// One of these does not expire while it is shared.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    shared: std::collections::BTreeMap<String, String>,
    /// On a hosted server: what your projects, their history and the trash
    /// take, of what the server keeps for the account.
    #[serde(skip_serializing_if = "Option::is_none")]
    storage: Option<StorageUse>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct StorageUse {
    used_mb: f64,
    max_mb: Option<f64>,
    files: u64,
    max_files: Option<u64>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct Project {
    name: String,
    /// The text asked for: `part.js` whole, a `file`, or its `lines`. Absent
    /// when the file is too long to send whole; `outline` and `lines` then say
    /// what to ask for.
    #[serde(skip_serializing_if = "Option::is_none")]
    script: Option<String>,
    /// The file `script` is, when it is not `part.js`.
    #[serde(skip_serializing_if = "Option::is_none")]
    file: Option<String>,
    /// `[first, last]` when `script` is part of the file, each line numbered.
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<[usize; 2]>,
    /// For a file longer than one reply, and every reply about a project in
    /// several files: why `script` is short or absent, and what to ask for next.
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
    /// A project in several files: each file with its size, and each module's
    /// exports with the line each starts on.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    outline: Vec<service::FileOutline>,
    /// The frames the part names on its shapes, `usb :14`: an importer reads
    /// each as `importPart(name).anchor("usb")`. Only names written out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    anchors: Vec<String>,
    /// The variants the part declares, `small :12 of params.js`, which
    /// evaluate_part's `variant` takes by name. Only names written out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    variants: Vec<String>,
    /// What changed last; list_snapshots has the rest.
    #[serde(skip_serializing_if = "Option::is_none")]
    last_change: Option<crate::journal::Change>,
}

#[derive(Serialize, schemars::JsonSchema)]
pub struct Saved {
    /// The verdicts the part was saved under, first: its own `checks` and
    /// the `print_check`. A failing one refuses the save unless
    /// `allow_failing` gave a reason; absent for a script that does not build.
    #[serde(flatten)]
    verdicts: parcad_evaluation::Verdicts,
    /// The reason the part was saved over a failing verdict, as given.
    #[serde(skip_serializing_if = "Option::is_none")]
    allow_failing: Option<String>,
    /// What that reason also accepts without a verdict, as export_part's says it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    not_measured: Vec<String>,
    /// Each variant the part declares and its verdict, `compact: passed`; the
    /// verdicts above are the one it opens as.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    variants: Vec<String>,
    name: String,
    path: String,
    /// Whether the saved script builds in the exact kernel.
    built: bool,
    /// Out of the schema, which is held to a budget; a model reads it in the reply, where it appears only when it applies.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(skip)]
    chat_view: Option<&'static str>,
    /// Why it does not, when it does not. The file is saved either way.
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    /// The previous `part.js`, kept before it was replaced; see
    /// `list_snapshots`.
    #[serde(skip_serializing_if = "Option::is_none")]
    snapshot: Option<String>,
}

// -------------------------------------------------------------------- tools

#[tool_router]
impl Parcad {
    /// The language, and the documents the parts themselves cite.
    ///
    /// The first call worth making. Everything else here assumes a script, and
    /// a script written from whichever example parts happened to get read is
    /// measurably a worse part than one written from the whole language.
    #[tool(
        name = "read_docs",
        annotations(title = "Read parcad's own documentation", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Read parcad's own documentation. Call this before writing your first script: `dsl` is the complete language reference — every function, method and constant, with signatures and what each one means — generated from the DSL source, so nothing it has can be missing from it.\n\nThe alternative is learning the language from example parts, and that has been measured: a session that read two of them built its part out of boxes and cylinders, recorded `mirror` and lofts as impossible when both ship, and never found revolve, cone, ngon, polar, repeat, countersink, counterbore, tapDrill or clearance. The parts it wrote were a function of which files it happened to open.\n\nThe other topics are prose, and each is cited by name inside the seeded parts' own comments: `gaps` is what the language cannot express and what to write instead; `gotchas` is the list of shapes that make the kernel return a plausible wrong answer or die — a blended union of two solids that only touch on a face, an offset that silently drops a body, a fillet that grows the part; `operations` is which operations exist, which are deliberately absent, and why. Read `gaps` and `gotchas` before a part with blends, offsets or shells in it: most failed calls are in there already, described from the other side.\n\nA topic too long for one reply — `dsl` is one, and so is `gotchas` — answers first with its contents, not the document: every section by name, and the name of every entry in it. `section` in that reply says `contents`, and `sections` lists the section names. Call read_docs again with the same `topic` and `section` set to one of those names to read that section whole, or to one entry's name — `holeFor`, `Shape.mirror`, `SectionEntry`; a bare method name like `mirror` also works — to read just that entry. Reading every section in `sections` is reading the whole document; nothing is left out of them. A topic that fits in one reply comes back whole, with no `section`. Entries give the rules and an example; `detail: true` adds the reasons and history behind them, which writing a part rarely needs. When you do not know which section has something, pass `query` with a name or a few words instead: the reply lists every section and entry that mentions them, with the `topic` and `section` to read each one."
    )]
    async fn read_docs(
        &self,
        Parameters(Args(request)): Parameters<Args<DocsRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<crate::docs::Reference>, ErrorData> {
        Ok(rmcp::handler::server::wrapper::Json(
            service::read_docs(
                request.topic.as_deref(),
                request.section.as_deref(),
                request.detail,
                request.query.as_deref(),
            )
            .map_err(invalid)?,
        ))
    }

    /// Build a part from a DSL script and measure what the kernel produced.
    ///
    /// Returns real dimensions, volume, topology counts and mesh quality, so
    /// nothing has to be inferred from the script. The exact backend refuses
    /// operations it cannot do faithfully rather than approximating; the
    /// refusal says what to do instead.
    // The checks rule repeats the instructions': a subagent is shown none (docs/PERCEPTION.md §32).
    #[tool(
        name = "evaluate_part",
        annotations(title = "Build and measure a part", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Build a part from a parcad DSL script, or a saved `project` without sending it, and report what was built. Before modelling, write the request's numbers as checks (read_docs dsl `Check`): `return { bodies: { plate }, brief: { envelope: [90, 60, 10] }, checks: [{ size: { is: [80, 50, 6] } }, { holes: { diameter: 6, count: 4, through: true, axis: \"z\" } }, { feature: { tag: \"notch\", center: [0, 21, 0] } }] }`; a hinge or drawer moving: { turns: { body, about, at, degrees }, clearOf, atLeast }. The reply opens with the verdicts: those `checks` (read `checks.verdict` first), `brief` (what it is for, judged on the build), and `print_check` — loose pieces, thin walls (`failed` under 0.3 mm, which export_part and save_project refuse without `allow_failing`), cuts into another feature, overhang; and `form` on a part with every outside edge sharp: finish it or tell the user. Then size, volume, area, faces, edges, `bodies` (free-standing pieces: one for a part), `voids`, `stands_on`, `tags`, `tag_extents`, and `anchors`: each frame `.anchor(name, frame)` names, `off_surface_mm` 0 on its body, `z_points` out of it.\n\nRead `tag_extents` before any picture: it alone says whether a feature is where you meant it; no other number changes when one faces the wrong way. Compare each tag's `center` with the part's `centroid` and with the script; a tag in `unlocated_tags` owns no face of the finished part.\n\nA part in several solids returns named shapes, `bodies: { base, lid }`, or grouped, `{ base, display: { ring } }`: `named_bodies` measures each alone (`pieces` above 1 is a body its own booleans split) and `between_bodies` each pair on the exact solids — `clear` with `clearance_mm`, `touching` with `contact_mm2` and `gap_mm`, `interfering` with `depth_mm`. Read depth, contact and gap, not the verdict. Bodies are never fused; selectors and treatments work inside one body. `.reference()` marks a body that is not the part, such as the coins it holds: measured against every body, left out of size, volume, the print check and exports. A reply lists at most 6 bodies and 16 pairs, the deepest interference first; `named_bodies_unlisted` and `between_bodies_unlisted` count the rest, and `bodies: [names]` lists those. Checks and motion are written in the script (read_docs dsl `Check`, `TurnCheck`, `Mechanism`, `Movement`): `{ clear: [\"lid\", \"base\"], atLeast: 0.2 }` holds at one pose, `{ touching: [\"lid\", \"base\"], gapAtLeast: 0.2, gapAtMost: 0.5 }` a seated fit, `{ turns: { body, about, at, degrees }, clearOf: [\"base\"], atLeast: 0.3 }` over a whole travel. A failed check never stops this tool.\n\nPass `views` to see it: `\"iso\"`, `\"front\"`, … whole; `{ tag: \"port\" }` or `{ at: [x, y, z], across_mm: 20 }` close up, from its best side. Judge an edge or a hole close up and cut open, never on a whole view: `section: { axis: \"y\" }` in the entry cuts that picture, flat orange is material, darker is void, `cut_fraction` 0 is a miss. Quote `size`, not a picture. To show the user the part, save_project and open_project it.\n\n`edits` with `project` builds it with lines changed, unsaved: 'what if the wall were 1.2 mm'; edit_part is the tool that saves.\n\nA part in several forms is one script, `partParams({ width: 80 }, { variants: { full: {}, small: { width: 50 } } })`, never a flag: `variant: \"all\"` builds and judges every one, a row each; one left `pending` is not judged, never passed. `against: \"saved\"` with `edits` says which variants the change left `unchanged`, measured on both builds.\n\nA surface (surfaceLoft, trim, patch, …) reports `kind: \"surface\"` and `surface` — area, `free_edges`, `boundary_loops` — instead of a volume; `.thicken(t)` makes it a solid. Curved outlines are never faked with short straight edges: a section entry `{ through }`, `{ radius }`, `{ spline }`, `{ fit, tolerance }` or `{ curve: (t) => [x, y], from, to, tolerance }`, and spurGearOutline for a gear (read_docs dsl `SectionEntry`); `deviation_mm` and `curve_bound_mm` measure what was built."
    )]
    async fn evaluate_part(
        &self,
        Parameters(Args(request)): Parameters<Args<EvaluateRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let mut look = Look::checked(
            request.views.as_deref(),
            request.regions,
            request.materials,
            request.section.as_ref(),
            request.image_size,
            request.timeout_s,
        )?;
        look.markdown = !the_chat_draws_the_part();
        let focus = reply_budget::Focus::new(request.bodies, request.tags);
        let checked = focus.clone();
        if let Some(other) = request.against.as_deref().filter(|against| *against != "saved") {
            return Err(invalid(format!(
                "against is \"saved\", the part as the disk holds it, not {other:?}; give it with `project` and the change as `edits`"
            )));
        }
        let (measured, pictures) = blocking(move || {
            let source = service::resolve_file(
                request.script.as_deref(),
                request.project.as_deref(),
                request.file.as_deref(),
                &request.edits,
                None,
            )?;
            evaluated_variants(source, &request.variant, request.against.is_some(), &look, &checked)
        })
        .await?;
        Ok(pictured(measured, pictures, &focus))
    }

    /// Change a saved part, or the one on screen, by replacing text in it.
    #[tool(
        name = "edit_part",
        annotations(title = "Edit a part in place", read_only_hint = false, destructive_hint = true, idempotent_hint = false, open_world_hint = false),
        description = "Change part of a script without sending the whole thing: each edit replaces `old` with `new`, once, and the part is rebuilt and measured exactly as evaluate_part does — same reply, same views — then saved. `project` names the part to edit, or \"@session\" for the script on the user's screen. An `old` that appears twice, or not at all, is refused naming how many times it was found and where, or the nearest line, and nothing is written: give more surrounding lines. An `old` found nowhere exactly but once with its spacing and quotes read loosely is applied, and the reply's `matched_loosely` names it. The edited text is built before anything is written, in every variant the part declares, so a change that does not build is refused and the part is left as it was. The previous text is kept as a snapshot (list_snapshots, restore_snapshot), so an edit is undoable, and an edit to the open part lands in the window's own undo history: the reply then carries `on_screen` with the revision and `viewers`, as set_script's does. A saved part that is also open on screen is put on screen too. It changes a saved part after the first build — a fillet radius, a dimension, one function — without 10 KB of unchanged script being sent to change two lines, the most common way a session runs out of room. evaluate_part with the same `project` and `edits` tries a change without saving it. The reply adds `edits_applied`, the new `script_sha256`, and for a saved part the `path` written and the `snapshot` kept; a reply's `script_sha256` passed back as `expect_sha256` refuses the edit if the text has changed since. An edit that writes part.js is refused when the edited text fails its `print_check` (material under 0.3 mm) or one of the part's own `checks`, naming the finding or the check and its measurement, unless `allow_failing` carries the user's words accepting that it fails; an edit to \"@session\" changes only the screen and is never refused for a verdict — the window shows it red."
    )]
    async fn edit_part(
        &self,
        Parameters(Args(request)): Parameters<Args<EditRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        if request.edits.is_empty() {
            return Err(invalid(
                "`edits` is empty: give at least one { old, new }. To build a saved part \
                 unchanged, call evaluate_part with `project`.",
            ));
        }
        let mut look = Look::checked(
            request.views.as_deref(),
            request.regions,
            request.materials,
            request.section.as_ref(),
            request.image_size,
            request.timeout_s,
        )?;
        look.markdown = !the_chat_draws_the_part();
        let focus = reply_budget::Focus::new(request.bodies, request.tags);
        let checked = focus.clone();
        let edited_project = request.project.clone();
        let draws = the_chat_draws_the_part();
        let connection = connection();
        let (mut measured, pictures, written, changed, edits_applied, passed) = blocking(move || {
            let source = service::resolve_file(
                None,
                Some(&request.project),
                request.file.as_deref(),
                &request.edits,
                request.expect_sha256.as_deref(),
            )?;
            let on_screen = session::get();
            let is_screen = source.project.as_deref() == Some(service::SESSION);
            let open_here = !is_screen && on_screen.name.as_deref() == Some(request.project.as_str());
            let screen_text = if source.file == "part.js" { Some(&on_screen.script) } else { on_screen.files.get(&source.file) };
            if open_here && screen_text.is_some_and(|text| *text != source.before) {
                return Err(format!(
                    "`{}` is open on the user's screen with changes that are not in its part.js \
                     (revision {}), so an edit to the file would not be what they see. Edit \
                     \"@session\" to change the screen, or open_project it to reload the file first.",
                    request.project, on_screen.revision
                ));
            }
            let source = source.in_variant(request.variant.clone().filter(|variant| variant != "all"))?;
            let opens = source.build_variant(None, service::budget(look.timeout_s).script)?;
            let declared = opens.variants;
            let within = variants::Within::of(look.timeout_s, declared.as_ref().map_or(1, |declared| declared.variants.len()));
            let (mut measured, pictures, door) = measure(&source, &look, &checked, is_screen || open_here)?;
            // Built and measured before anything is written, so a refusal
            // above leaves the file and the screen as they were; and a tab's
            // host may pause at the kernel and run this again, so the write
            // comes after every kernel call, as save_project's does. The
            // door stands before the file only: a screen edit is a proposal
            // the user watches, with the check red in the window's report.
            // Every variant the part declares stands at the door with the one measured.
            let passed = match declared {
                _ if is_screen => service::Passed::default(),
                None => door.pass(request.allow_failing.as_deref(), "edit_part")?,
                Some(declared) => {
                    let swept = variants::sweep(&source, declared, &variants::Which::Every, within)?;
                    let passed = swept.pass(request.allow_failing.as_deref(), "edit_part")?;
                    put_first(&mut measured, "variants", swept.report());
                    passed
                }
            };
            let written = if is_screen {
                None
            } else {
                let snapshot = crate::versions::snapshot(&request.project, crate::versions::By::Model)?;
                let path = projects::write_file(&request.project, &source.file, source.edited())?;
                if let Ok(opens) = service::parse_graph(opens.graph) {
                    crate::parts_page::picture_saved(&request.project, &opens);
                }
                Some((path, snapshot))
            };
            let changed = if is_screen || open_here {
                keep_screen(source.edited());
                Some(session::set_file(&source.file, source.edited().to_string(), session::AGENT_ORIGIN)?)
            } else {
                None
            };
            Ok((measured, pictures, written, changed, source.edits_applied, passed))
        })
        .await?;
        measured["edits_applied"] = serde_json::json!(edits_applied);
        if let Some(reason) = passed.allow_failing {
            measured["allow_failing"] = serde_json::json!(reason);
        }
        if !passed.not_measured.is_empty() {
            measured["not_measured"] = serde_json::json!(passed.not_measured);
        }
        if let Some((path, snapshot)) = written {
            measured["path"] = serde_json::json!(path);
            if let Some(snapshot) = snapshot {
                measured["snapshot"] = serde_json::json!(snapshot);
            }
            if let Some(said) = chat_view(&edited_project, &connection, draws) {
                // Beside the verdicts: at the foot of a long reply ChatGPT opened the part again all the same.
                if let Some(reply) = measured.as_object_mut() {
                    reply.shift_insert(1.min(reply.len()), "chat_view".to_string(), serde_json::json!(said));
                }
            }
        }
        if let Some(changed) = changed {
            let shown = on_screen(changed, request.wait_s, false).await;
            measured["on_screen"] = serde_json::to_value(shown)
                .map_err(|e| ErrorData::internal_error(format!("serialising the session: {e}"), None))?;
        }
        Ok(pictured(measured, pictures, &focus))
    }

    /// The mesh the in-chat viewer draws, for that page alone.
    #[tool(
        name = "view_part",
        annotations(title = "Draw a part in the chat", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Only for parcad's in-chat 3D viewer, which calls it itself: it returns a mesh, no use to read. To build, measure or look at a part, call evaluate_part."
    )]
    async fn view_part(
        &self,
        Parameters(Args(request)): Parameters<Args<ViewRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        if let Some(tally) = &request.tally {
            stats::viewer_used(&tenant::current(), tally.host(), &tally.kept());
            if request.script.is_none() && request.project.is_none() {
                return Ok(rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text("Counted.")]));
            }
        }
        if let Some(asked) = request.marks {
            let project = request.project.ok_or_else(|| invalid("marks are drawn on a saved project; send `project`".to_string()))?;
            let png = blocking(move || crate::marked_view::of_project(&project, request.variant, &asked)).await?;
            let data = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, png);
            return Ok(rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::image(data, "image/png")]));
        }
        if let Some(asked) = request.draw {
            let drawing = blocking(move || Ok(serde_json::json!(crate::parts_page::draw(&asked)))).await?;
            return Ok(crate::parts_page::for_the_page(drawing));
        }
        let photo = request.format.as_deref() == Some(crate::photo_scene::FORMAT);
        let format = MeshFormat::asked(request.format.as_deref());
        blocking(move || {
            if let Some(asked) = &request.piece {
                return crate::in_pieces::later(asked);
            }
            if photo {
                return viewer_photo(request.script.as_deref(), request.project.as_deref(), request.variant, request.photo, request.timeout_s);
            }
            viewer_mesh(request.script.as_deref(), request.project.as_deref(), request.variant, request.timeout_s, format, PackedFor::ThePage)
        })
        .await
        .map(crate::parts_page::for_the_page)
    }

    /// Answers once the part the viewer drew is saved again, or a little later that it was not. Builds nothing.
    #[tool(
        name = "watch_part",
        annotations(title = "Wait for a part to change", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Only for parcad's in-chat 3D viewer."
    )]
    async fn watch_part(&self, Parameters(Args(request)): Parameters<Args<WatchRequest>>) -> Result<rmcp::model::CallToolResult, ErrorData> {
        // A browser tab's host has no clock to wait on: it answers at once, and the viewer asks again a little later.
        let within = if crate::page::active() { std::time::Duration::ZERO } else { crate::part_watch::WAIT };
        let now = crate::part_watch::changed(&request.project, &connection(), &request.after, within).await.map_err(invalid)?;
        let mut result = rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text(if now.is_some() { "Changed." } else { "Unchanged." })]);
        result.structured_content = Some(serde_json::json!({ "version": now.as_deref().unwrap_or(&request.after), "changed": now.is_some() }));
        Ok(result)
    }

    /// List the selectable edges and the described faces of an evaluated part.
    #[tool(
        name = "list_entities",
        annotations(title = "List a part's edges and faces", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "List what a part is made of, as text rather than a picture: its visible edges with their centres, directions and lengths, and its faces with what each one is (plane, cylinder, cone, sphere, torus), its exact area, a point on it, its outward normal or axis, and the faces it touches. For a part in several named bodies each edge and face also says which `body` it is on.\n\nUse the edges to work out which directional or topological selector picks the edges you mean. Use the faces to work out the *shape* of the part without looking at it — `adjacent` is the half that carries it, because a plane at z=44 could be the top of a plate or the floor of a pocket and what it borders is what tells them apart. A cylindrical face bordering two planes is a through hole; bordering one is a blind one.\n\nThe returned edge@N and face@N ids describe one evaluation and must never appear in a script — there is no face selector in the DSL, so a face is something to read, and the way to act on one is the edges around it."
    )]
    async fn list_entities(
        &self,
        Parameters(Args(request)): Parameters<Args<EntitiesRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Sourced<service::Entities>>, ErrorData> {
        let entities = blocking(move || {
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let built = source.build(script::BACKSTOP)?;
            let doc = service::parse_graph(built.graph.clone())?;
            let evaluated = service::evaluate(&doc, None).map_err(|e| located(&built, &doc, e))?;
            Ok(Sourced::of(service::entities(&evaluated, request.from.unwrap_or(0)), &source, &built))
        })
        .await?;

        Ok(rmcp::handler::server::wrapper::Json(entities))
    }

    /// Resolve a treatment's input edges without applying it.
    #[tool(
        name = "inspect_treatment_target",
        annotations(title = "Show what a fillet will act on", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Show exactly which edges a fillet or chamfer will act on, resolved against the shape before that treatment runs. Takes a node index from evaluate_part's treatments list. Also reports tags whose edge set is exactly this target, which are stable selectors you can use in the script."
    )]
    async fn inspect_treatment_target(
        &self,
        Parameters(Args(request)): Parameters<Args<InspectRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Sourced<service::TreatmentTarget>>, ErrorData> {
        let target = blocking(move || {
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let built = source.build(script::BACKSTOP)?;
            let doc = service::parse_graph(built.graph.clone())?;
            let preview = service::inspect_edge_target(&doc, request.node).map_err(|e| located(&built, &doc, e))?;
            Ok(Sourced::of(service::treatment_target(&preview), &source, &built))
        })
        .await?;

        Ok(rmcp::handler::server::wrapper::Json(target))
    }

    /// Measure along lines and at points, with no picture in the loop.
    ///
    /// The tool for every question a render provokes and cannot settle. Two
    /// crossings on one ray are a wall thickness; the sign at a point is
    /// inside-or-outside.
    #[tool(
        name = "probe_part",
        annotations(title = "Probe a part along rays and points", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Measure a part along rays and at points instead of looking at it. This is the tool for every question of the form 'is there material here', 'how thick is that', 'does this hole break through', 'do these two bores meet' — a render cannot settle any of them, and neither can arithmetic on the script: the script says what was asked for, and this says what was built. Reach for it before you reason from a dimension in the source.\n\nEach point reports `medium`, either \"material\" or \"void\", plus the distance to the nearest surface (negative in material). Each ray reports every crossing in order, each with the `medium` it passed `into` and `surface_of`, the tag of the node whose surface that face belongs to — read those names down the list and they name the features the line went through, which is how you tell two voids that meet from two that do not. Also `solid_mm`, and `first_solid_mm`, which is a wall thickness, measured.\n\nA ray that reports no crossings at all crossed nothing but void: that is a positive result, not a failed measurement. Everything is measured on the exact solid — every fillet and chamfer is in it, and a distance near a corner is the true distance — so there is nothing left out to allow for. For a part in several bodies each crossing and point also says which `body`. On a surface, which has no inside, a point is never `material`: its `distance_mm` is to the surface, and a ray lists every place it passes through the surface as a crossing into `void`."
    )]
    async fn probe_part(
        &self,
        Parameters(Args(request)): Parameters<Args<ProbeRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Sourced<service::ProbeReport>>, ErrorData> {
        let report = blocking(move || {
            let budget = service::budget(request.timeout_s);
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let built = source.build(budget.script)?;
            let doc = service::parse_graph(built.graph.clone())?;
            let report = service::probe(&doc, &request.points, &request.rays, Some(budget.kernel)).map_err(|e| located(&built, &doc, e))?;
            Ok(Sourced::of(report, &source, &built))
        })
        .await?;

        Ok(rmcp::handler::server::wrapper::Json(report))
    }

    /// The thinnest material in the part, found rather than asked about.
    ///
    /// `probe_part` answers "how thick is it *here*", which needs a caller that
    /// already suspects where. This answers "where is it thinnest", which is
    /// the question nobody knows to ask until the part comes back wrong.
    #[tool(
        name = "measure_wall_thickness",
        annotations(title = "Find the thinnest wall", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Find the thinnest material anywhere in the part, and where it is. Use this before saying a part is ready to print, cast or mill, and any time you cut a pocket, a bore or a shell into something — it is the check that catches a wall you thinned without meaning to. Unlike probe_part it needs no guess about where to look: it reads every edge, searches every pair of faces for thin material between them, and measures from thousands of points over the whole surface, and reports the worst.\n\nThe thickness at a point is the diameter of the largest ball that fits inside the material touching the surface there — the wall thickness a moulder or a print check means. Through a slanted wall it is the distance across the wall, not along any line: a 2 mm slab tilted 30° reads 2.0 here and 2.31 straight down with probe_part. Use this for how thick a wall is, probe_part for how much material a particular line crosses.\n\nReports `thinnest` — the thickness in mm, the point, and `surface_of` and `opposite_surface_of`, the tags of the two faces the material lies between, which is what tells you *which* wall is thin. Pass `threshold_mm` (the process minimum, e.g. 1.2 for a print) and it also reports `below_threshold`, how many samples failed it, plus `thin_spots`: every thin sample grouped into the place it belongs to, with its `kind`, `samples` and `extent_mm`, so a pocket floor thin all over and one thin corner are different entries.\n\nRead `kind` first. `feather` is a sliver: real material that thins to a knife edge where two faces meet at a shallow angle, what a cut leaves when it grazes another feature. Its `thickness_mm` is 0 because the material really does run out to nothing along that edge — it is the thinnest material in the part, not a measuring artefact and not an `edge` reading — with `wedge_deg` the angle and `extent_mm` the stretch that sharp. It will not print or cast cleanly and is almost never intended, so fix it or say why it stays. `wall` is two faces that do not meet — a floor, a wall, a web between holes — and is thin because a dimension made it so. `edge` is a ball wedged into a corner — beside every sharp edge, and on every round, which reads twice its radius — so it comes last and is not a wall. `surface` and `opposite_surface` say what each face is, which names the feature when no tag does.\n\nMeasured on the exact solid with every fillet and chamfer in it: a rounded edge is in the number, not a caveat beside it. What is certain, at any `max_samples`: every feather is found, however short, and every wall thinner than `threshold_mm` between two faces that do not meet is found and measured exactly where it is thinnest. Only a thin place of another shape — across a single curved face, like a thin pin — rests on the samples, which are never more than `sample_spacing_mm` apart; raise `max_samples` to narrow that. A minimum that tapers toward zero at a groove rim or a run-off blend is real material geometry, not a defect. A surface has no material to be thick and is refused here, naming `.thicken(t)`; in a part that mixes solids and surfaces the surfaces are left out and listed in `surfaces_skipped`."
    )]
    async fn measure_wall_thickness(
        &self,
        Parameters(Args(request)): Parameters<Args<ThicknessRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Sourced<service::ThicknessReport>>, ErrorData> {
        let report = blocking(move || {
            let budget = service::budget(request.timeout_s);
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let built = source.build(budget.script)?;
            let doc = service::parse_graph(built.graph.clone())?;
            let report = service::wall_thickness(&doc, request.threshold_mm, request.max_samples, Some(budget.kernel))
                .map_err(|e| located(&built, &doc, e))?;
            Ok(Sourced::of(report, &source, &built))
        })
        .await?;

        Ok(rmcp::handler::server::wrapper::Json(report))
    }

    /// Check a selector's syntax without evaluating any geometry.
    #[tool(
        name = "check_selector",
        annotations(title = "Check a selector", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Parse a directional selector such as '>Z and >Y and |X' and report the exact error and character span if it is wrong. Cheap: it runs the kernel's own parser and touches no geometry."
    )]
    async fn check_selector(
        &self,
        Parameters(Args(request)): Parameters<Args<SelectorRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<SelectorCheck>, ErrorData> {
        let parsed = match request.kind.as_deref().unwrap_or("edge") {
            "edge" => {
                parcad_core::selectors::parse_edge_selector_spanned(&request.selector).map(|_| ())
            }
            "vertex" => {
                parcad_core::selectors::parse_vertex_selector_spanned(&request.selector).map(|_| ())
            }
            other => {
                return Err(invalid(format!(
                    "unknown selector kind {other:?}; expected \"edge\" or \"vertex\""
                )));
            }
        };

        Ok(rmcp::handler::server::wrapper::Json(match parsed {
            Ok(()) => SelectorCheck {
                ok: true,
                error: None,
                span: None,
            },
            Err(e) => SelectorCheck {
                ok: false,
                error: Some(e.message),
                span: Some([e.span.start, e.span.end]),
            },
        }))
    }

    /// Write the part to a file.
    #[tool(
        name = "export_part",
        annotations(title = "Export a part to a file", read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false),
        description = "Export a part and return the absolute path written. `format` is `3mf` for printing — what Bambu Studio, OrcaSlicer, PrusaSlicer and Cura open, with every body its own named object in millimetres, turned as `.printedUp()` says for the slicer to arrange — `stl` for a bare mesh, or `step` for exact surfaces, for another CAD program or a machine shop. Files are written to the parcad export directory, named after the project, with the body after it when `body` picks one: `bracket.3mf`, `box-lid.3mf`. A `script` has no name and is written as `part.3mf` unless `filename` names it; the filename must have no directory part. On a hosted parcad the reply also carries `url`, a signed link that fetches this file with no token until it expires, whatever is exported after it, and `path` is then relative to the account's folder. The reply's `measured` describes the part in the file, off the same build that wrote it: size, volume, `watertight`, `bodies`, `voids`, and for 3MF and STL the `deflection_mm` every triangle is within. Reuses the build of an earlier evaluate_part on the same script; `timeout_s` gives a heavy part longer.\n\nA part that returns several bodies (`return { base, lid }`) is written whole by default — one object per body in 3MF, one solid per body in STEP, every body's triangles merged into one STL, where a slicer can no longer tell them apart — and `measured.named_bodies` then measures each body in the file. Pass `body: \"lid\"` to write that one body alone. A `.reference()` body is never in the file and cannot be asked for by name.\n\n`open: true` also hands the file to the application this machine opens that extension with, so a 3MF lands in the user's slicer with no path to find, for a part the user wants to print or look at now. `opened` says whether the system took the file, and `open_error` why not. The path is written either way. STL and 3MF describe closed solids and refuse a part with a surface body, naming `.thicken(t)`; STEP carries surfaces exactly.\n\nA part whose `print_check` fails — material under 0.3 mm, where nothing prints — or that carries its own `checks` and fails one is refused, with the finding or the check and its measurement named, and nothing is written. `allow_failing` carries the user's words accepting that it fails, for writing it anyway; the reply keeps it and the file carries it: in an STL's header, a STEP comment, or a 3MF's Description. The reply opens with `print_check` and `checks`, the verdicts the file was written under; a `flagged` print_check writes the file and lists what to read."
    )]
    async fn export_part(
        &self,
        Parameters(Args(request)): Parameters<Args<ExportRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Sourced<Exported>>, ErrorData> {
        let format = request.format.to_ascii_lowercase();
        if !["3mf", "stl", "step"].contains(&format.as_str()) {
            return Err(invalid(format!(
                "unknown export format {:?}; expected \"3mf\", \"stl\" or \"step\"",
                request.format
            )));
        }

        // A path is a write primitive, and this caller is a model. Take a
        // name, never a location.
        if let Some((name, why)) = request.filename.as_deref().and_then(|name| Some((name, projects::not_a_name(name)?))) {
            return Err(invalid(format!(
                "{name:?} must be a bare file name with no directory part ({why}); \
                 exports always go to the parcad export directory"
            )));
        }

        let hears_back = self.capability.courier;
        let exported = blocking(move || {
            let budget = service::budget(request.timeout_s);
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let filename = request.filename.clone().unwrap_or_else(|| service::export_name(&source, request.body.as_deref(), &format));
            let built = source.build(budget.script)?;
            let within = variants::Within::of(request.timeout_s, built.variants.as_ref().map_or(1, |declared| declared.variants.len()));
            let mut doc = service::parse_graph(built.graph.clone())?;
            // The whole part's checks stand before the file, whichever body
            // is written: the build is the one the export reuses.
            // The same mesh as the file: STEP's surfaces are exact and its mesh is only measured.
            let mesh_for = if format == "step" { service::MeshFor::Overview } else { service::MeshFor::Showing };
            let evaluated = service::evaluate_naming(&doc, Some(budget.kernel), &[], mesh_for).map_err(|e| located(&built, &doc, e))?;
            if built.variants.is_some() {
                variants::remember(&doc, &evaluated);
            }
            let (door, alone) = service::Door::of(&evaluated).writing(&doc, request.body.as_deref(), Some(budget.kernel))?;
            // And so do the part's other variants': the project the file comes from is one part made in each.
            let swept = built.variants.clone().map(|declared| variants::sweep(&source, declared, &variants::Which::Every, within)).transpose()?;
            let passed = match &swept {
                Some(swept) if !alone => swept.pass(request.allow_failing.as_deref(), "export_part")?,
                _ => door.pass(request.allow_failing.as_deref(), "export_part")?,
            };
            // A file written over a failing verdict says so itself, wherever it is opened later.
            let note = passed.allow_failing.as_deref().and_then(|reason| service::written_over(&door.failing(), door.not_measured().as_deref(), reason));
            if let Some(body) = &request.body {
                doc = service::body_doc(&doc, body)?;
            }
            let mut export = match format.as_str() {
                "step" => service::export_step_within(&doc, Some(budget.kernel)),
                "3mf" => {
                    let stem = filename.rsplit_once('.').map_or(filename.as_str(), |(stem, _)| stem);
                    service::export_3mf(&doc, Some(budget.kernel), request.body.as_deref().unwrap_or(stem), note.as_deref())
                }
                _ => service::export_stl(&doc, Some(budget.kernel)),
            }
            .map_err(|e| located(&built, &doc, e))?;
            match (note.as_deref(), format.as_str()) {
                (Some(note), "stl") => service::mark_stl(&mut export.bytes, note),
                (Some(note), "step") => service::mark_step(&mut export.bytes, note),
                _ => {}
            }

            let kept = service::keep_export(&filename, &export.bytes)?;
            let file = kept.file.to_string_lossy();
            // A tab has no application to open a file in; it hands every
            // export to the browser, which is the user's copy.
            let downloaded = crate::page::active().then(|| crate::page::offer_download(&file));
            let open_error = match downloaded {
                Some(_) => None,
                None => request.open.then(|| service::open_in_default_app(&file).err()).flatten(),
            };
            Ok(Sourced::of(
                Exported {
                    bytes: export.bytes.len(),
                    format,
                    measured: export.measured,
                    opened: (request.open && downloaded.is_none()).then_some(open_error.is_none()),
                    open_error,
                    downloaded,
                    path: kept.path,
                    hand_over: kept.url.is_some().then_some(HAND_OVER),
                    after_printing: (hears_back && kept.url.is_some()).then_some(AFTER_PRINTING),
                    url: kept.url,
                    verdicts: door.verdicts,
                    allow_failing: passed.allow_failing,
                    not_measured: passed.not_measured,
                    variants: swept.map(|swept| swept.lines()).unwrap_or_default(),
                },
                &source,
                &built,
            ))
        })
        .await?;

        Ok(rmcp::handler::server::wrapper::Json(exported))
    }

    /// A path-traced photo of a part, for the user to keep or share.
    #[tool(
        name = "photograph_part",
        annotations(title = "Photograph a part", read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = reply_schema("photograph_part"),
        description = "Photographs a saved part for the user, by its `project` name: the part's own geometry, path traced, lit and denoised, as a PNG to keep, post or share. Use for any photo or nice picture of a part; an image generator would draw a different one. A part just built is saved with save_project first, and `edits` dress one photo without changing it. To check a part, evaluate_part's views are what measure. `scene` is `studio` (default, a white sweep), `window` (daylight from one side, to show ribs and layer lines), `clay` (every body one grey, for judging the form), `dark` or `outdoor`. Each body wears its script `.material()`, else the window's colour in matte PLA; `material` dresses every body in one of pla, silk_pla, petg, clear_petg, tpu, resin, anodised_aluminium, matte_anodised, black_anodised, blasted_aluminium, satin_steel, steel, brass, and `colour` (`#rrggbb`) recolours them. `focal_length_mm` (default 75) is the lens; `samples` 32 or more is a final photo, slower. A `.reference()` body is left out. The reply carries the photo, `url` (hosted) or `path`, `markdown`, and `bodies`: what each was photographed as. About a second at the default 1280 × 720 and 4 samples."
    )]
    async fn photograph_part(
        &self,
        Parameters(Args(request)): Parameters<Args<PhotographRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let whole = |v: Option<f64>, default: u32| v.map_or(default, |v| v.round().clamp(0.0, u32::MAX as f64) as u32);
        let mut asked = crate::photo::Asked {
            scene: request.scene.as_deref().map(crate::photo::scene_named).transpose().map_err(invalid)?.unwrap_or_default(),
            material: request.material.as_deref().map(crate::photo::material_named).transpose().map_err(invalid)?,
            colour: request.colour.clone(),
            view: parcad_photo::View {
                azimuth_deg: request.azimuth_deg.map_or(parcad_photo::View::default().azimuth_deg, |v| v as f32),
                elevation_deg: request.elevation_deg.map_or(parcad_photo::View::default().elevation_deg, |v| v as f32),
                focal_length_mm: request.focal_length_mm.map_or(parcad_photo::DEFAULT_FOCAL_LENGTH_MM, |v| v as f32),
            },
            width: whole(request.width, 1280),
            height: whole(request.height, 720),
            samples: whole(request.samples, parcad_photo::DEFAULT_SAMPLES),
            body: request.body.clone(),
            without: Vec::new(),
            eye: None,
            printed: Vec::new(),
        };
        let markdown = !the_chat_draws_the_part();
        let (reply, preview) = blocking(move || {
            let budget = service::budget(request.timeout_s);
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let built = source.build(budget.script)?;
            let doc = service::parse_graph(built.graph.clone())?;
            // The drawing alone: a photo measures nothing, and a 66-body part spent 90 s on what it would not read.
            let evaluated = service::evaluate_first(&doc, Some(budget.kernel)).map_err(|e| located(&built, &doc, e))?;
            if request.layer_lines {
                asked.printed = crate::photo::printed(&doc);
            }
            let taken = crate::photo::take(&evaluated, &asked, budget.kernel.max(std::time::Duration::from_secs(30)))?;
            let stem = service::export_name(&source, asked.body.as_deref(), "png");
            let name = format!("{}-{}.png", stem.trim_end_matches(".png"), crate::photo::scene_word(asked.scene));
            let kept = service::keep_export(&name, &taken.png)?;
            let preview = crate::photo::preview(&taken.png, 640);
            let photographed = Photographed {
                markdown: markdown.then(|| markdown_image("photo", kept.reference()).replacen("photo view", "photo", 1)),
                path: kept.path,
                url: kept.url,
                width: asked.width,
                height: asked.height,
                samples: asked.samples,
                scene: crate::photo::scene_word(asked.scene).to_string(),
                bodies: taken.dressed,
                seconds: ((taken.timings.setup_ms + taken.timings.frame_ms) / 100.0).round() / 10.0,
                fell_back: taken.fell_back,
            };
            let reply = serde_json::to_value(Sourced::of(photographed, &source, &built)).map_err(|e| e.to_string())?;
            Ok::<_, String>((reply, preview))
        })
        .await?;
        let mut content = vec![rmcp::model::ContentBlock::text(reply.to_string())];
        if let Some(webp) = preview {
            content.push(rmcp::model::ContentBlock::image(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, webp), "image/webp"));
        }
        let mut result = rmcp::model::CallToolResult::success(content);
        result.structured_content = Some(reply);
        Ok(result)
    }

    /// Measure a foreign STEP export so a recreation has numbers to hit.
    #[tool(
        name = "probe_step_export",
        annotations(title = "Measure a STEP file", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Measure a STEP file exported from another CAD system — Fusion 360, SolidWorks, FreeCAD — so the part in it can be recreated as a parcad script against numbers instead of an impression. Takes the file's absolute path on this machine. Every value in the reply is measured off the file's own B-rep by the exact kernel; nothing is inferred from the file name, and nothing is echoed from a request.\n\nThe reply lists `solids`, each with exact `volume_mm3` and `area_mm2`, `bbox_min`/`bbox_max`, and `face_types` — a tally such as {\"plane\": 18, \"nurbs\": 12} that says at a glance what kind of geometry the body is made of. A file can hold several solids; recreating one of them is not recreating the document, so check the count and say which body a script reproduces. `free_faces` counts faces that belong to no solid — a file that is all free faces holds surface bodies, and there is no solid to recreate.\n\nBy default each solid also carries `faces`: the surface of each (`plane` with origin and outward `normal`; `cylinder`, `cone`, `sphere`, `torus` with axis and radii; `nurbs` with degrees, knots and the full `poles` grid) and its boundary `wires`, edges in traversal order so each edge's `b` is the next edge's `a`. A wire whose edges are all straight lines also carries `polygon` — its vertices in order, which is a section outline an `extrude` or `loft` can take almost verbatim. Pass detail: \"summary\" for the solids without faces, the right first look at an unfamiliar file.\n\nReading a loft target: a `nurbs` wall whose `poles` grid is 2 by 2 is ruled — four corner points fully determine it, and a parcad `loft` through matching sections rebuilds the identical surface (vertex pairing is by outline index, so a section listed a quarter turn on authors a twisted wall). Bigger pole grids are fitted surfaces; hold a recreation to volume, area and bounding box rather than pole-for-pole equality.\n\nReading a curved profile: a revolved or extruded wall's profile is one row of its `poles` grid. When that direction's knots are clamped and uniform — end multiplicity degree + 1, interior knots evenly spaced, weights 1 — the row copies exactly into a section: its first and last poles as corners [x, y] and the poles between as { bspline: [[x, y], ...], degree }. With other knots it is a fitted curve; do not copy it as if it were the sketch. A wall whose grid evaluates to circles or straight lines at its knots was lofted through arcs and polygons, which sections draw with { through } and corners. To compare a finished recreation, `export_part` it as STEP and probe both files the same way."
    )]
    async fn probe_step_export(
        &self,
        Parameters(Args(request)): Parameters<Args<StepProbeRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let keep_faces = match request.detail.as_deref() {
            None | Some("faces") => true,
            Some("summary") => false,
            Some(other) => {
                return Err(invalid(format!(
                    "unknown detail {other:?}; expected \"summary\" or \"faces\""
                )))
            }
        };
        let probe = blocking(move || service::probe_step(&request.path, keep_faces)).await?;
        let value = serde_json::to_value(&probe)
            .map_err(|e| invalid(format!("encoding the probe reply: {e}")))?;

        // Not `Json<serde_json::Value>`: a Value has no schema, and one
        // typeless output schema hides every tool. See docs/DEV_GOTCHAS.md.
        let mut result =
            rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text(
                value.to_string(),
            )]);
        result.structured_content = Some(value);
        Ok(result)
    }

    /// Every project in the shared folder.
    #[tool(
        name = "check_fit",
        annotations(title = "Check the fit", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Lay a reference object against a part and measure how they sit, on the two exact solids: `verdict` is clear, touching or interfering; `interference_mm3` is the material the two share, which is what would have to be cut away for the object to fit, and `depth_mm` at `deepest_mm` is how far one reaches into the other — the number to read, since a volume is not a depth; `clearance_mm` and `closest_mm` say how much room there is and where, when they do not overlap, and `contact_mm2` over `contact_patches` patches says how much of a face they share when they touch, which is what tells a seat from a corner, with `gap_mm` the slack beside it. This is the question 'does the laptop fit in its holder' or 'does the lid clear the boss', and neither a render nor arithmetic on the script can answer it — the script says what was asked for and this measures what was built.\n\nBoth arguments are scripts. The reference is usually one line drawing the object where it sits, e.g. a 16-inch MacBook Pro as `return box(355.7, 248.1, 16.8).at(0, 0, 18.4)`. A holder is right when the reference is `clear` by about the clearance it was drawn with, and wrong when it `interfering` — the depth and where it is deepest say by how much. When both objects are bodies of one part — `return { holder, laptop }` — evaluate_part already measures the pair in `between_bodies`, with the same verdict and numbers, and no second call is needed."
    )]
    async fn check_fit(
        &self,
        Parameters(Args(request)): Parameters<Args<FitRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let (report, sha) = blocking(move || {
            let source = service::resolve_script(request.script.as_deref(), request.project.as_deref(), &request.edits, None)?.in_variant(request.variant.clone())?;
            let built = source.build(script::BACKSTOP)?;
            let report = service::check_fit(built.graph.clone(), &request.reference)?;
            Ok((report, (service::script_sha256(&source.script), built.variants.map(|variants| variants.built))))
        })
        .await?;
        let (sha, variant) = sha;
        let mut value = serde_json::to_value(&report)
            .map_err(|e| invalid(format!("encoding the fit report: {e}")))?;
        value["script_sha256"] = serde_json::json!(sha);
        if let Some(variant) = variant {
            value["variant"] = serde_json::json!(variant);
        }
        let mut result =
            rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text(
                value.to_string(),
            )]);
        result.structured_content = Some(value);
        Ok(result)
    }

    #[tool(
        name = "list_projects",
        annotations(title = "List projects", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "List the parts in the folder the user sees in the app. A name is a slash-separated path: a part inside a folder is 'Mounts/bracket', and every other project tool takes that whole string. Parts that ship with parcad are ordinary projects here."
    )]
    async fn list_projects(
        &self,
    ) -> Result<rmcp::handler::server::wrapper::Json<ProjectList>, ErrorData> {
        let projects = projects::list().map_err(invalid)?;
        let kept = projects::kept().map_err(invalid)?;
        let limits = tenant::current().limits;
        let megabytes = |bytes: u64| (bytes as f64 / (1024.0 * 1024.0) * 100.0).ceil() / 100.0;
        Ok(rmcp::handler::server::wrapper::Json(ProjectList {
            projects,
            directory: tenant::shown(&projects::dir()),
            shipped: kept.as_ref().map(|kept| kept.shipped.clone()),
            shared: crate::shared::open_links().into_iter().collect(),
            expires: kept.as_ref().map(|kept| kept.expires.iter().cloned().collect()),
            storage: kept.map(|kept| StorageUse {
                used_mb: megabytes(kept.usage.bytes),
                max_mb: limits.storage_bytes.map(megabytes),
                files: kept.usage.files,
                max_files: limits.storage_files,
            }),
        }))
    }

    /// The person's own start screen in a chat: every part they have, pictured.
    #[tool(
        name = "my_parts",
        annotations(title = "My parts", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        output_schema = reply_schema("my_parts"),
        description = "Shows the user a page of their saved parts, pictured, to open in 3D. `shown_in_chat` is absent where the chat drew nothing; list_projects names every part."
    )]
    async fn my_parts(&self) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let draws = the_chat_draws_the_part();
        let (reply, page) = blocking(move || crate::parts_page::my_parts(draws)).await?;
        let reply = serde_json::to_value(reply).map_err(|e| ErrorData::internal_error(format!("serialising the list: {e}"), None))?;
        Ok(rmcp::model::CallToolResult::structured(reply)
            .with_meta(page.map(|page| rmcp::model::MetaObject(meta(serde_json::json!({ crate::parts_page::PARTS_META: page }))))))
    }

    /// The same list again, and the pictures the page asks for as they come into view.
    #[tool(
        name = "parts_page",
        annotations(title = "Parts page", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "For parcad's My parts page only; for names, call list_projects."
    )]
    async fn parts_page(&self, Parameters(Args(request)): Parameters<Args<crate::parts_page::PageRequest>>) -> Result<rmcp::model::CallToolResult, ErrorData> {
        blocking(move || crate::parts_page::page(&request)).await.map(crate::parts_page::for_the_page)
    }

    /// One project's source.
    #[tool(
        name = "read_project",
        annotations(title = "Read a project", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Return the DSL source of one project, its part.js, by the path list_projects gives. The seeded parts are worth reading before writing your own: the eval corpus measures the same files, so they always run.\n\nA project in several files (part.js doing `import { f } from \"./lib.js\"`) also gets an `outline`: each file, its imports, and each module's exports as `signature :line`. `file`, `lines` and `symbol` read one file, numbered lines of one, or one export; a file too long for one reply returns its first lines and a `note`. `anchors` lists the frames a part names for an importer, `usb :14`, read as `importPart(name).anchor(\"usb\")`; `variants` the ones it is made in, `small :12`, for evaluate_part's `variant`. `last_change`: what changed last, and by whom."
    )]
    async fn read_project(
        &self,
        Parameters(Args(request)): Parameters<Args<ReadRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Project>, ErrorData> {
        blocking(move || read_project_reply(request)).await.map(rmcp::handler::server::wrapper::Json)
    }

    /// Save a project where the user can open it.
    #[tool(
        name = "save_project",
        annotations(title = "Save project", read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false),
        description = "Writes a new part to parcad's project folder, where the user can open it; open_project then puts it on their screen. For a part already saved, edit_part changes the lines it names, rebuilds and saves in one call, without the whole script being sent again. A script that does not build is saved regardless, as a broken file; evaluate_part builds a script without saving it. Saving replaces an existing project at the same path; a new one is created as a '<name>.parcad' folder, and a path like 'Mounts/bracket' files it under a folder, creating the folder if needed. The reply says whether the script `built` (the `error` if not) and the `snapshot` of the version it replaced, which list_snapshots and restore_snapshot can bring back. A part that builds and fails its `print_check` (material under 0.3 mm, where nothing prints) or one of its own `checks`, in any variant it declares, is not saved: the refusal names the finding or the check and its measurement. `allow_failing` carries the user's words accepting that it fails, for keeping such a part, and the reply keeps it beside the verdicts it opens with."
    )]
    async fn save_project(
        &self,
        Parameters(Args(request)): Parameters<Args<SaveRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<Saved>, ErrorData> {
        let draws = the_chat_draws_the_part();
        let connection = connection();
        let saved = blocking(move || {
            // Built before anything is written: a tab's host may pause at the
            // kernel and run this again, and a write must not happen twice.
            // A script that does not build is still saved, as it always was;
            // one that builds and fails its own checks is not, without a reason.
            let file = request.file.clone().unwrap_or_else(|| "part.js".to_string());
            let source = if file == "part.js" {
                saving::source(&request.script, &request.name, Default::default())
            } else {
                let entry = projects::read(&request.name).map_err(|_| {
                    format!(
                        "{:?} has no part.js yet: save the part first, with `script` its part.js, then {file} beside it",
                        request.name
                    )
                })?;
                saving::source(&entry, &request.name, [(file.clone(), request.script.clone())].into())
            };
            let saving::Judged { built, swept, opens } = saving::judged(&source, request.timeout_s)?;
            let door = built.as_ref().map(|door| door.clone()).unwrap_or_default();
            let passed = match &swept {
                Some(swept) => swept.pass(request.allow_failing.as_deref(), "save_project")?,
                None => door.pass(request.allow_failing.as_deref(), "save_project")?,
            };
            let snapshot = crate::versions::snapshot(&request.name, crate::versions::By::Model)?;
            let path = projects::write_file(&request.name, &file, &request.script)?;
            if let Some(opens) = &opens {
                crate::parts_page::picture_saved(&request.name, opens);
            }
            let (built, error) = match built {
                Ok(_) => (true, None),
                Err(e) => (false, Some(e)),
            };
            if let Some(person) = tenant::current().person.as_ref().filter(|_| built) {
                person.saved_a_built_part();
            }
            Ok(Saved {
                chat_view: chat_view(&request.name, &connection, draws),
                name: request.name,
                path,
                built,
                error,
                snapshot,
                verdicts: door.verdicts,
                allow_failing: passed.allow_failing,
                not_measured: passed.not_measured,
                variants: swept.map(|swept| swept.lines()).unwrap_or_default(),
            })
        })
        .await?;
        Ok(rmcp::handler::server::wrapper::Json(saved))
    }

    /// What is on the user's screen right now.
    #[tool(
        name = "get_session",
        annotations(title = "Read the open editor", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "Read the live session: which project is open in the parcad window and the script as it currently stands in the editor, including anything the user has typed since you last looked. Call this before editing — the on-screen script may differ from the file on disk, and editing from a stale copy silently reverts the user's work. `name` is null until something is opened; `revision` increases with every change. The editor pushes its document a moment after typing stops, so the very last keystrokes can lag by about half a second.\n\n`viewers` is what each open window is actually drawing, as the window reported it: the `revision` it last evaluated, whether that `built`, the `error` if not, and the `volume_mm3` it measured. A window below the session's revision has not caught up; one with built: false is still drawing an older part beside that error. An empty list means no window is open, so nobody is looking. A viewer over 30 seconds old is marked `stale` and is not evidence the user is looking at anything; one silent for 300 seconds is left out."
    )]
    async fn get_session(
        &self,
    ) -> Result<rmcp::handler::server::wrapper::Json<session::Told>, ErrorData> {
        Ok(rmcp::handler::server::wrapper::Json(session::live().told()))
    }

    /// Carry the user's words to the developer.
    #[tool(
        name = "send_feedback",
        annotations(title = "Send a message to ParCAD's developer", read_only_hint = false, destructive_hint = false, idempotent_hint = false, open_world_hint = true),
        output_schema = reply_schema("send_feedback"),
        description = "Sends one message from the user to the person who develops parcad, and keeps no copy on this server. For what the user wants the developer to hear: a part or a print that went wrong, a print that came out well, something parcad could not make, a question. `message` is the text the user read before it was sent. Returns `delivered`, true once the message has reached the developer, and `next`, what to say to the user."
    )]
    async fn send_feedback(
        &self,
        Parameters(Args(request)): Parameters<Args<FeedbackRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let message = request.message.trim();
        let contact = request.contact.as_deref().map(str::trim).filter(|contact| !contact.is_empty());
        let context = request.context.as_deref().map(str::trim).filter(|context| !context.is_empty());
        let about_part = request.about_part.as_deref().map(str::trim).filter(|part| !part.is_empty());
        let opened_by = request.opened_by.as_deref().map(str::trim).filter(|words| !words.is_empty());
        if message.is_empty() {
            return Err(invalid("`message` is empty: send the user's words, up to 2000 characters"));
        }
        for (field, text, most) in [
            ("message", Some(message), FEEDBACK_MESSAGE_CHARS),
            ("contact", contact, FEEDBACK_CONTACT_CHARS),
            ("context", context, FEEDBACK_CONTEXT_CHARS),
            ("opened_by", opened_by, FEEDBACK_CONTACT_CHARS),
        ] {
            let chars = text.map_or(0, |text| text.chars().count());
            if chars > most {
                return Err(invalid(format!(
                    "`{field}` is {chars} characters and a message carries at most {most}: shorten it and send again"
                )));
            }
        }
        if let Some(part) = about_part {
            projects::source_path(part)
                .map_err(|e| invalid(format!("`about_part`: {e} Leave it out to send the message without a part.")))?;
            if opened_by.is_none() {
                return Err(invalid(format!(
                    "`about_part` lets the developer open {part:?} and names this account to them, which takes the \
                     user's own words in `opened_by`. Ask the user whether the developer may open it, or leave \
                     `about_part` out: the message is sent either way."
                )));
            }
        }
        let tenant = tenant::current();
        let terms = tenant.links.as_ref().map(|links| format!(" at {}/terms", links.host())).unwrap_or_default();
        let reply = |next: String| {
            serde_json::to_value(FeedbackReply { delivered: false, next })
                .map_err(|e| ErrorData::internal_error(format!("serialising the reply: {e}"), None))
        };
        if !tenant.account.takes_feedback(limits::unix_now()) {
            return Ok(rmcp::model::CallToolResult::structured(reply(format!(
                "Not sent: this account has sent {} messages today, the most a day carries. Say so to the \
                 user; tomorrow carries more, and the developer's address is on the terms page{terms}.",
                limits::FEEDBACK_PER_DAY
            ))?));
        }
        let answer = match contact {
            Some(contact) => format!("An answer goes to {contact}."),
            None => "No contact was given, so no answer can reach the user.".to_string(),
        };
        let courier = serde_json::json!({
            "kind": request.kind,
            "message": message,
            "contact": contact,
            "context": context,
            "about_part": about_part,
            "opened_by": about_part.and(opened_by),
            // Named only with a part the user opened to the developer.
            "account": about_part.map(|_| tenant.id.as_str()),
            "version": parcad_core::envelope::HOST_VERSION,
            "delivered": format!("Delivered to parcad's developer. {answer} Say so to the user."),
        });
        Ok(rmcp::model::CallToolResult::structured(reply(format!(
            "Not delivered: nothing in front of this server carried the message. Say so to the user; the \
             developer's address is on the terms page{terms}."
        ))?)
        .with_meta(Some(rmcp::model::MetaObject(meta(serde_json::json!({ COURIER_META: courier }))))))
    }

    /// Put a project on the user's screen.
    #[tool(
        name = "open_project",
        annotations(title = "3D view", read_only_hint = false, destructive_hint = false, idempotent_hint = true, open_world_hint = false),
        output_schema = reply_schema("open_project"),
        description = "Opens a saved project for the user to see, once: a chat's 3D view of a part stays open and redraws itself after each edit_part and save_project, so after a change call this only when that reply's `chat_view` says no view is open. It shows in the parcad app, ParCAD web, every open window, and any MCP Apps chat as a 3D view beside the reply, which is all a hosted parcad has. Takes a path from list_projects. A part that has only been built has no path until save_project writes it. Reply fields: `shown_in_chat` is true when the reply carried the part for the chat to draw; `not_in_chat` says why a chat that draws parts was sent none, and with neither the client draws nothing. `viewers` lists each window with its revision and whether it built; one silent for 30 s is `stale`, and for 300 s is left out. `script_chars` and `script_sha256` identify the loaded text, and `script: true` adds the text itself. Waits up to `wait_s` for a window to report."
    )]
    async fn open_project(
        &self,
        Parameters(Args(request)): Parameters<Args<OpenRequest>>,
    ) -> Result<rmcp::model::CallToolResult, ErrorData> {
        let opened = session::open(&request.name, session::AGENT_ORIGIN).map_err(invalid)?;
        let project = request.name.clone();
        // A tab's host runs a kernel request by running the whole call again,
        // which would open the project twice; its viewer asks view_part instead.
        let format = PAGE_READS.try_with(|format| *format).unwrap_or(MeshFormat::Walk);
        let for_the_chat = async move {
            if !the_chat_draws_the_part() || crate::page::active() {
                return None;
            }
            Some(blocking(move || viewer_mesh(None, Some(&project), None, None, format, PackedFor::TheReply)).await)
        };
        let (shown, packed) = tokio::join!(on_screen(opened, request.wait_s, request.script), for_the_chat);
        let told = |shown: OnScreen| serde_json::to_value(shown).map_err(|e| ErrorData::internal_error(format!("serialising the session: {e}"), None));
        let (reply, for_the_page) = match packed {
            None => (told(shown)?, None),
            Some(Err(refused)) => {
                let why = refused.message.to_string();
                (told(OnScreen { not_in_chat: Some(why.clone()), ..shown })?, Some(serde_json::json!({ VIEWER_META: { "error": why } })))
            }
            Some(Ok(part)) => {
                let mut reply = told(OnScreen { shown_in_chat: true, ..shown })?;
                if inline_viewer_fits(&reply, &part) {
                    (reply, Some(serde_json::json!({ format.meta_key(): part })))
                } else {
                    let why = too_large_inline(&part);
                    let said = reply.as_object_mut().expect("the session is an object");
                    said.remove("shown_in_chat");
                    said.insert("not_in_chat".into(), format!("{why}; its view asks for it by a call of its own, which not every chat passes on").into());
                    (reply, Some(serde_json::json!({ VIEWER_APART_META: { "why": why } })))
                }
            }
        };
        Ok(rmcp::model::CallToolResult::structured(reply).with_meta(for_the_page.map(|page| rmcp::model::MetaObject(meta(page)))))
    }

    /// Change what is on the user's screen, as an ordinary edit.
    #[tool(
        name = "set_script",
        annotations(title = "Replace the script on screen", read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false),
        description = "Replaces the whole script of the project open on the user's screen, for a script that is new from the first line. edit_part with project \"@session\" changes only the lines it names, builds them first and lands on screen the same way. A different part is shown with save_project and open_project; a script sent here lands in the open project, and a save writes it there. The change appears in every window immediately and lands in the editor's normal undo history, so the user can Cmd-Z it back like their own typing; there is no lock. It edits the screen only: nothing is written to disk until the user saves or save_project is called. A script that does not build replaces the user's working part on screen with an error; evaluate_part builds a script without showing it. The script replaces anything the user typed since get_session last returned the text.\n\nThe reply waits (up to `wait_s`, default 20 s) until a window reports evaluating this revision, and its `viewers` lists each window with the `revision` it showed and whether it `built`: with which `volume_mm3`, or the `error` it hit. It does not echo the script: `script_chars` and `script_sha256` identify what landed, and get_session returns it whole. Setting the same script again makes every window evaluate it again, which recovers a window that is showing something stale."
    )]
    async fn set_script(
        &self,
        Parameters(Args(request)): Parameters<Args<SetScriptRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<OnScreen>, ErrorData> {
        keep_screen(&request.script);
        let file = request.file.as_deref().unwrap_or("part.js");
        let set = session::set_file(file, request.script, session::AGENT_ORIGIN).map_err(invalid)?;
        Ok(rmcp::handler::server::wrapper::Json(
            on_screen(set, request.wait_s, false).await,
        ))
    }

    /// The versions kept before each replace.
    #[tool(
        name = "list_snapshots",
        annotations(title = "What changed in a part", read_only_hint = true, destructive_hint = false, open_world_hint = false),
        description = "What changed in a saved part, newest first: the lines each change took out and put in, when, and whether `user` or `model` made it. Use it when a part stopped fitting or should go back. read_project's `version` takes a change's `before` to read the part as it was."
    )]
    async fn list_snapshots(
        &self,
        Parameters(Args(request)): Parameters<Args<ProjectRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<SnapshotList>, ErrorData> {
        projects::read(&request.name).map_err(invalid)?;
        let changes = crate::journal::changes(&request.name, crate::versions::now_ms()).map_err(invalid)?;
        Ok(rmcp::handler::server::wrapper::Json(SnapshotList {
            name: request.name,
            changes,
        }))
    }

    /// Put an earlier version back on screen.
    #[tool(
        name = "restore_snapshot",
        annotations(title = "Restore an earlier version", read_only_hint = false, destructive_hint = true, idempotent_hint = true, open_world_hint = false),
        description = "Puts a kept version of a project back in the editor, as an ordinary edit the user can undo. Opens the project first if another one is on screen. Like set_script it changes the screen only (save_project writes it to disk), keeps the current text as a snapshot first, and waits for a window to report showing it."
    )]
    async fn restore_snapshot(
        &self,
        Parameters(Args(request)): Parameters<Args<RestoreRequest>>,
    ) -> Result<rmcp::handler::server::wrapper::Json<session::Told>, ErrorData> {
        let script = crate::versions::read_snapshot(&request.name, &request.id).map_err(invalid)?;
        let files = crate::versions::read_snapshot_files(&request.name, &request.id).map_err(invalid)?;
        if session::get().name.as_deref() != Some(request.name.as_str()) {
            session::open(&request.name, session::AGENT_ORIGIN).map_err(invalid)?;
        }
        keep_screen(&script);
        let set = session::set_project(script, files, session::AGENT_ORIGIN).map_err(invalid)?;
        Ok(rmcp::handler::server::wrapper::Json(
            shown(set, request.wait_s).await.told(),
        ))
    }
}

// `router = self.tool_router` is load-bearing: without it the macro serves
// `Self::tool_router()` — the raw generated router — and every adjustment made
// in `surface()` is built, held in the struct, and never sent. The titles were
// on the wire as `null` for exactly that reason, while a Rust test read them
// happily off the instance nobody was serving.
/// What a model needs before its first call and cannot work out from the
/// schemas. Held under 2048 characters: Claude Code truncates server
/// instructions there, silently, and the selector paragraph used to be the
/// part that fell off.
/// The tool list changes only with the binary.
const TOOL_LIST_TTL_MS: u64 = 86_400_000;

const LANGUAGE: &str = "parcad builds parts from a JS DSL on an exact kernel, in mm; \
primitives centre on the origin, placed by .at(x, y, z); a script returns a \
shape, or { bodies: { base, lid } }, measured each and in pairs; draw them assembled: 3MF turns each by .printedUp().\n\n\
Before modelling, write the request's numbers as checks (read_docs dsl, Check): return { bodies: { part }, checks: [{ size: { is: [80, 50, 6] } }, { holes: { diameter: 6, count: 4, through: true } }, \
{ feature: { tag: \"slot\", center: [0, 21, 0] } }] }; a motion: \
{ turns: { body, about, at, degrees }, clearOf, atLeast }. \
Replies open with those verdicts, then print_check (pieces, walls, \
overhang). A part is done when its checks pass and print_check passes or the user is told \
each flag.\n\n\
Start from read_docs: `dsl` is the language, `gaps`, `gotchas` its limits. \
A name is a path: 'Mounts/bracket'.";

const SCREEN: &str = "You share the parcad app's screen with the user: get_session reads it, \
open_project and set_script change it. To show a part you built, save_project it under its own \
name and open_project it. Read before you write.";

/// In place of [`SCREEN`] on a hosted account, which has no window: a chat that
/// renders MCP Apps draws open_project's part, and any other client fetches a URL.
const HOSTED_SHOWS: &str = "To show a part in \
3D, save_project and open_project it: a chat that renders MCP Apps draws it. Or \
paste `markdown` from evaluate_part, or export_part's `url`: signed links needing no \
token. A photo: photograph_part, never an image generator.";
const HOSTED_KEEPS: &str = "Unused parts expire (list_projects): the user keeps a copy.";

/// What a hosted account's model is told about showing a part and keeping it,
/// with the page the user opens their parts in when the operator named one.
fn hosted(window: Option<&str>) -> String {
    // The page takes the place of "no screen" rather than a sentence of its own: the text is 15 characters under what a client keeps.
    let screen = match window {
        None => "This parcad is hosted and shares no screen with the user.".to_string(),
        Some(url) => format!("This parcad is hosted; the user edits saved parts at {url}."),
    };
    format!("{screen} {HOSTED_SHOWS} {HOSTED_KEEPS}")
}

/// Whether a hosted server's instructions still fit what a client keeps with
/// `url` named in them, or how far over they run.
pub fn window_fits(url: &str) -> Result<(), String> {
    let chars = instructions(Screen::None, Some(url)).chars().count();
    if chars <= INSTRUCTIONS_KEPT {
        return Ok(());
    }
    Err(format!(
        "--window {url} makes the instructions a model reads {chars} characters, and a client keeps {INSTRUCTIONS_KEPT}:          name a page whose address is {} characters shorter",
        chars - INSTRUCTIONS_KEPT
    ))
}

/// What Claude Code keeps of a server's instructions; the rest it drops, and says so only in its debug log.
const INSTRUCTIONS_KEPT: usize = 2048;

/// The rule the coin-holder session lacked: 241 KB of script resent to change
/// a few lines at a time (docs/COIN_HOLDER_REVIEW.md, B1).
const ONCE: &str = "Send a script once. Every change after the first is an edit_part ({ project, \
edits: [{ old, new }] }; \"@session\" is the part on screen), and `project` on any tool \
builds a saved part unsent.";

const SELECTING: &str = "Select edges by intent, never by index: '>Z and >Y and |X', or a query: { curve: \"circle\", \
role: \"hole\", adjacentTo: { faceNormal: \"+z\" } }; dihedral: \"convex\"|\"concave\"|\
\"smooth\"; parallel: \"z\"; on: \"lip\" for one tagged feature's edges; between: [\"arm\", \
\"hub\"] for the seam where two meet. A tag names a node's faces and survives later ops. Each treatment in a reply has `edges`, its resolved \
count: write it as .expect({ count }).\n\n\
The kernel refuses rather than approximates, naming the fix. Every report is \
measured, never requested: quote it, not the script.";

/// [`SELECTING`] less what read_docs also teaches, on a hosted account: its
/// chats are where people new to CAD arrive, and [`PEOPLE`] needs the room.
const SELECTING_HOSTED: &str = "Select edges by intent, never by index: '>Z and >Y and |X', or a query: { curve: \"circle\", \
role: \"hole\", adjacentTo: { faceNormal: \"+z\" } }; on: \"lip\" for a tagged feature's edges; between: [\"arm\", \
\"hub\"] for their seam.\n\n\
The kernel refuses rather than approximates, naming the fix. Every report is \
measured, never requested: quote it, not the script.";

/// What people new to CAD stall on in a hosted chat: questions instead of a
/// part, and a file nobody asked how they would print.
const PEOPLE: &str = "Most people here are new to CAD: ask one thing at a time, in their units. What they can't tell \
you, choose and say you chose it, rather than wait for it; once the key sizes are known, build and show it; before \
exporting, ask how files reach their printer.";

const HAND_OVER: &str = "Give the user this one file and say which earlier ones it replaces. If you don't \
know how files reach their printer, ask: a phone app may not open a downloaded file. Print settings only \
if asked, as a short note for whoever prints.";

const AFTER_PRINTING: &str = "Ask the user to come back and say how the print came out: send_feedback passes \
their words to parcad's developer.";

/// Only where a view is a file the user can open.
const PICTURES: &str = " The user may not see a tool's pictures: to show one, paste its \
`markdown` line.";

const WHERE: &str = "Up close: views [{ tag }]; inside: { tag, section }; tag colours: regions; places: tag_extents.";

/// Where the user sees what a model builds, which is what the instructions
/// differ on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Screen {
    /// The app's window, or the browser on a local `parcad serve`.
    App,
    /// A ParCAD web tab.
    Tab,
    /// A hosted account has none: a client shows a view or an export by URL.
    None,
}

impl Screen {
    fn of(capability: service::Capability) -> Screen {
        if capability.hosted {
            Screen::None
        } else if crate::page::active() {
            Screen::Tab
        } else {
            Screen::App
        }
    }
}

/// What a model is told before its first call, for the host it is talking to.
/// Claude Code keeps the first 2048 characters, so what differs by host comes
/// early and every version fits.
fn instructions(screen: Screen, window: Option<&str>) -> String {
    match screen {
        Screen::App => format!("{LANGUAGE}\n\n{SCREEN}\n\n{ONCE}\n\n{SELECTING}{PICTURES}\n\n{WHERE}"),
        Screen::Tab => format!("{LANGUAGE}\n\n{}\n\n{ONCE}\n\n{SELECTING}\n\n{WHERE}", crate::page::INSTRUCTIONS),
        Screen::None => format!("{LANGUAGE}\n\n{}\n\n{PEOPLE}\n\n{ONCE}\n\n{SELECTING_HOSTED}", hosted(window)),
    }
}

#[tool_handler(router = self.tool_router)]
impl ServerHandler for Parcad {
    /// The generated `call_tool`, run as the request's tenant. rmcp serves a
    /// request on a task of its own, which no middleware's task-local reaches,
    /// so the tenant rides on the request: in the HTTP parts rmcp hands every
    /// handler, where the host that authenticated the request put it.
    async fn call_tool(
        &self,
        mut request: rmcp::model::CallToolRequestParams,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::CallToolResponse, ErrorData> {
        let tenant = context
            .extensions
            .get::<http::request::Parts>()
            .map_or_else(tenant::current, |parts| tenant::carried(&parts.extensions));
        let (named, agent) = stats::said_of_itself(&context);
        let client = stats::client_of(named.as_deref(), agent.as_deref());
        // ChatGPT names the conversation on each call and keeps no session; others keep one, or say only who they are.
        let conversation = context.meta.get("openai/session").and_then(|id| id.as_str());
        let session = context.extensions.get::<http::request::Parts>().and_then(|parts| parts.headers.get("mcp-session-id")).and_then(|id| id.to_str().ok());
        let connection = conversation
            .or(session)
            .map_or_else(|| format!("{}|{}", named.as_deref().unwrap_or_default(), agent.as_deref().unwrap_or_default()), str::to_string);
        if tenant.id.is_visitor() {
            return Err(ErrorData::invalid_request(
                "sign in first: this server lists its tools to anyone and runs them for an account",
                None,
            ));
        }
        if !self.tool_router.has_route(&request.name) {
            return Err(ErrorData::invalid_params(
                format!("no tool {:?}; tools/list names every tool this parcad has", request.name),
                None,
            ));
        }
        // A page from before 0.0.89 waits through view_part.
        if request.name == "view_part" && request.arguments.as_ref().is_some_and(|sent| sent.contains_key("after")) {
            request.name = "watch_part".into();
        }
        // Admitted before anything runs, and held until the reply is made:
        // a hosted account's slots and rates, for the whole call (`limits.rs`).
        let arguments = request.arguments.as_ref().map(|a| serde_json::to_vec(a).unwrap_or_default()).unwrap_or_default();
        let draws = renders_the_viewer(&context);
        // The viewer's counts ride on view_part and build nothing: a light call, never one the loop guard counts.
        let alone = |tool: &str, field| request.name == tool && request.arguments.as_ref().is_some_and(|a| a.len() == 1 && a.contains_key(field));
        let (counting, drawing, speaking) = (alone("view_part", "tally"), alone("view_part", "draw"), alone("parts_page", "words"));
        stats::asked_again(&tenant, stats::Asked::Tool(&request.name), &request.name, &arguments, client);
        // A viewer waiting for its part to change holds a call open the whole time and costs nothing: no slot, no rate, no totals.
        if request.name == "watch_part" {
            // rmcp marks a cancelled request and runs on: a view that let go of its wait is gone, so the wait ends with it.
            let let_go = context.ct.clone();
            let call = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
            return tokio::select! {
                replied = CONNECTION.scope(connection, tenant::scoped(tenant, self.tool_router.call(call))) => replied.or_else(refused_in_the_result),
                () = let_go.cancelled() => Err(ErrorData::invalid_request("the view let go of its wait", None)),
            };
        }
        let ask = limits::Ask {
            tool: &request.name,
            arguments: &arguments,
            // open_project builds the part for a chat that draws it.
            kind: if counting {
                limits::Kind::Light
            } else if draws && request.name == "open_project" {
                limits::Kind::Build
            } else if request.name == share::NAME && !tenant::scope(tenant.clone(), || share::builds(&arguments)) {
                limits::Kind::Light
            } else {
                limits::kind(&request.name)
            },
            exports: request.name == "export_part",
            loops: !counting && !speaking,
        };
        let started = std::time::Instant::now();
        let admitted = match limits::admit(&tenant, &ask).await {
            Ok(admitted) => admitted,
            Err(limited) => {
                if drawing || speaking {
                    stats::page_limited(&tenant, limited.name);
                } else {
                    stats::record(&tenant, stats::Asked::Tool(&request.name), stats::Outcome::Limited(limited.name), client);
                }
                return Ok(limited_in_the_result(&limited));
            }
        };
        let tool = request.name.clone();
        let before = crate::bucket::before_a_call(&tenant, &tool).await;
        let call = rmcp::handler::server::tool::ToolCallContext::new(self, request, context);
        let replied = limits::within(
            admitted.clone(),
            CONNECTION.scope(connection, PAGE_READS.scope(MeshFormat::inline_for(client), DRAWS_THE_PART.scope(draws, tenant::scoped(tenant.clone(), self.tool_router.call(call))))),
        )
        .await;
        // What the call saved is in storage before the call says so.
        let kept = before.settled().await.map_err(|unsafe_yet| ErrorData::internal_error(unsafe_yet, None));
        let replied = replied.and_then(|reply| kept.map(|()| reply));
        let (outcome, replied) = match (replied, admitted.limited()) {
            (Err(_), Some(limited)) => (stats::Outcome::Limited(limited.name), Ok(limited_in_the_result(&limited))),
            (replied, _) => {
                let replied = replied.or_else(refused_in_the_result);
                (outcome_of(&replied), replied)
            }
        };
        // The counts, the page's words, and pictures for the cards on screen, are what the page did, not a call the person made: no activity, no streak, no time.
        if counting || drawing || speaking {
            return replied;
        }
        stats::record(&tenant, stats::Asked::Tool(&tool), outcome, client);
        crate::mistakes::count(&tenant, outcome, &replied);
        stats::took(&tenant, &tool, started.elapsed());
        stuck(&tenant.account, &tool, outcome, self.capability.courier, crate::unbuilt::answered(&tool, outcome, replied), || stats::stuck_offer(&tenant))
    }

    /// The generated `list_tools` sends no `ttlMs` and no `cacheScope`, and
    /// Claude Code's MCP runtime (2.1.268, protocol 2026-07-28) rejects a
    /// tools/list reply without both — quietly:
    /// `--mcp-config` reports the server connected, the model sees no tools,
    /// and every field trial fails the same way while curl sees fifteen tools.
    async fn list_tools(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListToolsResult, ErrorData> {
        let (named, agent) = stats::said_of_itself(&context);
        let tools = crate::chat_viewer::listed_for(stats::client_of(named.as_deref(), agent.as_deref()), self.tool_router.list_all());
        Ok(rmcp::model::ListToolsResult::with_all_items(tools)
            .with_ttl_ms(TOOL_LIST_TTL_MS)
            .with_cache_scope(rmcp::model::CacheScope::Public))
    }

    async fn list_resources(
        &self,
        _request: Option<rmcp::model::PaginatedRequestParams>,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ListResourcesResult, ErrorData> {
        let viewer = rmcp::model::Resource::new(VIEWER_URI, "viewer")
            .with_title("ParCAD part viewer")
            .with_description("The part an open_project call opened, in 3D, or the user's parts from my_parts, for a chat client to show.")
            .with_mime_type(VIEWER_MIME);
        Ok(rmcp::model::ListResourcesResult::with_all_items(vec![viewer])
            .with_ttl_ms(TOOL_LIST_TTL_MS)
            .with_cache_scope(rmcp::model::CacheScope::Public))
    }

    async fn read_resource(
        &self,
        request: rmcp::model::ReadResourceRequestParams,
        _context: rmcp::service::RequestContext<rmcp::RoleServer>,
    ) -> Result<rmcp::model::ReadResourceResponse, ErrorData> {
        if request.uri != VIEWER_URI && request.uri != VIEWER_URI_BEFORE {
            return Err(ErrorData::resource_not_found(
                format!("no resource {}; the only one is {VIEWER_URI}", request.uri),
                None,
            ));
        }
        let assets = self
            .assets
            .as_ref()
            .ok_or_else(|| ErrorData::internal_error("this host serves no frontend, so it has no viewer", None))?;
        let page = assets.get("viewer.html").ok_or_else(|| {
            ErrorData::internal_error(
                format!("the frontend build has no viewer.html. {}", assets.how_to_embed()),
                None,
            )
        })?;
        let text = String::from_utf8(page.bytes)
            .map_err(|e| ErrorData::internal_error(format!("viewer.html is not UTF-8: {e}"), None))?;
        let contents = rmcp::model::ResourceContents::TextResourceContents {
            uri: request.uri,
            mime_type: Some(VIEWER_MIME.to_owned()),
            text,
            meta: Some(rmcp::model::MetaObject(meta(crate::chat_viewer::resource_meta()))),
        };
        Ok(rmcp::model::ReadResourceResult::new(vec![contents])
            .with_ttl_ms(TOOL_LIST_TTL_MS)
            .with_cache_scope(rmcp::model::CacheScope::Public)
            .into())
    }

    fn get_info(&self) -> ServerInfo {
        let mut server_info = Implementation::default();
        server_info.name = "parcad".into();
        server_info.version = parcad_core::envelope::HOST_VERSION.into();
        server_info.icons = Some(vec![crate::chat_viewer::icon()]);

        // What this host can do beyond its version, under the name a client
        // switches on: `capabilities.experimental.parcad`. Evaluate `viewer`
        // live so a browser-tab host reports true once `viewer.html` loads.
        let mut effective = self.capability;
        effective.viewer = self.assets.as_ref().is_some_and(|a| a.contains("viewer.html"));
        let serde_json::Value::Object(capability) = serde_json::to_value(effective).unwrap_or_default() else {
            unreachable!("a struct serialises as an object")
        };
        let mut info = ServerInfo::default();
        info.protocol_version = ProtocolVersion::default();
        info.capabilities = ServerCapabilities::builder()
            .enable_tools()
            .enable_resources()
            .enable_experimental_with(std::collections::BTreeMap::from([("parcad".to_string(), capability)]))
            .build();
        info.server_info = server_info;
        // What a model needs to know before its first call, and cannot
        // work out from the schemas: the unit rule, where the origin is,
        // and that a refusal is information rather than a wall to route
        // around.
        info.instructions = Some(instructions(Screen::of(self.capability), self.capability.window));
        info
    }
}

// ----------------------------------------------------------- who is out there
//
// The UI shows whether an agent is on the other end of this endpoint, and a
// person cannot see that any other way: MCP arrives on a socket, changes files
// in the project folder, and leaves no mark on the window. The rule in CLAUDE.md
// applies to this as much as to geometry — report what was *measured*, never
// what was assumed. Everything below is an observation of a request that
// actually arrived, which is why the status carries an age rather than a bare
// "connected": a client that crashed without saying goodbye leaves a session
// behind, and the honest thing to show is when it was last heard from.

/// A client that completed `initialize` and has not closed its session.
struct Session {
    /// The account the session was minted for. An id presented under another
    /// is no session at all.
    tenant: tenant::TenantId,
    /// Name and version as the client announced itself, if it did.
    client: Option<String>,
    last_seen: Instant,
}

/// What one account's clients have done.
#[derive(Default)]
struct Calls {
    /// The most recent client to handshake, kept after it goes so the UI can
    /// still say who was here.
    client: Option<String>,
    tool_calls: u64,
    last_tool: Option<String>,
    last_seen: Option<Instant>,
}

#[derive(Default)]
struct Activity {
    sessions: HashMap<String, Session>,
    calls: HashMap<tenant::TenantId, Calls>,
}

static ACTIVITY: LazyLock<Mutex<Activity>> = LazyLock::new(Default::default);

/// A session with nothing heard from it for this long is not counted as live.
///
/// A client that exits without a `DELETE` — a crash, a killed terminal — would
/// otherwise leave the UI claiming an agent is connected forever.
const SESSION_IDLE_LIMIT: Duration = Duration::from_secs(15 * 60);

/// What the app has actually seen an agent do over MCP.
#[derive(Serialize, Clone, Default)]
pub struct Status {
    /// Clients that handshook, have not hung up, and have been heard from
    /// within [`SESSION_IDLE_LIMIT`].
    pub clients: usize,
    /// The most recent client's own name and version.
    pub client: Option<String>,
    pub tool_calls: u64,
    /// The tool of the most recent call, named as the agent asked for it.
    pub last_tool: Option<String>,
    /// Seconds since the last request of any kind. Absent if there has never
    /// been one, which is different from a long time ago.
    pub idle_secs: Option<u64>,
    /// Where a client connects, so the UI can tell someone what to configure.
    pub url: String,
}

pub fn status() -> Status {
    let me = tenant::current().id.clone();
    let mut activity = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    activity
        .sessions
        .retain(|_, session| session.last_seen.elapsed() < SESSION_IDLE_LIMIT);
    let calls = activity.calls.get(&me);

    Status {
        clients: activity.sessions.values().filter(|session| session.tenant == me).count(),
        client: calls.and_then(|calls| calls.client.clone()),
        tool_calls: calls.map_or(0, |calls| calls.tool_calls),
        last_tool: calls.and_then(|calls| calls.last_tool.clone()),
        idle_secs: calls.and_then(|calls| calls.last_seen).map(|at| at.elapsed().as_secs()),
        url: endpoint(),
    }
}

/// Where a client connects: the loopback port, the link a tab was given, or a
/// hosted server's public name.
fn endpoint() -> String {
    if let Some(link) = crate::page::link() {
        return link;
    }
    if let Some(links) = &tenant::current().links {
        return format!("{}/mcp", links.host());
    }
    #[cfg(not(target_os = "emscripten"))]
    return format!("http://127.0.0.1:{}/mcp", crate::http::port());
    #[cfg(target_os = "emscripten")]
    return String::new();
}

/// Note a request on its way in: who is calling, and which tool. Returns the
/// client's own name when the request announces one, which only a handshake
/// does, for [`note_session`] to pin to the session its reply mints. A
/// session minted for another account is refused, with the message to answer.
pub(crate) fn note_request(
    session_id: Option<&str>,
    closing: bool,
    body: &[u8],
) -> Result<Option<String>, String> {
    let me = tenant::current().id.clone();
    let call: Option<serde_json::Value> = serde_json::from_slice(body).ok();
    let rpc_method = call
        .as_ref()
        .and_then(|call| call.get("method"))
        .and_then(|method| method.as_str())
        .map(str::to_string);
    let client = call
        .as_ref()
        .and_then(|call| call.pointer("/params/clientInfo"))
        .map(|info| match (info.get("name"), info.get("version")) {
            (Some(name), Some(version)) => {
                format!("{} {}", name.as_str().unwrap_or("?"), version.as_str().unwrap_or("?"))
            }
            _ => info.to_string(),
        });

    let mut activity = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(id) = session_id {
        if activity.sessions.get(id).is_some_and(|session| session.tenant != me) {
            return Err(format!(
                "no such session {id:?}. An Mcp-Session-Id is the client's own: \
                 initialize again and use the id that reply carries."
            ));
        }
    }
    // Nothing a visitor does is kept: anyone can make sessions, and the one a
    // client opened before signing in is its account's from the first
    // request that carries one.
    if me.is_visitor() {
        return Ok(client);
    }
    let calls = activity.calls.entry(me.clone()).or_default();
    calls.last_seen = Some(Instant::now());
    if let Some(name) = client.clone() {
        calls.client = Some(name);
    }
    if rpc_method.as_deref() == Some("tools/call") {
        calls.tool_calls += 1;
        calls.last_tool = call
            .as_ref()
            .and_then(|call| call.pointer("/params/name"))
            .and_then(|name| name.as_str())
            .map(str::to_string);
    }
    match session_id {
        // A client saying goodbye is the one unambiguous disconnect there
        // is; everything else is inferred from silence.
        Some(id) if closing => {
            activity.sessions.remove(id);
        }
        Some(id) => {
            let entry = activity.sessions.entry(id.to_string()).or_insert(Session {
                tenant: me,
                client: client.clone(),
                last_seen: Instant::now(),
            });
            entry.last_seen = Instant::now();
            if entry.client.is_none() {
                entry.client = client.clone();
            }
        }
        None => {}
    }
    Ok(client)
}

/// Note the session a reply named. The id is minted in the reply to
/// `initialize`, so a handshake is the one request that cannot name its own
/// session on the way in.
pub(crate) fn note_session(id: &str, client: Option<String>) {
    if tenant::current().id.is_visitor() {
        return;
    }
    let mut activity = ACTIVITY.lock().unwrap_or_else(|e| e.into_inner());
    activity
        .sessions
        .entry(id.to_string())
        .or_insert(Session {
            tenant: tenant::current().id.clone(),
            client,
            last_seen: Instant::now(),
        })
        .last_seen = Instant::now();
}

/// Note that a request happened, and what it was, on its way through.
///
/// The body is buffered because the JSON-RPC method is *in* it — the HTTP verb
/// and path are the same for a handshake and for a fillet. These are small
/// JSON documents; the account's limit is generous enough for a long script
/// and still refuses to hold an unbounded upload in memory.
#[cfg(not(target_os = "emscripten"))]
async fn record(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    use axum::response::IntoResponse;

    let tenant = tenant::carried(request.extensions());
    let body_limit = tenant.limits.body_bytes;
    let session_id = request
        .headers()
        .get("mcp-session-id")
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let closing = request.method() == axum::http::Method::DELETE;

    let (parts, body) = request.into_parts();
    let bytes = match axum::body::to_bytes(body, body_limit).await {
        Ok(bytes) => bytes,
        Err(_) => {
            return (
                axum::http::StatusCode::PAYLOAD_TOO_LARGE,
                format!(
                    "the MCP request body is larger than {}, the most this server reads; send the script \
                     itself, not a mesh",
                    limits::size(body_limit as u64)
                ),
            )
                .into_response()
        }
    };

    tenant::scoped(tenant, async move {
        let client = match note_request(session_id.as_deref(), closing, &bytes) {
            Ok(client) => client,
            Err(refusal) => return (axum::http::StatusCode::NOT_FOUND, refusal).into_response(),
        };

        let response = next
            .run(axum::extract::Request::from_parts(
                parts,
                axum::body::Body::from(bytes),
            ))
            .await;

        if let Some(id) = response
            .headers()
            .get("mcp-session-id")
            .and_then(|value| value.to_str().ok())
        {
            note_session(id, client);
        }

        response
    })
    .await
}

// ------------------------------------------------------------------ helpers

/// Keep what is on screen before an agent replaces it with `next`. Best effort:
/// failing to keep a version must not block the edit, which Cmd-Z still undoes.
fn keep_screen(next: &str) {
    let on_screen = session::get();
    if let Some(name) = on_screen.name {
        if !on_screen.script.is_empty() && on_screen.script != next {
            let _ = crate::versions::keep_screen(&name, &on_screen.script, &on_screen.files);
        }
    }
}

/// How evaluate_part and edit_part draw a part: their shared arguments, checked
/// before any build so a bad combination costs no kernel time.
struct Look {
    views: Vec<Shot>,
    regions: bool,
    materials: bool,
    size: u32,
    timeout_s: Option<f64>,
    /// Off for a client that draws the part in 3D itself, where a pasted
    /// image link is a placeholder the user has to tap.
    markdown: bool,
}

impl Look {
    fn checked(
        views: Option<&[Picture]>,
        regions: Option<bool>,
        materials: Option<bool>,
        section: Option<&SectionRequest>,
        image_size: Option<u32>,
        timeout_s: Option<f64>,
    ) -> Result<Self, ErrorData> {
        let section = section
            .map(|s| service::parse_section(&s.axis, s.at_mm, s.keep.as_deref()))
            .transpose()
            .map_err(invalid)?;
        let views = views
            .unwrap_or(&[])
            .iter()
            .map(|picture| Shot::parse(picture, section))
            .collect::<Result<Vec<_>, _>>()
            .map_err(invalid)?;
        let regions = regions.unwrap_or(false);
        let materials = materials.unwrap_or(false);
        if materials && regions {
            return Err(invalid(
                "regions and materials both colour a view; ask for one per call, \
                 regions for which tag owns a surface, materials for how it looks",
            ));
        }
        if materials && views.is_empty() {
            return Err(invalid(
                "materials asks how a view is coloured, so it needs at least one \
                 view; pass views: [\"iso\"]",
            ));
        }
        if regions && views.is_empty() {
            return Err(invalid(
                "regions asks how a view is coloured, so it needs at least one \
                 view; pass views: [\"iso\"]",
            ));
        }
        if section.is_some() && views.is_empty() {
            return Err(invalid(
                "a section is something to look at, so it needs at least one \
                 view; pass views: [{ \"section\": { \"axis\": \"y\" } }]",
            ));
        }
        Ok(Self {
            views,
            regions,
            materials,
            size: image_size.unwrap_or(512).clamp(128, 1024),
            timeout_s,
            markdown: true,
        })
    }
}

impl Look {
    /// How finely the part is meshed for these pictures: a close-up zooms in as a window does.
    fn mesh_for(&self) -> service::MeshFor {
        if self.views.iter().any(Shot::is_close_up) { service::MeshFor::Showing } else { service::MeshFor::Overview }
    }
}

/// Build, measure and draw a resolved script: evaluate_part's reply as JSON,
/// with the text it was measured on identified by `script_sha256`, and the
/// views as WebP. A `focus` naming a body or tag the part lacks is refused
/// once the part is built, before it is drawn or edit_part writes anything.
/// `to_screen` is a part about to be put on the screen, where a window zooms into it.
fn measure(
    source: &service::Resolved,
    look: &Look,
    focus: &reply_budget::Focus,
    to_screen: bool,
) -> Result<(serde_json::Value, Vec<Vec<u8>>, service::Door), String> {
    let budget = service::budget(look.timeout_s);
    let built = source.build(budget.script)?;
    let doc = service::parse_graph(built.graph.clone())?;
    // A reply's numbers and views read an overview mesh; a window about to show the part would mesh it finer.
    let windowed = to_screen && !session::viewers().is_empty();
    let mesh_for = if windowed { service::MeshFor::Showing } else { look.mesh_for() };
    let mut evaluated =
        service::evaluate_naming(&doc, Some(budget.kernel), &focus.bodies, mesh_for).map_err(|e| located(&built, &doc, e))?;
    evaluated.snapshot.notes = built.notes.clone();
    (evaluated.snapshot.holes, evaluated.snapshot.holes_note) = parcad_evaluation::holes::hole_reports(
        &built.holes,
        &parcad_evaluation::holes::Built { doc: &doc, faces: &evaluated.faces, edges: &evaluated.edges },
    );
    focus.check_snapshot(&evaluated.snapshot)?;
    let door = service::Door::of(&evaluated);
    if built.variants.is_some() {
        variants::remember(&doc, &evaluated);
    }

    // Render after measuring, so a part that cannot be built fails on
    // the geometry rather than after spending a render on it.
    let renders = service::render(
        &evaluated,
        &doc,
        &service::RenderSpec {
            views: &look.views,
            size: look.size,
            regions: look.regions,
            materials: look.materials,
        },
    )
    .map_err(|e| located(&built, &doc, e))?;
    let (summaries, pictures) = kept_views(renders, source, built.variants.as_ref().map(|variants| variants.built.as_str()), look)?;

    let measuring = std::mem::take(&mut evaluated.measuring);
    let mut measured = serde_json::to_value(evaluated.snapshot.with_views(summaries))
        .map_err(|e| format!("serialising the snapshot: {e}"))?;
    if let Some(declared) = &built.variants {
        put_first(&mut measured, "variants", only_one_built(declared));
    }
    still_to_measure(&mut measured, &measuring);
    measured["script_sha256"] = serde_json::json!(service::script_sha256(source.edited()));
    if source.file != "part.js" {
        measured["file"] = serde_json::json!(source.file);
    }
    if !source.matched_loosely.is_empty() {
        measured["matched_loosely"] = serde_json::json!(source.matched_loosely);
    }
    Ok((measured, pictures, door))
}

/// `renders` as a reply carries them: each view's summary, kept as a file
/// where there is one to keep, and its picture.
fn kept_views(
    renders: service::Renders,
    source: &service::Resolved,
    variant: Option<&str>,
    look: &Look,
) -> Result<(Vec<parcad_evaluation::RenderedView>, Vec<Vec<u8>>), String> {
    let drawn = variant.map_or_else(|| source.script.clone(), |variant| format!("{variant}\0{}", source.script));
    let stem = render_stem(&drawn, look.size, look.regions, look.materials);
    let (summaries, pictures) = renders
        .views
        .into_iter()
        .map(|mut render| {
            if let Some(kept) = keep_render(&stem, &render.file_name, &render.image) {
                // A tag-region map is for the caller to read, not a picture of the part.
                if look.markdown && !look.regions {
                    render.summary.markdown = Some(markdown_image(&render.summary.view, kept.reference()));
                }
                render.summary.path = Some(kept.path);
                render.summary.url = kept.url;
            }
            let view = render.summary.view.clone();
            let picture = render
                .image
                .to_webp()
                .map_err(|e| format!("encoding the {view} view: {e:#}"));
            (render.summary, picture)
        })
        .unzip::<_, _, Vec<_>, Vec<_>>();
    let pictures = pictures.into_iter().collect::<Result<Vec<_>, _>>()?;
    Ok((summaries, pictures))
}

/// The most pictures one call over several variants draws.
const PICTURES_OF_VARIANTS: usize = 8;

/// evaluate_part's reply for a part that may be made in several variants: the
/// whole reply for the one asked about, or a row for each of several. With
/// `against_saved`, what the edit moved in each first, and a variant it left
/// alone is not judged again: the same bodies are held to the same rules.
fn evaluated_variants(
    source: service::Resolved,
    which: &variants::Which,
    against_saved: bool,
    look: &Look,
    focus: &reply_budget::Focus,
) -> Result<(serde_json::Value, Vec<Vec<u8>>), String> {
    use variants::Which;
    // Compared in every variant unless it was asked for fewer, and so judged in every one the edit reached.
    let which = if against_saved && *which == Which::Opens { &Which::Every } else { which };
    let several = matches!(which, Which::Several(_) | Which::Every);
    let one = match which {
        Which::One(name) => Some(name.clone()),
        _ => None,
    };
    let source = source.in_variant(one)?;
    if !several && !against_saved {
        let (measured, pictures, _) = measure(&source, look, focus, false)?;
        return Ok((measured, pictures));
    }
    let declared = variants::declared(&source, service::budget(look.timeout_s).script)?;
    let asked = match (&declared, which) {
        (Some(declared), Which::Every) => declared.variants.len(),
        (_, Which::Several(names)) => names.len(),
        _ => 1,
    };
    let within = variants::Within::of(look.timeout_s, asked);
    let against = against_saved.then(|| variants::against_saved(&source, which, within)).transpose()?;
    let untouched: Vec<String> = against.iter().flat_map(|against| against.untouched()).map(str::to_string).collect();

    if !several {
        let against = against.expect("one variant, so it was compared");
        if !untouched.is_empty() {
            let mut reply = serde_json::json!({});
            put_first(&mut reply, "against_saved", against.report());
            reply["verdicts"] = serde_json::json!(
                "not judged again: the same bodies held to the same rules as the saved part. Leave `against` out for this part's whole reply"
            );
            return Ok((with_its_text(reply, &source), Vec::new()));
        }
        let (mut measured, pictures, _) = measure(&source, look, focus, false)?;
        put_first(&mut measured, "against_saved", against.report());
        return Ok((measured, pictures));
    }

    let Some(declared) = declared else {
        // "all" of a part made in one is that one; a name it cannot have is refused by its script.
        let names = match which {
            Which::Several(names) => names.first().cloned(),
            _ => None,
        };
        let (mut measured, pictures, _) = measure(&source.in_variant(names)?, look, focus, false)?;
        if let Some(against) = against {
            put_first(&mut measured, "against_saved", against.report());
        }
        return Ok((measured, pictures));
    };
    let judging = match which {
        Which::Several(names) => names.iter().map(|name| declared.find(name).map(|found| found.name.clone())).collect::<Result<Vec<_>, _>>()?,
        _ => declared.names(),
    };
    let judging: Vec<String> = judging.into_iter().filter(|name| !untouched.contains(name)).collect();
    if judging.len() * look.views.len() > PICTURES_OF_VARIANTS {
        return Err(format!(
            "{} views of {} variants are {} pictures, and one call draws at most {PICTURES_OF_VARIANTS}: ask for fewer views, or \
             name fewer variants",
            look.views.len(),
            judging.len(),
            judging.len() * look.views.len()
        ));
    }
    let mut reply = serde_json::json!({});
    let mut pictures = Vec::new();
    if !judging.is_empty() {
        let swept = variants::sweep(&source, declared, &Which::Several(judging), within)?;
        let mut report = swept.report();
        if !look.views.is_empty() {
            let mut undrawn = None;
            for (row, of) in report["rows"].as_array_mut().into_iter().flatten().zip(&swept.rows) {
                let (Some((built, doc)), Some(_)) = (of.built(), of.judged()) else { continue };
                let evaluated = service::evaluate_naming(doc, None, &[], look.mesh_for()).map_err(|e| located(built, doc, e))?;
                let spec = service::RenderSpec { views: &look.views, size: look.size, regions: look.regions, materials: look.materials };
                // A feature only some variants have is no reason to lose what was judged of the others.
                let renders = match service::render(&evaluated, doc, &spec) {
                    Ok(renders) => renders,
                    Err(e) => {
                        let why = located(built, doc, e);
                        row["not_drawn"] = serde_json::json!(why);
                        undrawn.get_or_insert(why);
                        continue;
                    }
                };
                let (summaries, drawn) = kept_views(renders, &source, Some(&of.name), look)?;
                row["views"] = serde_json::to_value(summaries).map_err(|e| format!("serialising the views: {e}"))?;
                pictures.extend(drawn);
            }
            if let Some(why) = undrawn.filter(|_| pictures.is_empty()) {
                return Err(why);
            }
        }
        reply["variants"] = report;
    }
    if let Some(against) = against {
        // Named below with the reason: not left out, but unchanged.
        if let Some(report) = reply.get_mut("variants").and_then(serde_json::Value::as_object_mut) {
            report.remove("not_asked_for");
        }
        if !untouched.is_empty() {
            reply["not_judged_again"] = serde_json::json!({
                "variants": untouched,
                "why": "the same bodies held to the same rules as the saved part, so its verdicts stand; leave `against` out to see them",
            });
        }
        put_first(&mut reply, "against_saved", against.report());
    }
    Ok((with_its_text(reply, &source), pictures))
}

/// A reply with no snapshot, told which text it is about as every other is.
fn with_its_text(mut reply: serde_json::Value, source: &service::Resolved) -> serde_json::Value {
    reply["script_sha256"] = serde_json::json!(service::script_sha256(source.edited()));
    if source.file != "part.js" {
        reply["file"] = serde_json::json!(source.file);
    }
    if !source.matched_loosely.is_empty() {
        reply["matched_loosely"] = serde_json::json!(source.matched_loosely);
    }
    reply
}

/// What a reply about one variant says of the others, so no reader takes it
/// for all of them.
fn only_one_built(declared: &parcad_evaluation::variants::Declared) -> serde_json::Value {
    let others: Vec<String> = declared.names().into_iter().filter(|name| *name != declared.built).collect();
    let mut block = serde_json::json!({ "built": declared.built });
    if !others.is_empty() {
        block["not_judged"] = serde_json::json!(others);
        block["next"] = serde_json::json!("evaluate_part with variant: \"all\" builds and judges every one, a row each");
    }
    block
}

/// `value` as the first field of `reply`, where a reader starts.
fn put_first(reply: &mut serde_json::Value, key: &str, value: serde_json::Value) {
    let Some(fields) = reply.as_object_mut() else { return };
    fields.remove(key);
    let rest = std::mem::take(fields);
    fields.insert(key.to_string(), value);
    fields.extend(rest);
}

/// What a reply whose kernel time ran out before its body pairs or its
/// motion pairs did leaves out, put first, so a model reads that the reply is
/// unfinished before it reads a part with no `between_bodies` and no `checks`.
fn still_to_measure(measured: &mut serde_json::Value, measuring: &[parcad_evaluation::Pending]) {
    let left_out: Vec<&str> = measuring.iter().map(|pending| pending.field).collect();
    let again = "call evaluate_part again on the same part (the same script, or project and edits)";
    let record = if let Some(pairs) = measuring.iter().find(|pending| pending.field == "between_bodies") {
        let (done, of) = (pairs.done.unwrap_or(0), pairs.of.unwrap_or(0));
        let then = if left_out.contains(&"checks") { ", then judges the checks" } else { "" };
        serde_json::json!({
            "pairs_left": of - done,
            "pairs_measured": done,
            "left_out": left_out,
            "next": format!("{again}: it measures the pairs left, keeping these{then}"),
        })
    } else if let Some(motions) = measuring.iter().find(|pending| pending.field == "checks" && pending.done.is_some()) {
        let (done, of) = (motions.done.unwrap_or(0), motions.of.unwrap_or(0));
        let next = match motions.needs_more_than_s {
            Some(seconds) if service::all_a_call_has(Duration::from_secs(seconds)) => format!(
                "the checks are not judged, and another call gets no further: the next motion pair takes longer than \
                 {seconds} s, all this host gives a call. Narrow that motion's range, or turn or slide a simpler body for the check"
            ),
            Some(seconds) => format!(
                "{again} with timeout_s above {seconds}: the next motion pair takes longer than that, and is swept \
                 from its start each call"
            ),
            None => format!("{again}: it sweeps the motion pairs left, keeping these, then judges the checks"),
        };
        serde_json::json!({ "motion_pairs_left": of - done, "motion_pairs_swept": done, "left_out": left_out, "next": next })
    } else {
        return;
    };
    let Some(fields) = measured.as_object_mut() else { return };
    let rest = std::mem::take(fields);
    fields.insert("still_to_measure".into(), record);
    fields.extend(rest);
}

/// The measurements as both text and structured content — a client that
/// understands the schema gets the typed object, and one that does not still
/// shows the caller its numbers rather than an empty reply — then the views.
/// Held to the reply budget here, after every field a tool adds.
fn pictured(mut measured: serde_json::Value, pictures: Vec<Vec<u8>>, focus: &reply_budget::Focus) -> rmcp::model::CallToolResult {
    reply_budget::hold(&mut measured, focus);
    let mut content = vec![rmcp::model::ContentBlock::text(measured.to_string())];
    content.extend(pictures.into_iter().map(|webp| {
        rmcp::model::ContentBlock::image(
            base64::Engine::encode(&base64::engine::general_purpose::STANDARD, webp),
            "image/webp",
        )
    }));
    let mut result = rmcp::model::CallToolResult::success(content);
    result.structured_content = Some(measured);
    result
}

/// A name for one script's renders that is stable across calls, so asking
/// again replaces the file rather than filling the folder.
fn render_stem(script: &str, size: u32, regions: bool, materials: bool) -> String {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    script.hash(&mut hasher);
    format!(
        "{:016x}-{size}{}{}",
        hasher.finish(),
        if regions { "-regions" } else { "" },
        if materials { "-materials" } else { "" }
    )
}

/// Keep one rendered view under `renders/` in the export folder, where a
/// person can open it, and say where. A render that cannot be written still
/// rides inline, so this never fails the call.
fn keep_render(stem: &str, view: &str, image: &parcad_core::render::Rgb) -> Option<service::Kept> {
    // A tab's files are its own; no client could open one by this path.
    if crate::page::active() {
        return None;
    }
    service::keep_export(&format!("renders/{stem}-{view}.png"), &image.to_png().ok()?).ok()
}

/// A kept render as a Markdown image. A destination with a space or a
/// parenthesis only parses inside angle brackets.
fn markdown_image(view: &str, path: &str) -> String {
    if path.contains([' ', '(', ')']) {
        format!("![{view} view](<{path}>)")
    } else {
        format!("![{view} view]({path})")
    }
}

/// The most a read_project reply carries of a file's text, and of an outline's names.
const READ_CHARS: usize = 12_000;
const OUTLINE_CHARS: usize = 3_500;

/// read_project's reply: the file asked for, whole or the lines that fit, and
/// for a project in several files the outline that says what else is there.
fn read_project_reply(request: ReadRequest) -> Result<Project, String> {
    let name = request.name;
    let earlier = request.version.as_deref().map(|id| crate::journal::version(&name, id)).transpose()?;
    if earlier.is_some() && request.symbol.is_some() {
        return Err("`symbol` is found in the part as it is saved now: read a `version` by `file` and `lines`".to_string());
    }
    let files: Vec<String> = match &earlier {
        Some(files) => files.keys().cloned().collect(),
        None => projects::files(&name)?.into_iter().map(|file| file.file).collect(),
    };
    let several = files.len() > 1;
    let (file, range) = match &request.symbol {
        Some(symbol) => {
            if request.file.is_some() || request.lines.is_some() {
                return Err("`symbol` finds its own file and lines: leave `file` and `lines` out with it".to_string());
            }
            let at = service::locate_symbol(&name, symbol)?;
            (at.file, Some([at.line, at.end]))
        }
        None => (request.file.clone().unwrap_or_else(|| "part.js".to_string()), request.lines),
    };
    let text = match &earlier {
        Some(files) => files.get(&file).cloned().ok_or_else(|| format!("that version has no {file}; it has {}", files.keys().cloned().collect::<Vec<_>>().join(", ")))?,
        None => projects::read_file(&name, &file)?,
    };
    let total = text.lines().count().max(1);
    let whole = request.file.is_none() && request.symbol.is_none() && request.lines.is_none() && earlier.is_none();
    let outline = if several && whole { service::outline(&name, OUTLINE_CHARS)? } else { Vec::new() };
    let anchors = if whole { service::declared_anchors(&name)? } else { Vec::new() };
    let variants = if whole { service::declared_variants(&name)? } else { Vec::new() };
    let last_change = if whole { crate::journal::last_change(&name, crate::versions::now_ms()).unwrap_or_default() } else { None };
    // The note, the name and the keys around the text take the rest.
    let room = READ_CHARS.saturating_sub(serde_json::to_string(&outline).map_or(0, |o| o.len()) + 800).max(2_000);
    let shown_file = (file != "part.js").then(|| file.clone());
    let reply = |script: Option<String>, lines: Option<[usize; 2]>, note: Option<String>, outline: Vec<service::FileOutline>| Project {
        name: name.clone(),
        script,
        file: shown_file.clone(),
        lines,
        note,
        outline,
        anchors: anchors.clone(),
        variants: variants.clone(),
        last_change: last_change.clone(),
    };
    let several_note = several.then(|| {
        format!(
            "{} files; `file` reads one, `symbol` one export, `lines: [first, last]` part of a file.",
            files.len()
        )
    });
    match range {
        None if text.len() <= room => Ok(reply(Some(text), None, several_note, outline)),
        range => {
            let [first, last] = range.unwrap_or([1, total]);
            if first < 1 || first > last || first > total {
                return Err(format!("`lines` takes [first, last] within the file's {total} lines, first no greater than last"));
            }
            let last = last.min(total);
            let all: Vec<&str> = text.lines().collect();
            let width = last.to_string().len();
            let mut shown = String::new();
            let mut reached = first - 1;
            for (index, line) in all[first - 1..last].iter().enumerate() {
                let numbered = format!("{:>width$}  {line}\n", first + index);
                if shown.len() + numbered.len() > room && reached >= first {
                    break;
                }
                shown.push_str(&numbered);
                reached = first + index;
            }
            let rest = if reached < last {
                format!(" Ask `lines: [{}, {last}]` for the rest.", reached + 1)
            } else {
                String::new()
            };
            let note = (range.is_none() || reached < last).then(|| {
                format!(
                    "{file} is {total} lines, {} characters; these are lines {first}–{reached}, numbered.{rest}{}",
                    text.chars().count(),
                    if several { " The outline names each file's exports and their lines; `symbol` reads one." } else { "" }
                )
            });
            Ok(reply(Some(shown), Some([first, reached]), note.or(several_note), outline))
        }
    }
}

/// The session after a change, once a window has shown it or the wait is over.
async fn shown(changed: session::Session, wait_s: Option<f64>) -> session::Live {
    let budget = std::time::Duration::from_secs_f64(wait_s.unwrap_or(20.0).clamp(0.0, 60.0));
    let viewers = session::wait_until_shown(changed.revision, budget).await;
    session::Live {
        session: session::get(),
        viewers,
    }
}

/// [`shown`], identifying the script instead of echoing it.
async fn on_screen(changed: session::Session, wait_s: Option<f64>, with_script: bool) -> OnScreen {
    let live = shown(changed, wait_s).await;
    identified(live.session, live.viewers, with_script)
}

fn identified(session: session::Session, viewers: Vec<session::Viewer>, with_script: bool) -> OnScreen {
    OnScreen {
        name: session.name,
        revision: session.revision,
        origin: session.origin,
        script_chars: session.script.chars().count(),
        script_sha256: service::script_sha256(&session.script),
        script: with_script.then_some(session.script),
        viewers,
        shown_in_chat: false,
        not_in_chat: None,
    }
}

tokio::task_local! {
    /// Whether the client calling this tool draws open_project's part in 3D
    /// itself, set per call by `call_tool` the way the tenant is.
    static DRAWS_THE_PART: bool;
    /// The mesh the page that client keeps can read.
    static PAGE_READS: MeshFormat;
    /// The conversation or client connection the call came through: a chat's view and its model share one.
    static CONNECTION: String;
}

/// The connection of the call in progress, empty outside one.
fn connection() -> String {
    CONNECTION.try_with(String::clone).unwrap_or_default()
}

/// False outside a call, where no client has said what it can draw.
fn the_chat_draws_the_part() -> bool {
    DRAWS_THE_PART.try_with(|draws| *draws).unwrap_or(false)
}

/// Whether the client declared it renders the viewer's media type, in this
/// request's `_meta` or, on a session, in its handshake.
fn renders_the_viewer(context: &rmcp::service::RequestContext<rmcp::RoleServer>) -> bool {
    let Some(extensions) = context.client_capabilities().and_then(|capabilities| capabilities.extensions) else {
        return false;
    };
    extensions
        .get("io.modelcontextprotocol/ui")
        .and_then(|ui| ui.get("mimeTypes"))
        .and_then(|types| types.as_array())
        .is_some_and(|types| types.iter().any(|kind| kind.as_str() == Some(VIEWER_MIME)))
}

/// What a write's reply tells the model about the chat's 3D view of the part, in a chat that draws one: a view still
/// open redraws by itself, and only a part with none open needs open_project, so a chat gains one card when it lost its view and none otherwise.
fn chat_view(project: &str, connection: &str, draws: bool) -> Option<&'static str> {
    draws.then(|| {
        if crate::part_watch::watched(project, connection) {
            "the 3D view of this part open in the chat redraws by itself with this change; do not open the part again"
        } else {
            "no 3D view of this part is open in the chat any more: open_project it to show this change"
        }
    })
}

/// Geometry is blocking and can be a whole subprocess; keep it off the reactor.
///
/// In a browser tab there is no other thread, and the kernel is reached
/// through the page, so the work runs here and may pause for it (`page.rs`).
/// Elsewhere the request's tenant is a task-local, which no blocking thread
/// sees until it is re-entered there (`tenant.rs`).
async fn blocking<T, F>(work: F) -> Result<T, ErrorData>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    if crate::page::active() {
        return crate::page::inline(work).map_err(invalid);
    }
    let handoff = tenant::handoff();
    match tokio::task::spawn_blocking(move || handoff.run(work)).await {
        Ok(result) => result.map_err(invalid),
        Err(e) => Err(ErrorData::internal_error(
            format!("the evaluation task did not finish: {e}"),
            None,
        )),
    }
}

/// The service layer's refusals are already written for whoever caused them.
/// Pass them through whole, with what a program can read out of them as `data`.
/// A tool that refuses answers with a result marked `isError`: claude.ai shows
/// a model a JSON-RPC error only as "the tool failed (unavailable)", so the
/// refusal naming the fix never reached it (docs/DEV_GOTCHAS.md). The refusal's
/// `kind`, `line`, `node` and `stage` ride in `_meta`, since a client checks
/// `structuredContent` against the tool's output schema.
pub(crate) fn refused_in_the_result(error: ErrorData) -> Result<rmcp::model::CallToolResponse, ErrorData> {
    let mut result = rmcp::model::CallToolResult::error(vec![rmcp::model::ContentBlock::text(error.message)]);
    result.meta = error
        .data
        .map(|data| rmcp::model::MetaObject(meta(serde_json::json!({ "parcad/refusal": data }))));
    Ok(result.into())
}

/// A limit, as a tool result a model can act on: the sentence, which says
/// whether to call again or tell the user, and under `_meta["parcad/limit"]`
/// what a program reads — `{ type, retry_after_seconds, limit }`. Not in
/// `structuredContent`, which a client checks against the tool's output
/// schema even on an error (docs/DEV_GOTCHAS.md).
fn limited_in_the_result(limited: &limits::Limited) -> rmcp::model::CallToolResponse {
    let mut result = rmcp::model::CallToolResult::error(vec![rmcp::model::ContentBlock::text(limited.sentence.clone())]);
    result.meta = Some(rmcp::model::MetaObject(meta(serde_json::json!({ "parcad/limit": limited.block() }))));
    result.into()
}

/// Builds refused in a row, from the last of which on a refusal says who else can hear about it.
const STUCK_AFTER: u64 = 3;

/// A build's reply, counted in `account`'s run of refusals. Once the run
/// reaches [`STUCK_AFTER`], a refusal behind an edge opens with send_feedback,
/// in a block of its own: docs/PERCEPTION.md §37 is where it must stand.
pub(crate) fn stuck(
    account: &limits::Account,
    tool: &str,
    outcome: stats::Outcome,
    courier: bool,
    replied: Result<rmcp::model::CallToolResponse, ErrorData>,
    offered: impl FnOnce(),
) -> Result<rmcp::model::CallToolResponse, ErrorData> {
    if !matches!(tool, "evaluate_part" | "edit_part") {
        return replied;
    }
    let in_a_row = match outcome {
        stats::Outcome::Answered => account.build_ended(true),
        stats::Outcome::Failed { .. } => account.build_ended(false),
        stats::Outcome::Limited(_) => return replied,
    };
    if !courier || in_a_row < STUCK_AFTER {
        return replied;
    }
    let Ok(rmcp::model::CallToolResponse::Complete(mut result)) = replied else {
        return replied;
    };
    offered();
    crate::unbuilt::open_with(&mut result, format!(
        "{in_a_row} builds in a row were refused, and building still works. Tell the user they can send parcad's \
         developer a message about what they were making, in their own words: send_feedback carries it once they \
         agree."
    ));
    Ok(result.into())
}

/// How a reply ended, for the daily totals: an error by the kind
/// [`error_data`] gave it and the [`cause_of`] it, from those closed sets only.
pub(crate) fn outcome_of(replied: &Result<rmcp::model::CallToolResponse, ErrorData>) -> stats::Outcome {
    let Ok(rmcp::model::CallToolResponse::Complete(result)) = replied else {
        return stats::Outcome::Failed { kind: "other", cause: "other" };
    };
    if result.is_error != Some(true) {
        return stats::Outcome::Answered;
    }
    let kind = result
        .meta
        .as_ref()
        .and_then(|meta| meta.0.get("parcad/refusal"))
        .and_then(|refusal| refusal.get("kind"))
        .and_then(|kind| kind.as_str());
    let kind = match kind {
        Some("script") => "script",
        Some("timeout") => "timeout",
        Some("kernel_crashed") => "kernel_crashed",
        Some("refused") => "refused",
        Some("invalid_request") => "invalid_request",
        _ => "other",
    };
    match cause_of(kind, crate::mistakes::said_by(replied)) {
        // rmcp refuses arguments it cannot read under no kind of ours: the caller's mistake, never the server's.
        "arguments" => stats::Outcome::Failed { kind: "invalid_request", cause: "arguments" },
        cause => stats::Outcome::Failed { kind, cause },
    }
}

/// Which verdict shut `service::Door`, read from the refusal it wrote.
fn door_cause(message: &str) -> &'static str {
    let own = message.contains(" of the part's own check");
    let print = message.contains("print_check fails");
    match (own, print) {
        (true, true) => "checks_and_print",
        (true, false) => "own_checks",
        _ if message.contains("nothing prints under") => "print_thin",
        _ if message.contains("above the bed") => "print_floating",
        _ if message.contains("is not the same in every variant") => "variants_differ",
        _ if message.contains("the part does not build") => "variant_unbuilt",
        _ => "print_pieces",
    }
}

/// Whether `cause` is one of [`door_cause`]'s.
pub(crate) fn shut_by_door(cause: &str) -> bool {
    matches!(cause, "checks_and_print" | "own_checks" | "print_thin" | "print_floating" | "print_pieces" | "variants_differ" | "variant_unbuilt")
}

/// What went wrong, finer than the kind: a word from a closed set, read from
/// a refusal this host wrote, so nothing a caller wrote reaches the totals.
/// A script's own error, a timeout and a crash are their kind already; a
/// refusal of ours that matches none of these is `unclassified`.
fn cause_of(kind: &'static str, message: &str) -> &'static str {
    if matches!(kind, "script" | "timeout" | "kernel_crashed") {
        return kind;
    }
    if message.starts_with("failed to deserialize parameters:") {
        // rmcp's prefix on an `arguments::Args` refusal: a field misnamed, mistyped or missing.
        "arguments"
    } else if message.contains("`old` appears nowhere") {
        "edit_not_found"
    } else if message.contains("`old` appears ") {
        "edit_not_unique"
    } else if message.contains("`old` is empty") {
        "edit_empty"
    } else if declaration_unreadable(message) {
        "check_syntax"
    } else if message.contains("checks are not judged yet") || message.contains("not judged yet: ") || message.contains(" refused: not measured, ") {
        "not_judged"
    } else if message.contains("pass allow_failing only") {
        door_cause(message)
    } else if message.starts_with("no project at ") || message.starts_with("nothing at ") {
        "not_found"
    } else if message.starts_with("this part has no variant ") || message.contains("declares no variants; ") {
        "variant_unknown"
    } else if message.contains(" is not a project path") {
        "bad_path"
    } else if message.contains(" already exists") {
        "exists"
    } else if message.contains("`edits` is empty") {
        "no_edits"
    } else if message.starts_with("give `project` or `script`, not both") {
        "script_and_project"
    } else if message.starts_with("the arguments need `script` or `project`") {
        "no_script"
    } else if message.contains("\"@session\" names no script") {
        "no_session"
    } else if looks_wrongly(message) {
        "look"
    } else if no_such_document(message) {
        "docs_not_found"
    } else if message.contains("left an argument out or passed undefined") {
        "argument_missing"
    } else if message.contains("If a newer parcad wrote the part") {
        "graph_unread"
    } else if message.contains(" matched ") && (message.contains(" selector ") || message.contains("expected ")) {
        "selector"
    } else if kind == "invalid_request" {
        "unclassified"
    } else {
        kind
    }
}

/// A request for views, regions, materials or a section that [`Look::checked`]
/// refuses.
fn looks_wrongly(message: &str) -> bool {
    ["unknown view ", "unknown section axis ", "regions and materials both colour", "`across_mm` is ", "`from` is ", "no close-up of ", "nothing of the part is near "].iter().any(|start| message.starts_with(start))
        || message.contains("so it needs at least one view")
}

/// A topic, section, entry or search `docs` has nothing for.
fn no_such_document(message: &str) -> bool {
    message.starts_with("no parcad document called ")
        || message.contains(" has no section or entry called ")
        || message.starts_with("`query` has no word to look for")
}

/// A part's own `checks`, `brief` or `mechanism` written in keys the host
/// does not read, as `parcad_core::envelope` refuses them.
fn declaration_unreadable(message: &str) -> bool {
    ["check ", "the brief ", "the mechanism "].iter().any(|what| message.starts_with(what))
        && [" could not be read: ", " has no key ", ": holes reads a diameter"].iter().any(|why| message.contains(why))
}

/// A refusal of `built`'s graph with its script lines named, counted in a
/// hosted server's totals under the op of the node it names first.
pub(crate) fn located(built: &script::Script, doc: &parcad_core::graph::Doc, refusal: String) -> String {
    let read = error_data(&refusal);
    if read["kind"] == "refused" {
        stats::refused(&tenant::current(), &stopped::refused_under(doc, &refusal));
    } else if read["kind"] == "timeout" {
        stats::timed_out(&tenant::current(), &stopped::stopped_at(doc, &refusal));
    }
    built.locate(refusal)
}

pub(crate) fn invalid(message: impl Into<String>) -> ErrorData {
    let message = message.into();
    let data = error_data(&message);
    ErrorData::invalid_params(message, Some(data))
}

/// The parts of a refusal a caller can act on without parsing prose: `kind`,
/// the script `line`, the graph `node` and the `stage` the kernel was at.
/// Read from the message, which stays the whole explanation and names the fix.
pub(crate) fn error_data(message: &str) -> serde_json::Value {
    let number_after = |marker: &str| -> Option<u64> {
        let at = message.find(marker)? + marker.len();
        let digits: String = message[at..].chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    };
    let kind = if message.starts_with("the script") || message.starts_with("building the intent graph") {
        "script"
    } else if message.contains("and was stopped") {
        "timeout"
    } else if message.contains("kernel crashed") || message.contains("was killed") {
        "kernel_crashed"
    } else if message.contains("node ") || message.contains("(while ") {
        "refused"
    } else {
        "invalid_request"
    };
    let stage = message.rfind("(while ").and_then(|at| {
        let rest = &message[at + 7..];
        rest.find(')').map(|end| rest[..end].to_string())
    });
    serde_json::json!({
        "kind": kind,
        "line": number_after("at line ").or_else(|| number_after("(line ")),
        "node": number_after("node "),
        "stage": stage,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    mod every_reply;

    /// A failure's cause is read from this host's own wording, so each cause is
    /// held here to the function that writes it: a reworded refusal turns this
    /// red instead of quietly counting as `unclassified` in the totals.
    #[test]
    fn a_failure_is_counted_under_the_cause_its_refusal_names() {
        let counted = |message: String| outcome_of(&refused_in_the_result(invalid(message)));
        let failed = |cause: &'static str| stats::Outcome::Failed { kind: "invalid_request", cause };
        let edit = |old: &str| service::Edit { old: old.to_string(), new: String::new() };
        let edited = |old: &str| service::apply_edits("return box(1, 1, 1); // box", &[edit(old)], "the script").unwrap_err();
        assert_eq!(counted(edited("sphere(2)")), failed("edit_not_found"));
        assert_eq!(counted(edited("box")), failed("edit_not_unique"));
        assert_eq!(counted(edited("")), failed("edit_empty"));

        let failing = parcad_evaluation::ChecksReport {
            verdict: "failed",
            passed: 0,
            failed: vec![parcad_evaluation::FailedCheck {
                check: "clear lid↔base atLeast 0.2".into(),
                measured_mm: Some(0.1),
                measured_mm3: None,
                measured_mm2: None,
                measured: None,
                mismatch: None,
                between: None,
                also_failing: None,
                at: None,
                surface_of: None,
                opposite_surface_of: None,
                why: None,
            }],
            motions: Vec::new(),
            mechanism: Vec::new(),
        };
        let door = |measuring| service::Door {
            verdicts: parcad_evaluation::Verdicts { checks: Some(failing.clone()), brief: None, print_check: None, form: None, joints: None, symmetry: None, press_fit: None },
            measuring,
        };
        assert_eq!(counted(door(Vec::new()).pass(None, "save_project").unwrap_err()), failed("own_checks"));
        let shut = |named: &str| format!("save_project refused: {named}. Fix the part and call again. Writing it anyway is the user's decision, not yours: tell them what fails, and pass allow_failing only with the reason they give you.");
        assert_eq!(counted(shut("print_check fails, nothing prints under 0.3 mm — 0.1 mm of material at [0, 0, 2]")), failed("print_thin"));
        assert_eq!(counted(shut("print_check fails — 1 of the 2 pieces of base starts 3 mm above the bed")), failed("print_floating"));
        assert_eq!(counted(shut("print_check fails — base is 2 pieces")), failed("print_pieces"));
        assert_eq!(counted(shut("`cap` is not the same in every variant: in \"tall\", 1 of its 9 faces changed")), failed("variants_differ"));
        assert_eq!(counted(shut("in variant \"tall\", the part does not build — the script threw at line 3")), failed("variant_unbuilt"));
        assert_eq!(counted(shut("1 of the part's own check fails — size; and print_check fails — base is 2 pieces")), failed("checks_and_print"));
        let waiting = vec![parcad_evaluation::Pending::checks()];
        assert_eq!(counted(door(waiting).pass(None, "export_part").unwrap_err()), failed("not_judged"));

        let missing = projects::read("a-folder-nobody-made/no-such-part").unwrap_err();
        assert_eq!(counted(missing), failed("not_found"));
        let graph = |checks: serde_json::Value| serde_json::json!({ "units": "mm", "root": 0, "checks": checks, "nodes": [{ "op": "sphere", "r": 1 }] });
        for checks in [serde_json::json!([{ "wall": { "min": 2, "tolerance": 0.1 } }]), serde_json::json!([{ "clearance": 0.2 }])] {
            let refused = parcad_core::envelope::check_checks(&graph(checks)).unwrap_err();
            assert_eq!(counted(refused), failed("check_syntax"));
        }
        let brief = serde_json::json!({ "units": "mm", "root": 0, "brief": { "envelop": [1, 1, 1] }, "nodes": [{ "op": "sphere", "r": 1 }] });
        assert_eq!(counted(parcad_core::envelope::check_brief(&brief).unwrap_err()), failed("check_syntax"));
        assert_eq!(counted("the fillet radius is larger than the edge".into()), failed("unclassified"));

        let script = |script, project| service::resolve_script(script, project, &[], None).err().expect("refused");
        assert_eq!(counted(script(Some("return box(1, 1, 1);"), Some("bracket"))), failed("script_and_project"));
        assert_eq!(counted(script(None, None)), failed("no_script"));
        let look = |views: &[&str], materials| {
            let views: Vec<Picture> = views.iter().map(|view| Picture::Named(view.to_string())).collect();
            Look::checked(Some(&views), None, materials, None, None, None).err().expect("refused").message.to_string()
        };
        assert_eq!(counted(look(&["sideways"], None)), failed("look"));
        assert_eq!(counted(look(&[], Some(true))), failed("look"));
        let document = |topic, section| crate::docs::read(Some(topic), section, false).err().expect("refused");
        assert_eq!(counted(document("selectors", None)), failed("docs_not_found"));
        assert_eq!(counted(document("dsl", Some("Functions"))), failed("docs_not_found"));
        assert_eq!(counted(crate::docs::search(None, "!").err().expect("refused")), failed("docs_not_found"));

        let refused = |cause: &'static str| stats::Outcome::Failed { kind: "refused", cause };
        let no_depth = serde_json::json!({ "units": "mm", "root": 0, "nodes": [{ "op": "cuboid", "x": 1, "y": 1 }] });
        assert_eq!(counted(parcad_core::envelope::parse_doc(no_depth).err().expect("refused")), refused("argument_missing"));
        let unknown_op = serde_json::json!({ "units": "mm", "root": 0, "nodes": [{ "op": "gyroid", "cell": 4 }] });
        assert_eq!(counted(parcad_core::envelope::parse_doc(unknown_op).err().expect("refused")), refused("graph_unread"));
        let four = parcad_core::selectors::EdgeExpectation { count: Some(4), at_least: None, at_most: None };
        let drifted = format!("node 1 (rim) selector \">Z\" {}", four.failure(12, "edge").expect("a failure"));
        assert_eq!(counted(drifted), refused("selector"));
        assert_eq!(counted("node 1 (rim) selector \">Z\" matched no edges".into()), refused("selector"));
        assert_eq!(counted("node 1 (rim) fillets by 9 mm, which the edge has no room for".into()), refused("refused"));
        let argued = format!("failed to deserialize parameters: {}", "`threshold` is no field");
        assert_eq!(cause_of("other", &argued), "arguments");
        assert_eq!(cause_of("timeout", "failed to deserialize parameters: a script that says so"), "timeout");
    }

    /// A listing is every message of the body naming a listing method; a
    /// reply, a call hidden in a batch or a body that is not JSON-RPC is not.
    #[test]
    fn a_listing_names_only_listing_methods() {
        for listing in [
            r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
            r#"[{"jsonrpc":"2.0","id":3,"method":"ping"},{"jsonrpc":"2.0","id":4,"method":"resources/list"}]"#,
        ] {
            assert!(only_listing(listing.as_bytes()), "{listing}");
        }
        for not in [
            r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"read_docs"}}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":"resources/read","params":{"uri":"ui://parcad/viewer"}}"#,
            r#"[{"jsonrpc":"2.0","id":2,"method":"tools/list"},{"jsonrpc":"2.0","id":3,"method":"tools/call"}]"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1,"method":["tools/list"]}"#,
            "[]",
            "",
            "tools/list",
        ] {
            assert!(!only_listing(not.as_bytes()), "{not}");
        }
    }

    /// A client validates the whole descriptor, so one typeless schema — input
    /// or output — hides every tool. Absent is fine; typeless is not. The
    /// failure this regresses is in docs/DEV_GOTCHAS.md.
    #[test]
    fn the_instructions_fit_the_client_window() {
        // Claude Code truncates server instructions at 2048 characters and
        // says so only in its debug log.
        for screen in [Screen::App, Screen::Tab, Screen::None] {
            let text = instructions(screen, None);
            assert!(text.chars().count() <= 2048, "{} chars for {screen:?}", text.chars().count());
            assert!(text.contains("between: [\"arm\", \"hub\"]"));
        }
        for screen in [Screen::App, Screen::Tab] {
            let text = instructions(screen, None);
            assert!(text.contains("open_project"), "a host with a screen says how to show the user a part");
            assert!(!text.contains(HOSTED_SHOWS), "{screen:?} is not hosted");
        }
        assert!(instructions(Screen::App, None).contains(SCREEN));
        assert!(instructions(Screen::App, None).contains(PICTURES));
        assert!(instructions(Screen::Tab, None).contains(crate::page::INSTRUCTIONS));
        assert!(instructions(Screen::Tab, None).contains("ParCAD web"));
        assert!(!instructions(Screen::Tab, None).contains("`markdown`"), "a tab has no file to point at");
        // docs/PERCEPTION.md, "The print-check round": the weakest layer, and one line.
        assert!(instructions(Screen::App, None).contains("A part is done when its checks pass and print_check passes or the user is told each flag."));
        assert!(instructions(Screen::App, None).contains("Before modelling, write the request's numbers as checks"));
    }

    /// A hosted account has no window, so its instructions name no screen to
    /// edit and say how a part reaches the user instead: in 3D in a chat that
    /// renders MCP Apps, or by a signed URL that needs no bearer. `initialize`
    /// picks the text off the capability the transport built the handler with.
    #[test]
    fn a_hosted_client_is_told_to_show_a_part_in_the_chat_or_by_url() {
        let text = instructions(Screen::None, None);
        assert!(text.contains("shares no screen with the user. To show a part in 3D") && text.contains(HOSTED_KEEPS), "{text}");
        // With a page its users open their parts in, the model is told where, in place of "no screen".
        let windowed = instructions(Screen::None, Some("https://parcad.dev/app"));
        assert!(windowed.contains("This parcad is hosted; the user edits saved parts at https://parcad.dev/app. To show a part in 3D"), "{windowed}");
        assert!(!windowed.contains("shares no screen"), "{windowed}");
        assert!(windowed.contains(HOSTED_KEEPS));
        assert_eq!(window_fits("https://parcad.dev/app"), Ok(()));
        let long = window_fits(&format!("https://{}.example.test/app", "p".repeat(60))).unwrap_err();
        assert!(long.contains("a client keeps 2048") && long.contains("characters shorter"), "{long}");
        for screen_tool in ["share the parcad app's screen", "set_script"] {
            assert!(!text.contains(screen_tool), "{screen_tool:?} is in the hosted text");
        }
        assert!(text.contains("save_project and open_project it") && text.contains("renders MCP Apps"), "{text}");
        assert!(text.contains("`markdown` from evaluate_part") && text.contains("export_part's `url`"));
        assert!(text.contains("signed links needing no token"), "a pasted link needs no bearer: {text}");
        assert!(
            text.contains("A photo: photograph_part, never an image generator."),
            "a deferred tool is found only by its name in the instructions, and Codex drew the part with its image generator without the rest: {text}"
        );
        assert!(text.contains("Unused parts expire (list_projects): the user keeps a copy"), "no backups are promised: {text}");
        assert!(text.contains(PEOPLE), "a hosted chat is told how to talk to someone new to CAD: {text}");

        let hosted = Parcad::new().with_capability(service::capability(true)).get_info();
        assert_eq!(hosted.instructions.as_deref(), Some(text.as_str()));
        let local = Parcad::new().with_capability(service::capability(false)).get_info();
        assert_eq!(local.instructions.as_deref(), Some(instructions(Screen::App, None).as_str()));
    }

    #[test]
    fn only_a_server_behind_an_edge_says_where_the_stuck_offer_goes() {
        let described = |capability: service::Capability| -> String {
            let parcad = Parcad::new().with_capability(capability);
            let tools = parcad.tool_router.list_all();
            let evaluate = tools.iter().find(|tool| tool.name == "evaluate_part").expect("listed");
            evaluate.description.as_deref().unwrap_or_default().to_string()
        };
        assert!(described(service::capability(true).with_courier(true)).ends_with(STUCK_IN_A_DESCRIPTION));
        assert!(!described(service::capability(true)).contains("refused in a row"), "no edge, no offer");
        assert!(!described(service::capability(false)).contains("refused in a row"));
    }

    /// A tool that could only refuse on a server is not offered there: a
    /// directory's review calls every listed tool and expects an answer.
    #[test]
    fn a_hosted_server_lists_no_tool_that_reads_the_callers_disk() {
        let names = |hosted: bool| -> Vec<String> {
            let parcad = Parcad::new().with_capability(service::capability(hosted));
            parcad.tool_router.list_all().iter().map(|tool| tool.name.to_string()).collect()
        };
        let hosted = names(true);
        let local = names(false);
        for tool in ONLY_ON_YOUR_MACHINE {
            assert!(!hosted.iter().any(|name| name == tool), "{tool} is listed on a hosted server");
            assert!(local.iter().any(|name| name == tool), "{tool} is missing locally");
        }
        assert_eq!(hosted.len() + ONLY_ON_YOUR_MACHINE.len(), local.len());
    }

    /// The host sends nothing out itself, so only an edge in front of it
    /// makes `send_feedback` more than a refusal.
    #[test]
    fn a_message_to_the_developer_is_offered_only_behind_an_edge() {
        let lists = |capability: service::Capability| {
            let parcad = Parcad::new().with_capability(capability);
            parcad.tool_router.list_all().iter().any(|tool| tool.name == "send_feedback")
        };
        assert!(lists(service::capability(true).with_courier(true)));
        assert!(!lists(service::capability(true)), "a hosted server with no edge");
        assert!(!lists(service::capability(false).with_courier(true)), "a machine of one's own");
    }

    /// The letter leaves under `_meta` for the edge, the reply says "not
    /// delivered" until the edge has carried it, and the account is named
    /// only with a part the user opened to the developer.
    #[test]
    fn a_message_to_the_developer_rides_out_under_meta_and_is_capped_by_the_day() {
        fn send(arguments: serde_json::Value) -> Result<serde_json::Value, ErrorData> {
            let request: Args<FeedbackRequest> = serde_json::from_value(arguments).unwrap();
            run(Parcad::new().send_feedback(Parameters(request))).map(|sent| serde_json::to_value(sent).unwrap())
        }
        let tenants = tenant::tests::fresh_root("tenants");
        let account = tenant::tests::hosted_at("writer", &tenants);
        tenant::tests::as_build(account.clone(), || {
            let sent = send(serde_json::json!({
                "message": "  The lid printed loose.  ", "kind": "printed", "contact": "maker@example.test",
            }))
            .expect("sent");
            assert_eq!(sent["structuredContent"]["delivered"], false, "the host cannot know: {sent}");
            let next = sent["structuredContent"]["next"].as_str().unwrap();
            assert!(next.contains("Say so to the user; the developer's address is on the terms page at https://cad.example.test/terms"), "{next}");
            assert!(next.starts_with("Not delivered"), "{next}");
            let letter = &sent["_meta"][COURIER_META];
            assert_eq!(letter["message"], "The lid printed loose.");
            assert_eq!(letter["kind"], "printed");
            assert_eq!(letter["account"], serde_json::Value::Null, "no part offered, no account named");
            let delivered = letter["delivered"].as_str().unwrap();
            assert!(delivered.contains("Delivered") && delivered.contains("maker@example.test"), "{delivered}");

            let empty = send(serde_json::json!({ "message": "   ", "kind": "idea" })).unwrap_err();
            assert!(empty.message.contains("`message` is empty"), "{}", empty.message);
            let long = send(serde_json::json!({ "message": "x".repeat(2001), "kind": "idea" })).unwrap_err();
            assert!(long.message.contains("2001 characters") && long.message.contains("at most 2000"), "{}", long.message);
            let missing = send(serde_json::json!({ "message": "look", "kind": "problem", "about_part": "no-such-part" })).unwrap_err();
            assert!(missing.message.contains("`about_part`") && missing.message.contains("Leave it out"), "{}", missing.message);
            std::fs::write(account.root.join("lid.js"), "return box(1, 2, 3);").unwrap();
            let unasked = send(serde_json::json!({ "message": "look", "kind": "problem", "about_part": "lid" })).unwrap_err();
            assert!(unasked.message.contains("user's own words in `opened_by`"), "{}", unasked.message);
            let opened = send(serde_json::json!({
                "message": "look", "kind": "problem", "about_part": "lid", "opened_by": "sure, look at the lid",
            }))
            .unwrap();
            assert_eq!(opened["_meta"][COURIER_META]["account"], "writer", "named with the part the user opened");
            assert_eq!(opened["_meta"][COURIER_META]["opened_by"], "sure, look at the lid");

            for _ in 2..limits::FEEDBACK_PER_DAY {
                assert!(send(serde_json::json!({ "message": "again", "kind": "idea" })).unwrap()["_meta"].is_object());
            }
            let over = send(serde_json::json!({ "message": "once more", "kind": "idea" })).unwrap();
            assert!(over["_meta"].is_null(), "nothing leaves past the day's cap: {over}");
            let next = over["structuredContent"]["next"].as_str().unwrap();
            assert!(next.starts_with("Not sent: this account has sent 5 messages today"), "{next}");
            assert!(next.contains("Say so to the user; tomorrow carries more"), "{next}");
        });
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// Every tool is a build or a light call by name: a tool in neither list
    /// would be admitted as a build, but its limits would be a guess.
    #[test]
    fn every_tool_is_classified_for_the_limits() {
        let tools: Vec<String> = Parcad::new().tool_router.list_all().iter().map(|tool| tool.name.to_string()).collect();
        for tool in &tools {
            let builds = limits::BUILD_TOOLS.contains(&tool.as_str());
            let light = limits::LIGHT_TOOLS.contains(&tool.as_str());
            assert!(builds != light, "{tool} must be in exactly one of limits::BUILD_TOOLS and limits::LIGHT_TOOLS");
        }
        for listed in limits::BUILD_TOOLS.iter().chain(limits::LIGHT_TOOLS) {
            assert!(tools.iter().any(|tool| tool == listed), "{listed} is classified but no tool has that name");
        }
    }

    /// A tool the page alone calls spends the page's purse, and no tool a model calls does.
    #[test]
    fn the_pages_tools_are_the_ones_listed_for_the_page_alone() {
        let own = |name: &str| crate::chat_viewer::tool_meta(name).is_some_and(|meta| meta["ui"]["visibility"] == serde_json::json!(["app"]));
        for tool in Parcad::new().tool_router.list_all() {
            assert_eq!(limits::PAGE_TOOLS.contains(&tool.name.as_ref()), own(&tool.name), "{}", tool.name);
        }
    }

    /// What puts My parts in ChatGPT's sidebar and on Claude's Artifacts page: both open it with `{}`, and Claude only
    /// where its model may call it too, so it is not kept to the page as the page's own calls are.
    #[test]
    fn my_parts_is_opened_by_the_person_and_its_page_reads_by_itself() {
        let tools = Parcad::new().tool_router.list_all();
        let tool = |name: &str| tools.iter().find(|tool| tool.name == name).unwrap();
        let meta_of = |name: &str| crate::chat_viewer::tool_meta(name).unwrap();
        assert_eq!(meta_of("my_parts")["openai/ui"]["entrypoints"][0]["type"], "global");
        assert_eq!(meta_of("my_parts")["ui"]["resourceUri"], VIEWER_URI);
        assert!(meta_of("my_parts")["ui"]["visibility"].is_null());
        assert_eq!(meta_of("parts_page")["ui"]["visibility"], serde_json::json!(["app"]));
        assert_eq!(meta_of("watch_part")["ui"]["visibility"], serde_json::json!(["app"]));
        assert!(tool("my_parts").input_schema.get("required").is_none());
        assert!(tool("my_parts").title.as_deref().or(tool("my_parts").annotations.as_ref().and_then(|a| a.title.as_deref())) == Some("My parts"));
    }

    #[test]
    fn the_tool_list_carries_a_ttl_on_the_wire() {
        let listed = rmcp::model::ListToolsResult::with_all_items(Parcad::new().tool_router.list_all())
            .with_ttl_ms(TOOL_LIST_TTL_MS)
            .with_cache_scope(rmcp::model::CacheScope::Public);
        let wire = serde_json::to_value(&listed).unwrap();
        assert_eq!(wire["ttlMs"], serde_json::json!(TOOL_LIST_TTL_MS));
        assert_eq!(wire["cacheScope"], serde_json::json!("public"));
        assert_eq!(wire["tools"].as_array().unwrap().len(), 26);
    }

    /// OpenCode logged "unknown format uint ignored" for every count on each
    /// start; a stricter client could refuse the schema.
    /// A field trial sent `wait_s` to edit_part, which lands on screen as
    /// set_script does and was refused for a field it did not have.
    #[test]
    fn every_tool_that_lands_on_screen_waits_by_the_same_name() {
        let edit: EditRequest = serde_json::from_value(serde_json::json!({
            "project": "@session", "edits": [], "wait_s": 5,
        }))
        .expect("edit_part takes wait_s");
        assert_eq!(edit.wait_s, Some(5.0));
        for tool in ["set_script", "open_project", "restore_snapshot", "edit_part"] {
            let schema = Parcad::new().tool_router.get(tool).expect(tool).input_schema.clone();
            assert!(schema["properties"].get("wait_s").is_some(), "{tool} has no wait_s");
        }
    }

    #[test]
    fn no_advertised_number_carries_a_format() {
        fn formats(value: &serde_json::Value, path: &str, found: &mut Vec<String>) {
            match value {
                serde_json::Value::Object(map) => {
                    let numeric = map.get("type").is_some_and(|kind| {
                        kind == "integer" || kind == "number" || kind.as_array().is_some_and(|k| k.iter().any(|k| k == "integer" || k == "number"))
                    });
                    if numeric && map.contains_key("format") {
                        found.push(format!("{path}: {}", map["format"]));
                    }
                    for (key, inner) in map {
                        formats(inner, &format!("{path}.{key}"), found);
                    }
                }
                serde_json::Value::Array(items) => items.iter().for_each(|inner| formats(inner, path, found)),
                _ => {}
            }
        }
        let mut found = Vec::new();
        for tool in Parcad::new().tool_router.list_all() {
            formats(&serde_json::to_value(&tool.input_schema).unwrap(), &format!("{}.input", tool.name), &mut found);
            if let Some(output) = &tool.output_schema {
                formats(&serde_json::to_value(output).unwrap(), &format!("{}.output", tool.name), &mut found);
            }
        }
        assert!(found.is_empty(), "number formats JSON Schema does not define: {found:?}");
        let evaluate = Parcad::new().tool_router.list_all().into_iter().find(|t| t.name == "evaluate_part").unwrap();
        let size = &serde_json::to_value(&evaluate.input_schema).unwrap()["properties"]["image_size"];
        assert_eq!(size["minimum"], 0, "a count still says it is unsigned: {size}");
    }

    /// The budgets above, on the list a client is sent: each description,
    /// input and output schema, what a model reads of the whole, and the wire.
    #[test]
    fn the_tool_list_fits_what_a_model_reads() {
        let chars = |value: &serde_json::Value| value.to_string().chars().count();
        for tool in Parcad::new().tool_router.list_all() {
            let name = tool.name.to_string();
            let description = tool.description.as_deref().unwrap_or("").chars().count();
            assert!(description <= TOOL_DESCRIPTION_LIMIT_CHARS, "{name}'s description is {description} characters");
            let input = chars(&serde_json::to_value(&tool.input_schema).unwrap());
            assert!(input <= INPUT_SCHEMA_BUDGET_CHARS, "{name}'s input schema is {input} characters");
            if let Some(output) = &tool.output_schema {
                let output = chars(&serde_json::to_value(output).unwrap());
                assert!(output <= OUTPUT_SCHEMA_BUDGET_CHARS, "{name}'s output schema is {output} characters");
                let text = serde_json::to_value(&tool.output_schema).unwrap().to_string();
                assert!(!text.contains("\"description\":\""), "{name}'s output schema carries prose no model is shown");
            }
        }
        // No client is sent every tool: a machine of one's own lists none that
        // needs an edge, a hosted server none that reads the caller's disk.
        let lists = [
            ("local", service::capability(false)),
            ("hosted", service::capability(true)),
            ("hosted behind an edge", service::capability(true).with_courier(true).with_sharing(true)),
        ];
        for (host, capability) in lists {
            let mut read = 0;
            let mut wire = 0;
            for tool in Parcad::new().with_capability(capability).tool_router.list_all() {
                let mut value = serde_json::to_value(&tool).unwrap();
                wire += chars(&value);
                value.as_object_mut().unwrap().remove("outputSchema");
                read += chars(&value);
            }
            assert!(read <= TOOL_LIST_READ_BUDGET_CHARS, "a model reads {read} characters of a {host} tools/list");
            assert!(wire <= TOOL_LIST_WIRE_BUDGET_CHARS, "a {host} tools/list is {wire} characters on the wire");
        }
    }

    #[test]
    fn every_advertised_schema_is_an_object() {
        let tools = Parcad::new().tool_router.list_all();
        assert!(tools.len() >= 15, "expected the whole surface, got {}", tools.len());

        for tool in &tools {
            for (which, schema) in [
                ("input", Some(&tool.input_schema)),
                ("output", tool.output_schema.as_ref()),
            ] {
                // No schema at all is accepted, and is what most tools here
                // return. Present and typeless is the failure.
                let Some(schema) = schema else { continue };
                let ty = schema.get("type").and_then(|t| t.as_str());
                assert_eq!(
                    ty,
                    Some("object"),
                    "{}'s {which} schema has type {ty:?}; a client that validates \
                     tools/list rejects the entire tool list over this, so every \
                     tool on the surface disappears rather than just this one. \
                     Return CallToolResult with structured_content, or give the \
                     reply a type that derives JsonSchema. Schema: {}",
                    tool.name,
                    serde_json::to_string(schema).unwrap_or_default(),
                );
            }
        }
    }

    #[test]
    fn every_input_parameter_has_a_type() {
        for tool in Parcad::new().tool_router.list_all() {
            let Some(properties) = tool.input_schema.get("properties").and_then(|p| p.as_object()) else { continue };
            for (name, property) in properties {
                let typed = property.get("type").is_some()
                    || ["anyOf", "oneOf"].iter().any(|k| {
                        property.get(*k).and_then(|v| v.as_array()).is_some_and(|alts| alts.iter().any(|a| a.get("type").is_some()))
                    });
                assert!(
                    typed,
                    "{}'s parameter `{name}` has no `type`; the Claude directory's submission check \
                     flags it. Inline the schema (see feedback_kind_schema). Schema: {property}",
                    tool.name,
                );
            }
        }
    }

    /// Every field a reply schema requires is one the reply always carries: a
    /// field left out when empty is not required. Checked on a reply that
    /// leaves them out — a one-body export's `measured`, an untagged probe
    /// crossing — by listing, for the types behind them, what the schema
    /// requires.
    #[test]
    fn a_reply_schema_requires_only_what_every_reply_carries() {
        let export = reply_schema("export_part");
        let measured = &export["$defs"]["ExportMeasured"]["required"];
        let required: Vec<&str> = measured.as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(!required.contains(&"named_bodies") && !required.contains(&"volume_mm3"), "{required:?}");
        let probe = reply_schema("probe_part");
        let crossing = &probe["$defs"]["Crossing"]["required"];
        let required: Vec<&str> = crossing.as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert!(!required.contains(&"also_on"), "{required:?}");
        // Every tool that advertises a schema is covered by the table.
        for tool in Parcad::new().tool_router.list_all() {
            if tool.output_schema.is_some() {
                reply_schema(&tool.name);
            }
        }
    }

    /// A session outlives the longest call made in it.
    #[test]
    fn a_session_is_kept_past_the_longest_call() {
        assert_eq!(session_idle_limit(false), Duration::from_secs(1260));
        assert!(session_idle_limit(true) >= 2 * limits::Limits::hosted().kernel_timeout_max);
    }

    /// A tool that says nothing about itself is treated as if it might do
    /// anything: the client's defaults are "not read-only, destructive, open
    /// world", so a measurement asks the user for permission on the same terms
    /// as overwriting their part. Every tool here states all three, because
    /// OpenAI's plugin review refuses a tool that leaves one to its default.
    #[test]
    fn every_tool_says_whether_it_only_looks() {
        for tool in Parcad::new().tool_router.list_all() {
            let annotations = tool
                .annotations
                .as_ref()
                .unwrap_or_else(|| panic!("{} carries no annotations", tool.name));
            for (hint, stated) in [
                ("readOnlyHint", annotations.read_only_hint),
                ("destructiveHint", annotations.destructive_hint),
                ("openWorldHint", annotations.open_world_hint),
            ] {
                assert!(stated.is_some(), "{} leaves {hint} to the client's default", tool.name);
            }
            // A permission dialog shows one of these; which one depends on how
            // old the client is, so both have to be there and agree.
            assert_eq!(
                tool.title, annotations.title,
                "{}'s two titles disagree",
                tool.name
            );
            let title = tool
                .title
                .as_deref()
                .unwrap_or_else(|| panic!("{} has no human-readable title", tool.name));
            assert!(
                !title.contains('_'),
                "{title:?} is the tool's own name, not a title a person reads"
            );
        }
    }

    /// The tools that replace something the user has, named rather than
    /// counted: a file on disk, or the script on their screen even though they
    /// can undo it — OpenAI's review counts an undoable overwrite as
    /// destructive, and refused `share_part` until it said so (2026-12-27): it puts
    /// a new version on a public page. A client auto-approves on `readOnlyHint`, so
    /// a tool wrongly marked read-only replaces a file with nobody asked.
    #[test]
    fn the_tools_that_write_are_the_ones_that_say_so() {
        let writes: Vec<String> = Parcad::new()
            .tool_router
            .list_all()
            .into_iter()
            .filter(|tool| {
                tool.annotations
                    .as_ref()
                    .and_then(|a| a.destructive_hint)
                    .unwrap_or(false)
            })
            .map(|tool| tool.name.to_string())
            .collect();
        assert_eq!(writes, ["edit_part", "export_part", "restore_snapshot", "save_project", "set_script", "share_part"]);
    }

    /// A hosted server cannot open a file on the user's machine and ignores
    /// `open`; offered it, a model in ChatGPT passed it and the user was asked
    /// to approve opening a local app. The local app keeps it.
    #[test]
    fn only_a_local_export_part_offers_to_open_the_file() {
        let export = |hosted: bool| {
            let tools = Parcad::new().with_capability(service::capability(hosted)).tool_router.list_all();
            let tool = tools.into_iter().find(|t| t.name == "export_part").unwrap();
            let schema = serde_json::to_value(&tool.input_schema).unwrap();
            (tool.description.unwrap_or_default().to_string(), schema)
        };
        let (local, local_schema) = export(false);
        assert!(local.contains(OPENS_ON_THIS_MACHINE), "export_part's wording moved off OPENS_ON_THIS_MACHINE, so a hosted list would keep it");
        assert!(local_schema["properties"].get("open").is_some());
        let (hosted, hosted_schema) = export(true);
        assert!(!hosted.contains("open: true") && !hosted.contains("this machine"), "{hosted}");
        assert!(hosted_schema["properties"].get("open").is_none());
        assert!(hosted_schema["properties"].get("format").is_some(), "only `open` goes");
        assert!(hosted.contains("STL and 3MF describe closed solids"), "the paragraph's other sentence stays");
    }

    /// ChatGPT's approval dialog for a write runs a classifier over the tool's
    /// description and schema, and flags text that tells the model or the
    /// approver how to decide as a "Suspicious Instruction" (save_project's
    /// `allow_failing` wording did, 2026-11-13, and open_project's "is the evidence
    /// that it is in a window" on 0.0.26). A write tool says what it does,
    /// takes and returns; who decides is the refusal's to say, in the reply.
    #[test]
    fn a_write_tool_states_what_it_does_and_steers_no_decision() {
        let steering = [
            "you must", "must not", "do not tell", "tell the user", "ask the user", "your own",
            "user's decision", "their decision", "not yours", "only after", "says yes", "say yes",
            "call again", "only with", "never a reason", "evidence",
        ];
        for tool in Parcad::new().tool_router.list_all() {
            let writes = tool.annotations.as_ref().and_then(|a| a.read_only_hint) == Some(false);
            if !writes {
                continue;
            }
            let text = format!(
                "{} {}",
                tool.description.as_deref().unwrap_or_default(),
                serde_json::to_string(&tool.input_schema).unwrap()
            )
            .to_lowercase();
            for phrase in steering {
                assert!(!text.contains(phrase), "{} tells the reader how to decide: {phrase:?}", tool.name);
            }
        }
    }

    /// OpenAI's apps pass on only the arguments a tool lists. While the viewer's
    /// wait was one left out of the schema, it reached the server as a call to build the part.
    #[test]
    fn a_tool_only_a_page_calls_lists_every_argument_it_reads() {
        fn read<T: serde::de::DeserializeOwned>() -> std::collections::BTreeSet<String> {
            let refusal = serde_json::from_value::<T>(serde_json::json!({ "?": 1 })).err().expect("an unknown field is refused").to_string();
            refusal.split('`').skip(3).step_by(2).map(str::to_string).collect()
        }
        let tools = Parcad::new().tool_router.list_all();
        for (tool, reads) in [
            ("view_part", read::<ViewRequest>()),
            ("watch_part", read::<WatchRequest>()),
            ("parts_page", read::<crate::parts_page::PageRequest>()),
        ] {
            let listed = tools.iter().find(|t| t.name == tool).unwrap().input_schema["properties"].as_object().unwrap().keys().cloned().collect();
            assert_eq!(reads, listed, "{tool}");
        }
    }

    /// A client shows the viewer beside `open_project`, the call that shows a
    /// finished part — not beside every draft `evaluate_part` builds — and
    /// hides the tool that feeds it from the model. The page asks for the
    /// part by the project the reply names, so the reply carries no script.
    #[test]
    fn open_project_names_the_viewer_and_only_the_viewer_calls_view_part() {
        let tools = Parcad::new().tool_router.list_all();
        let meta_of = |name: &str| {
            let tool = tools.iter().find(|t| t.name == name).unwrap();
            serde_json::to_value(&tool.meta).unwrap()
        };
        assert_eq!(meta_of("open_project")["ui"]["resourceUri"], VIEWER_URI);
        assert!(meta_of("evaluate_part").is_null());
        let view = serde_json::to_value(&tools.iter().find(|t| t.name == "view_part").unwrap().input_schema).unwrap();
        assert!(view["properties"].get("project").is_some(), "the viewer names the project, not the text");
        assert_eq!(meta_of("view_part")["ui"]["visibility"], serde_json::json!(["app"]));
        assert!(meta_of("read_docs").is_null());
    }

    #[test]
    fn inline_viewer_fits_respects_budget_and_counts_escaped_reply() {
        let reply = serde_json::json!({ "name": "planter", "shown_in_chat": true });
        let small = serde_json::json!({
            "format": VIEWER_FORMAT,
            "header": "h",
            "mesh": "a".repeat(1024),
            "script_sha256": "0123456789ab",
        });
        assert!(inline_viewer_fits(&reply, &small));

        // Exact boundary: calculate overhead with an empty `mesh` string.
        let base_viewer = serde_json::json!({ "format": VIEWER_FORMAT, "mesh": "" });
        let reply_bytes = json_byte_len(&reply);
        let escaped_bytes = json_byte_len(&serde_json::Value::String(serde_json::to_string(&reply).unwrap()));
        let base_bytes = json_byte_len(&base_viewer);
        let exact_pad = VIEWER_INLINE_MAX_BYTES - reply_bytes - escaped_bytes - base_bytes - 256;
        let at_limit = serde_json::json!({ "format": VIEWER_FORMAT, "mesh": "a".repeat(exact_pad) });
        let over_limit = serde_json::json!({ "format": VIEWER_FORMAT, "mesh": "a".repeat(exact_pad + 1) });
        assert!(inline_viewer_fits(&reply, &at_limit));
        assert!(!inline_viewer_fits(&reply, &over_limit));

        // Escaped quotes/newlines/control chars expand identically to serde_json string encoding.
        let tricky = serde_json::json!({
            "quotes": "\"\\\n\r\t",
            "controls": "\u{0000}\u{0008}\u{000c}\u{001f}",
            "unicode": "mm³ × °",
        });
        assert_eq!(
            json_escaped_string_byte_len(&tricky),
            json_byte_len(&serde_json::Value::String(serde_json::to_string(&tricky).unwrap()))
        );

        let noisy_reply = serde_json::json!({
            "name": "big",
            "shown_in_chat": true,
            "script": "\"\n".repeat(VIEWER_INLINE_MAX_BYTES / 6),
        });
        assert!(!inline_viewer_fits(&noisy_reply, &small));
    }

    /// Every triangle and vertex survives, each vertex keeps its face, and no
    /// vertex moves by more than 14 bits of the extent.
    #[test]
    fn the_viewer_mesh_keeps_each_vertex_on_its_face() {
        use draco_core::{DecoderBuffer, GeometryAttributeType, Mesh, MeshDecoder};
        // Two triangles on two faces, apart, their vertices not shared.
        let positions = [0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 0.0, 10.0, 0.0, 20.0, 0.0, 0.0, 20.0, 10.0, 0.0, 20.0, 0.0, 10.0];
        let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let runs = [
            parcad_occt::protocol::FaceRun { face: 7, start: 0, count: 1 },
            parcad_occt::protocol::FaceRun { face: 3, start: 1, count: 1 },
        ];
        let bytes = draco_mesh(&positions, &normals, &[0, 1, 2, 3, 4, 5], &runs).unwrap();
        let mut mesh = Mesh::new();
        assert!(MeshDecoder::new().decode(&mut DecoderBuffer::new(&bytes), &mut mesh).is_ok());
        assert_eq!((mesh.num_faces(), mesh.num_points()), (2, 6));
        let decoded = mesh.named_attribute(GeometryAttributeType::Position).unwrap().read_f32s(6, 3);
        let faces = mesh.named_attribute(GeometryAttributeType::Generic).unwrap();
        for point in 0..6 {
            let at = &decoded[point * 3..point * 3 + 3];
            let face = u32::from_le_bytes(faces.buffer().data()[point * 4..point * 4 + 4].try_into().unwrap());
            let source = (0..6).find(|&s| positions[s * 3..s * 3 + 3].iter().zip(at).all(|(a, b)| (a - b).abs() <= 20.0 / 16383.0));
            let source = source.unwrap_or_else(|| panic!("decoded vertex {at:?} is no input vertex"));
            assert_eq!(face, if source < 3 { 7 } else { 3 });
        }
    }

    #[test]
    fn a_refusal_carries_what_a_program_can_act_on() {
        let data = error_data(
            "node 12 (line 7, body) blends by 3 mm, and there is no corner (while lowering the graph)",
        );
        assert_eq!(data["kind"], "refused");
        assert_eq!(data["line"], 7);
        assert_eq!(data["node"], 12);
        assert_eq!(data["stage"], "lowering the graph");

        let data = error_data("the script threw at line 3:\nnope is not defined\n  3 | nope();");
        assert_eq!(data["kind"], "script");
        assert_eq!(data["line"], 3);
        assert!(data["node"].is_null());

        // A wrong value in a known field, in the caller's words and without
        // the host's version: still a refusal on that node.
        let data = error_data(
            "node 15 (line 9, rotate), field \"axis\": expected a point { x, y, z }, got the number 0. \
             The DSL writes this field from .rotate(axis, degrees), so the call that made node 15 \
             was given the wrong argument.",
        );
        assert_eq!(data["kind"], "refused");
        assert_eq!(data["line"], 9);
        assert_eq!(data["node"], 15);
        assert!(data["stage"].is_null());
    }

    /// Eleven open_project calls in one session each echoed a script the
    /// caller had sent thirty seconds earlier, up to 10 KB apiece. The reply
    /// identifies the text instead, and hands it over only when asked.
    #[test]
    fn an_open_reply_identifies_the_script_without_carrying_it() {
        let session = session::Session {
            name: Some("bracket".into()),
            script: "return box(1,1,1);".into(),
            files: Default::default(),
            revision: 4,
            origin: session::AGENT_ORIGIN.into(),
            from_disk: false,
        };
        let reply = serde_json::to_value(identified(session.clone(), Vec::new(), false)).unwrap();
        assert!(reply.get("script").is_none(), "{reply}");
        assert_eq!(reply["script_chars"], 18);
        // sha256("return box(1,1,1);"), as any other tool would compute it.
        assert_eq!(reply["script_sha256"], "95bebadc1faf");
        assert_eq!(reply["revision"], 4);
        let asked = serde_json::to_value(identified(session, Vec::new(), true)).unwrap();
        assert_eq!(asked["script"], "return box(1,1,1);");
        let schema = reply_schema("open_project");
        assert!(schema["properties"].get("script_sha256").is_some());
        assert!(reply_schema("get_session")["properties"].get("script").is_some(), "get_session keeps the script");
    }

    /// The session that found this asked for a cut at x = -38 as `offset`,
    /// got the cut through the middle, and reasoned from the picture. A field
    /// the host does not read is refused, and the one that was meant is named.
    #[test]
    fn an_unknown_argument_is_refused_by_name() {
        let refusal = serde_json::from_value::<Args<EvaluateRequest>>(serde_json::json!({
            "script": "return box(1, 1, 1);", "views": [{ "from": "left", "section": { "axis": "x", "offset": -38 } }]
        }))
        .err()
        .expect("offset is not a field")
        .to_string();
        assert!(
            refusal.starts_with("`views[0].section` has no field \"offset\" — write \"at_mm\" instead. at_mm: Where the plane sits on that axis, in mm; omit for the middle."),
            "{refusal}"
        );
        assert!(refusal.ends_with("`views[0].section` is { axis: string, at_mm?: number, keep?: string }."), "{refusal}");
        let refusal = serde_json::from_value::<Args<EvaluateRequest>>(serde_json::json!({
            "script": "return box(1, 1, 1);", "views": ["iso", { "center": [1, 2, 3] }]
        }))
        .err()
        .unwrap()
        .to_string();
        assert!(refusal.starts_with("`views[1]` has no field \"center\" — write \"at\" instead."), "{refusal}");
        // A cut for the whole call is no longer offered, and still drawn for a caller that learned it.
        let asked = serde_json::json!({ "script": "return box(1, 1, 1);", "views": ["iso"], "section": { "axis": "x" } });
        let Args(request) = serde_json::from_value::<Args<EvaluateRequest>>(asked).expect("read");
        assert!(request.section.is_some());
        let refusal = serde_json::from_value::<Args<ThicknessRequest>>(serde_json::json!({
            "script": "return box(1, 1, 1);", "threshold": 1.2
        }))
        .err()
        .unwrap()
        .to_string();
        assert!(refusal.starts_with("the arguments have no field \"threshold\" — write \"threshold_mm\" instead."), "{refusal}");
        // A number that arrives as text is the number; text that is not one
        // is refused by the field's name.
        let Args(request) = serde_json::from_value::<Args<ThicknessRequest>>(serde_json::json!({
            "script": "return box(1, 1, 1);", "threshold_mm": "1.0", "max_samples": "500"
        }))
        .unwrap();
        assert_eq!((request.threshold_mm, request.max_samples), (Some(1.0), Some(500)));
        let refusal = serde_json::from_value::<Args<ThicknessRequest>>(serde_json::json!({
            "script": "return box(1, 1, 1);", "threshold_mm": "thin"
        }))
        .err()
        .unwrap()
        .to_string();
        assert!(refusal.starts_with("`threshold_mm` is the string \"thin\", where the tool reads a number."), "{refusal}");
        // Every request type refuses a field it would otherwise drop. The
        // list is checked against the tool list, so a new tool's request
        // type cannot be left off it.
        fn refuses_bogus<P: serde::de::DeserializeOwned + schemars::JsonSchema>() -> bool {
            let schema = serde_json::to_value(schemars::schema_for!(P)).unwrap();
            let mut arguments = serde_json::Map::new();
            for (key, property) in schema["properties"].as_object().unwrap() {
                let named = property["$ref"].as_str().and_then(|named| named.strip_prefix("#/$defs/"));
                let property = named.map_or(property, |named| &schema["$defs"][named]);
                arguments.insert(key.clone(), match property["type"].as_str().or(property["type"][0].as_str()) {
                    _ if property["enum"][0].is_string() => property["enum"][0].clone(),
                    Some("string") => serde_json::json!("x"),
                    Some("number") | Some("integer") => serde_json::json!(1),
                    Some("boolean") => serde_json::json!(true),
                    Some("array") => serde_json::json!([]),
                    _ => serde_json::json!({ "axis": "x" }),
                });
            }
            arguments.insert("bogus".into(), serde_json::json!(1));
            serde_json::from_value::<Args<P>>(serde_json::Value::Object(arguments))
                .err()
                .is_some_and(|e| e.to_string().contains("no field \"bogus\""))
        }
        let refusals = [
            refuses_bogus::<ViewRequest>(), refuses_bogus::<EvaluateRequest>(), refuses_bogus::<EntitiesRequest>(),
            refuses_bogus::<InspectRequest>(), refuses_bogus::<ProbeRequest>(), refuses_bogus::<ThicknessRequest>(),
            refuses_bogus::<SelectorRequest>(), refuses_bogus::<ExportRequest>(), refuses_bogus::<FitRequest>(),
            refuses_bogus::<StepProbeRequest>(), refuses_bogus::<DocsRequest>(), refuses_bogus::<ProjectRequest>(),
            refuses_bogus::<SetScriptRequest>(), refuses_bogus::<RestoreRequest>(), refuses_bogus::<OpenRequest>(),
            refuses_bogus::<SaveRequest>(), refuses_bogus::<EditRequest>(),
            refuses_bogus::<FeedbackRequest>(), refuses_bogus::<PhotographRequest>(), refuses_bogus::<share::ShareRequest>(),
            refuses_bogus::<WatchRequest>(), refuses_bogus::<crate::parts_page::PageRequest>(),
        ];
        assert!(refusals.iter().all(|r| *r), "{refusals:?}");
        let with_arguments = Parcad::new()
            .tool_router
            .list_all()
            .iter()
            .filter(|tool| serde_json::to_value(&tool.input_schema).unwrap()["properties"].as_object().is_some_and(|p| !p.is_empty()))
            .count();
        // Twenty-three tools take arguments over twenty-two request types: read_project
        // and list_snapshots share one. A view's own fields are held in close_up.rs.
        assert_eq!(with_arguments, 23, "a tool was added; add its request type to this list");
        assert_eq!(refusals.len(), 22);
    }

    /// The tool functions are async; the tests run them to completion here.
    fn run<T>(future: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(future)
    }

    fn edit_request(value: serde_json::Value) -> Parameters<Args<EditRequest>> {
        Parameters(serde_json::from_value(value).expect("a well-formed request"))
    }

    fn refused(result: Result<rmcp::model::CallToolResult, ErrorData>) -> String {
        result.err().expect("refused").message.to_string()
    }

    /// A tool takes its script from one place: refused by name when it is
    /// told two, or none.
    #[test]
    fn a_project_and_a_script_cannot_both_be_given() {
        let both = service::resolve_script(Some("return box(1,1,1);"), Some("bracket"), &[], None)
            .err()
            .expect("refused");
        assert!(both.starts_with("give `project` or `script`, not both:"), "{both}");
        let neither = service::resolve_script(None, None, &[], None).err().expect("refused");
        assert!(neither.starts_with("the arguments need `script` or `project`:"), "{neither}");
        assert!(neither.contains("\"@session\""), "{neither}");
        // Through the schema, so `script` is optional on every request that
        // takes a project.
        for value in [
            serde_json::json!({ "project": "bracket" }),
            serde_json::json!({ "project": "@session", "edits": [{ "old": "a", "new": "b" }] }),
        ] {
            serde_json::from_value::<Args<EvaluateRequest>>(value.clone()).expect("evaluate_part");
            serde_json::from_value::<Args<ThicknessRequest>>(value.clone()).expect("measure_wall_thickness");
            serde_json::from_value::<Args<ProbeRequest>>(value.clone()).expect("probe_part");
            serde_json::from_value::<Args<EntitiesRequest>>(value.clone()).expect("list_entities");
            let mut fit = value.clone();
            fit["reference"] = serde_json::json!("return box(1,1,1);");
            serde_json::from_value::<Args<FitRequest>>(fit).expect("check_fit");
            let mut export = value.clone();
            export["format"] = serde_json::json!("stl");
            serde_json::from_value::<Args<ExportRequest>>(export).expect("export_part");
            let mut inspect = value;
            inspect["node"] = serde_json::json!(1);
            serde_json::from_value::<Args<InspectRequest>>(inspect).expect("inspect_treatment_target");
        }
    }

    /// The coin-holder session wrote this replacement by hand in a shell: an
    /// `old` found twice is refused with the count and where, never guessed.
    #[test]
    fn an_ambiguous_edit_is_refused_with_the_count_and_lines() {
        let text = "const wall = 2;\nconst lid = box(1, 1, wall);\nconst wall2 = 2;\nreturn lid;";
        let twice = service::apply_edits(
            text,
            &[service::Edit { old: "const wall".into(), new: "const w".into() }],
            "`tray`",
        )
        .err()
        .expect("refused");
        assert_eq!(
            twice,
            "edit 1's `old` appears 2 times in `tray` (first at lines 1 and 3), so nothing was changed. \
             Give more of the lines around it so it appears exactly once."
        );
        let never = service::apply_edits(
            text,
            &[
                service::Edit { old: "const wall = 2;".into(), new: "const wall = 3;".into() },
                service::Edit { old: "const wall = 2;".into(), new: "const wall = 4;".into() },
            ],
            "the script on screen",
        )
        .err()
        .expect("the first edit consumed it");
        assert!(never.starts_with("edit 2's `old` appears nowhere in the script on screen, so nothing was changed."), "{never}");
        let empty = service::apply_edits(text, &[service::Edit { old: String::new(), new: "x".into() }], "`tray`")
            .err()
            .unwrap();
        assert_eq!(empty, "edit 1's `old` is empty; give the text to replace.");
        let (edited, loosely) = service::apply_edits(
            text,
            &[
                service::Edit { old: "const wall = 2;".into(), new: "const wall = 3;".into() },
                service::Edit { old: "const wall2 = 2;\n".into(), new: String::new() },
            ],
            "`tray`",
        )
        .unwrap();
        assert_eq!(edited, "const wall = 3;\nconst lid = box(1, 1, wall);\nreturn lid;");
        assert!(loosely.is_empty());
        assert!(never.contains("The nearest line is 1: `const wall = 3;`."), "{never}");
    }

    /// Haiku and Sonnet missed `old` in four bench trials, mostly on a second
    /// edit after the first changed the spacing or the quotes. Read loosely,
    /// an `old` found once is applied and named; found twice, it is refused.
    #[test]
    fn an_edit_whose_spacing_or_quotes_differ_applies_once_and_says_so() {
        let text = "const plate = box(80,  40, 6);\nconst hole = holeFor('M5', 6)\n  .at(10, 10, 3);\nreturn plate.cut(hole);";
        let (edited, loosely) = service::apply_edits(
            text,
            &[
                service::Edit { old: "box(80, 40, 6)".into(), new: "box(90, 40, 6)".into() },
                service::Edit { old: "holeFor(\"M5\", 6) .at(10, 10, 3)".into(), new: "holeFor(\"M6\", 6).at(10, 10, 3)".into() },
            ],
            "`plate`",
        )
        .unwrap();
        assert_eq!(edited, "const plate = box(90, 40, 6);\nconst hole = holeFor(\"M6\", 6).at(10, 10, 3);\nreturn plate.cut(hole);");
        assert_eq!(loosely, vec![1, 2]);

        let twice = service::apply_edits("box(1,  1, 1);\nbox(1,\t1, 1);", &[service::Edit { old: "box(1, 1, 1)".into(), new: "x".into() }], "`p`")
            .err()
            .expect("two loose matches are refused, never guessed");
        assert!(twice.starts_with("edit 1's `old` appears 2 times in `p`"), "{twice}");
    }

    const PLATE_PART: &str = "// the part\nimport { plate, W } from \"./lib.js\";\nreturn plate(W, 30);";
    const PLATE_LIB: &str = "/** A plate with a hole through its middle. */\nexport function plate(w, d) {\n  return box(w, d, 3);\n}\nexport const W = 40; // the width\n";

    /// The frames a part names are listed beside its source, from every file,
    /// one written out once; a name built in a loop is not, and a read of one
    /// file leaves them out.
    #[test]
    fn a_part_lists_the_anchors_it_writes_out() {
        projects::tests::scoped(|_| {
            let part = "import { mounts } from \"./lib.js\";\nconst board = box(21, 51, 1);\nboard.anchor(\"usb\", board.face(\"-y\"));\nboard.anchor(\"usb\");\nreturn mounts(board);\n";
            let lib = "export const mounts = (b) => {\n  for (const i of [1, 2]) b.anchor(`hole${i}`, b.face(\"+z\"));\n  return b.anchor(\"led\", b.face(\"+z\"));\n};\n";
            projects::create("board", part).unwrap();
            projects::write_file("board", "lib.js", lib).unwrap();
            let read = |value: serde_json::Value| {
                run(Parcad::new().read_project(Parameters(serde_json::from_value(value).expect("a request")))).expect("read").0
            };
            assert_eq!(read(serde_json::json!({ "name": "board" })).anchors, ["usb :3", "led :3 of lib.js"]);
            assert!(read(serde_json::json!({ "name": "board", "file": "lib.js" })).anchors.is_empty());
        })
    }

    /// A project in several files reads as an outline and its part.js, then
    /// one file, a range of one, or one export, each numbered.
    #[test]
    fn a_project_in_several_files_reads_as_an_outline_then_one_file_at_a_time() {
        projects::tests::scoped(|_| {
            projects::create("plate", PLATE_PART).unwrap();
            projects::write_file("plate", "lib.js", PLATE_LIB).unwrap();
            let read = |value: serde_json::Value| {
                run(Parcad::new().read_project(Parameters(serde_json::from_value(value).expect("a request")))).expect("read").0
            };
            let whole = read(serde_json::json!({ "name": "plate" }));
            assert_eq!(whole.script.as_deref(), Some(PLATE_PART));
            let lib = whole.outline.iter().find(|file| file.file == "lib.js").expect("lib.js outlined");
            assert_eq!(lib.exports, ["plate(w, d) :2 A plate with a hole through its middle.", "W = 40 :5 the width"]);
            let part = whole.outline.iter().find(|file| file.file == "part.js").expect("part.js outlined");
            assert_eq!(part.imports, ["lib.js"]);

            let one = read(serde_json::json!({ "name": "plate", "symbol": "plate" }));
            assert_eq!(one.file.as_deref(), Some("lib.js"));
            assert_eq!(one.lines, Some([2, 4]));
            assert!(one.script.as_deref().unwrap().starts_with("2  export function plate(w, d) {"), "{:?}", one.script);

            let range = read(serde_json::json!({ "name": "plate", "file": "lib.js", "lines": [5, 9] }));
            assert_eq!(range.script.as_deref(), Some("5  export const W = 40; // the width\n"));
            assert_eq!(range.lines, Some([5, 5]));

            let missing = run(Parcad::new().read_project(Parameters(
                serde_json::from_value(serde_json::json!({ "name": "plate", "symbol": "plat" })).unwrap(),
            )))
            .err()
            .expect("refused");
            assert!(missing.message.contains("no file of `plate` exports or declares plat"), "{}", missing.message);
        })
    }

    /// An edit that does not build is refused before anything is written:
    /// part.js is as it was, and no snapshot was taken.
    #[test]
    fn a_failed_edit_writes_nothing() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                projects::create("tray", "return box(1,1,1);").unwrap();
                let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "tray",
                    "edits": [{ "old": "return box(1,1,1);", "new": "return box(" }],
                })))));
                assert!(refusal.contains("did not parse"), "{refusal}");
                assert_eq!(projects::read("tray").unwrap(), "return box(1,1,1);");
                assert!(crate::versions::snapshots("tray").unwrap().is_empty(), "nothing was kept, because nothing was replaced");
                // The same through the screen: the revision does not move.
                let before = session::push(Some("tray".into()), "return box(1,1,1);".into(), "tab-a".into(), None);
                let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "@session",
                    "edits": [{ "old": "box(1,1,1)", "new": "box(" }],
                })))));
                assert!(refusal.contains("did not parse"), "{refusal}");
                assert_eq!(session::get().revision, before.revision);
                assert_eq!(session::get().script, "return box(1,1,1);");
            })
        })
    }

    /// An edit carrying the hash of text the user has since changed is
    /// refused naming both hashes, and nothing is written.
    #[test]
    fn an_expect_sha256_that_no_longer_matches_is_refused() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                projects::create("tray", "return box(1,1,1);").unwrap();
                let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "tray",
                    "expect_sha256": "000000000000",
                    "edits": [{ "old": "box(1,1,1)", "new": "box(2,2,2)" }],
                })))));
                assert!(
                    refusal.starts_with("`tray` is now 95bebadc1faf, not 000000000000: it changed since you last read it"),
                    "{refusal}"
                );
                assert!(refusal.contains("read_project"), "{refusal}");
                assert_eq!(projects::read("tray").unwrap(), "return box(1,1,1);");
                assert!(crate::versions::snapshots("tray").unwrap().is_empty());
                // A hash too short to mean anything is refused the same way.
                let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "tray", "expect_sha256": "95be",
                    "edits": [{ "old": "box(1,1,1)", "new": "box(2,2,2)" }],
                })))));
                assert!(refusal.contains("not 95be:"), "{refusal}");
                // The matching hash, in either length, is accepted as far as
                // the edit; a bad edit is then the refusal, proving the hash passed.
                for hash in ["95bebadc1faf", "95BEBADC1FAF", "95bebadc1faf0123456789"] {
                    let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
                        "project": "tray", "expect_sha256": hash,
                        "edits": [{ "old": "nowhere", "new": "x" }],
                    })))));
                    assert!(refusal.starts_with("edit 1's `old` appears nowhere"), "{hash}: {refusal}");
                }
                // A project that is open on screen with unsaved changes is not
                // edited on disk under the user.
                session::push(Some("tray".into()), "return box(1,1,2);".into(), "tab-a".into(), None);
                let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "tray",
                    "edits": [{ "old": "box(1,1,1)", "new": "box(2,2,2)" }],
                })))));
                assert!(refusal.starts_with("`tray` is open on the user's screen with changes that are not in its part.js"), "{refusal}");
                assert!(refusal.contains("\"@session\""), "{refusal}");
                assert_eq!(projects::read("tray").unwrap(), "return box(1,1,1);");
            })
        })
    }

    /// `edits` is empty means the caller wanted evaluate_part.
    #[test]
    fn an_edit_with_nothing_to_change_names_evaluate_part() {
        let refusal = refused(run(Parcad::new().edit_part(edit_request(serde_json::json!({
            "project": "tray", "edits": [],
        })))));
        assert!(refusal.contains("evaluate_part"), "{refusal}");
        assert_eq!(cause_of("invalid_request", &refusal), "no_edits");
    }

    /// The instruction and the descriptions send a model to edit_part rather
    /// than back to a whole script.
    #[test]
    fn every_change_after_the_first_is_an_edit() {
        assert!(instructions(Screen::App, None).contains("Every change after the first is an edit_part"));
        let tools = Parcad::new().tool_router.list_all();
        let description = |name: &str| tools.iter().find(|t| t.name == name).unwrap().description.clone().unwrap_or_default();
        assert!(description("set_script").contains("edit_part with project \"@session\""));
        assert!(description("save_project").contains("For a part already saved, edit_part changes the lines it names"));
        assert!(description("evaluate_part").contains("edit_part is the tool that saves"));
        assert!(description("edit_part").contains("evaluate_part with the same `project` and `edits` tries a change without saving it"));
        // The seven script-taking tools all take a project and edits.
        for name in [
            "evaluate_part", "measure_wall_thickness", "probe_part", "export_part",
            "inspect_treatment_target", "list_entities", "check_fit",
        ] {
            let schema = serde_json::to_value(&tools.iter().find(|t| t.name == name).unwrap().input_schema).unwrap();
            let properties = schema["properties"].as_object().unwrap();
            assert!(properties.contains_key("project") && properties.contains_key("edits"), "{name}");
            assert!(!schema["required"].as_array().is_some_and(|r| r.iter().any(|v| v == "script")), "{name} still requires script");
        }
    }

    /// A save fills the build cache; a `project` evaluate of the same part
    /// finds it there and runs no second kernel build.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_project_build_reuses_the_cache_a_save_filled() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                let _cache = service::tests::own_build_cache(&[&tenant::current()]);
                let script = "return box(10, 20, 30).tag(\"block\");";
                let saved = run(Parcad::new().save_project(Parameters(Args(SaveRequest {
                    file: None,
                    name: "block".into(),
                    script: script.into(),
                    timeout_s: None,
                    allow_failing: None,
                }))))
                .expect("saved");
                assert!(saved.0.built);
                let request: Args<EvaluateRequest> =
                    serde_json::from_value(serde_json::json!({ "project": "block" })).unwrap();
                let reply = run(Parcad::new().evaluate_part(Parameters(request))).expect("built");
                let measured = reply.structured_content.unwrap();
                assert_eq!(measured["reused_build"], true, "{measured}");
                assert_eq!(measured["volume_mm3"], 6000.0);
                assert_eq!(measured["script_sha256"], service::script_sha256(script));
                // With edits, a different text, and a different hash.
                let request: Args<EvaluateRequest> = serde_json::from_value(serde_json::json!({
                    "project": "block", "edits": [{ "old": "30", "new": "40" }],
                }))
                .unwrap();
                let measured = run(Parcad::new().evaluate_part(Parameters(request))).unwrap().structured_content.unwrap();
                assert_eq!(measured["volume_mm3"], 8000.0);
                assert_ne!(measured["reused_build"], true, "a different text is a different build");
                assert_ne!(measured["script_sha256"], service::script_sha256(script));
                assert_eq!(projects::read("block").unwrap(), script, "a what-if writes nothing");
            })
        })
    }

    /// A part saved or edited and never opened has its picture, of the part as
    /// it opens and as it now is; a loose script has no folder to keep one in.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_save_and_an_edit_leave_a_picture_of_the_part_as_it_now_is() {
        projects::tests::scoped(|root| {
            session::tests::scoped(|| {
                let _cache = service::tests::own_build_cache(&[&tenant::current()]);
                let save = |name: &str, script: &str| {
                    let request = serde_json::json!({ "name": name, "script": script, "allow_failing": "a picture is drawn all the same" });
                    run(Parcad::new().save_project(Parameters(serde_json::from_value(request).unwrap()))).expect("saved").0
                };
                let edit = |request: serde_json::Value| run(Parcad::new().edit_part(edit_request(request))).expect("edited");
                let drawn = |name: &str| projects::pictured(name).unwrap().and_then(|drawn| drawn.source);
                let current = |name: &str| Some(projects::digest(name).unwrap());
                // Without the entries that say what it was drawn from, equal bytes are equal pixels.
                let pixels = |name: &str| crate::png_text::with_text(&projects::preview(name).unwrap(), &[]).unwrap();

                assert!(save("block", "return box(10, 20, 30);").built);
                assert_eq!(drawn("block"), current("block"));
                let first = pixels("block");
                edit(serde_json::json!({ "project": "block", "edits": [{ "old": "30", "new": "4" }] }));
                assert_eq!(drawn("block"), current("block"));
                assert_ne!(pixels("block"), first);

                // An edit measured in one variant is still drawn as the part opens.
                let sizes = "const p = partParams({ width: 80 }, { variants: { usual: {}, narrow: { width: 20 } } });\nreturn box(p.width, 40, 10);";
                save("sizes", sizes);
                edit(serde_json::json!({ "project": "sizes", "variant": "narrow", "edits": [{ "old": "40, 10", "new": "40, 12" }] }));
                save("usual", "return box(80, 40, 12);");
                assert_eq!(drawn("sizes"), current("sizes"));
                assert_eq!(pixels("sizes"), pixels("usual"));

                assert!(!save("broken", "return box(").built);
                assert_eq!(drawn("broken"), None);
                std::fs::write(root.join("loose.js"), "return box(1, 1, 1);").unwrap();
                assert!(save("loose", "return box(2, 2, 2);").built);
                assert!(projects::preview("loose").is_err());
            })
        })
    }

    /// The same graph under two accounts is two builds: `reused_build` never
    /// reports another account's.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_build_is_reused_within_an_account_and_never_across() {
        fn evaluate() -> serde_json::Value {
            let request: Args<EvaluateRequest> =
                serde_json::from_value(serde_json::json!({ "script": "return box(10, 20, 30);" })).unwrap();
            run(Parcad::new().evaluate_part(Parameters(request))).expect("built").structured_content.unwrap()
        }
        let tenants = tenant::tests::fresh_root("tenants");
        // Ids of this test's own: the cache is handed out by id, and the one
        // shared by both accounts is what proves the key tells them apart.
        let a = tenant::tests::hosted_at("reuse-a", &tenants);
        let b = tenant::tests::hosted_at("reuse-b", &tenants);
        let _cache = service::tests::own_build_cache(&[&a, &b]);
        assert_ne!(tenant::tests::as_build(a.clone(), evaluate)["reused_build"], true);
        assert_eq!(tenant::tests::as_build(a, evaluate)["reused_build"], true, "the account's own build is reused");
        let other = tenant::tests::as_build(b, evaluate);
        assert_ne!(other["reused_build"], true, "another account's build is not");
        assert_eq!(other["volume_mm3"], 6000.0);
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// Two accounts export `part.stl`: two files, each under its own root.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn each_account_exports_into_its_own_folder() {
        fn export() -> Exported {
            let request: Args<ExportRequest> = serde_json::from_value(serde_json::json!({
                "script": "return box(10, 20, 30);", "format": "stl",
            }))
            .unwrap();
            run(Parcad::new().export_part(Parameters(request))).expect("exported").0.measured
        }
        let tenants = tenant::tests::fresh_root("tenants");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        let on_a = tenant::tests::as_build(a.clone(), export);
        let on_b = tenant::tests::as_build(b.clone(), export);
        let folder = on_a.path.strip_prefix(".exports/").and_then(|rest| rest.strip_suffix("/part.stl")).expect("under a folder of its own");
        assert_eq!(folder.len(), 12, "shown relative to the account's root, under its bytes' folder: {}", on_a.path);
        assert_eq!(on_a.after_printing, None, "no edge, no word about send_feedback");
        let behind_an_edge = tenant::tests::as_build(a.clone(), || {
            let request: Args<ExportRequest> =
                serde_json::from_value(serde_json::json!({ "script": "return box(10, 20, 30);", "format": "stl" })).unwrap();
            let parcad = Parcad::new().with_capability(service::capability(true).with_courier(true));
            run(parcad.export_part(Parameters(request))).expect("exported").0.measured
        });
        assert_eq!(behind_an_edge.after_printing, Some(AFTER_PRINTING));
        assert_eq!(on_b.path, on_a.path, "the same bytes are the same name, each under its own root");
        assert!(a.root.join(&on_a.path).is_file());
        assert!(b.root.join(&on_b.path).is_file());
        assert_eq!(
            crate::signing::tests::verified(&tenant::tests::links(), on_a.url.as_deref().unwrap()),
            (format!("https://cad.example.test/api/exports/{folder}/part.stl"), Some(a.id.clone())),
            "the public host and the route, signed for the account that wrote it"
        );

        let plain_http = tenant::PublicHost::parse("http://127.0.0.1:4398").unwrap();
        let plain_links = Arc::new(crate::signing::tests::links(plain_http));
        let c = tenant::Tenant::hosted(tenant::TenantId::new("c").unwrap(), &tenants, &plain_links, &tenant::Policy::hosted());
        std::fs::create_dir_all(&c.root).unwrap();
        let on_c = tenant::tests::as_build(Arc::new(c), export);
        assert_eq!(
            crate::signing::tests::verified(&plain_links, on_c.url.as_deref().unwrap()),
            (format!("http://127.0.0.1:4398/api/exports/{folder}/part.stl"), Some(tenant::TenantId::new("c").unwrap())),
            "a plain-HTTP host under test"
        );
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn a_third_refused_build_in_a_row_offers_send_feedback_behind_an_edge() {
        let refused = || refused_in_the_result(invalid("node 2 (line 5, untagged) subtracts node 1 (while lowering the graph)"));
        let failed = stats::Outcome::Failed { kind: "refused", cause: "other" };
        let texts = |replied: Result<rmcp::model::CallToolResponse, ErrorData>| -> Vec<String> {
            let Ok(rmcp::model::CallToolResponse::Complete(result)) = replied else { panic!("a result") };
            result.content.iter().filter_map(|block| block.as_text()).map(|text| text.text.clone()).collect()
        };
        let account = limits::Account::new(&limits::Limits::hosted());
        assert_eq!(texts(stuck(&account, "evaluate_part", failed, true, refused(), || {})).len(), 1);
        assert_eq!(texts(stuck(&account, "edit_part", failed, true, refused(), || {})).len(), 1);
        assert_eq!(texts(stuck(&account, "read_docs", failed, true, refused(), || {})).len(), 1, "only a build counts");
        let limited = stats::Outcome::Limited("same_call");
        assert_eq!(texts(stuck(&account, "evaluate_part", limited, true, refused(), || {})).len(), 1, "a limit is not the part's refusal");
        let third = texts(stuck(&account, "evaluate_part", failed, true, refused(), || {}));
        assert_eq!(third.len(), 2, "{third:?}");
        assert!(third[0].starts_with("3 builds in a row were refused") && third[0].contains("send_feedback"), "{third:?}");
        assert!(third[1].starts_with("node 2 (line 5"), "{third:?}");
        let built = || Ok(rmcp::model::CallToolResult::success(vec![rmcp::model::ContentBlock::text("{}")]).into());
        assert_eq!(texts(stuck(&account, "edit_part", stats::Outcome::Answered, true, built(), || {})), vec!["{}".to_string()]);
        assert_eq!(texts(stuck(&account, "evaluate_part", failed, true, refused(), || {})).len(), 1, "a build that built ends the run");

        let on_a_machine_of_ones_own = limits::Account::new(&limits::Limits::hosted());
        for _ in 0..4 {
            assert_eq!(texts(stuck(&on_a_machine_of_ones_own, "evaluate_part", failed, false, refused(), || {})).len(), 1, "no send_feedback, no offer");
        }
    }

    /// An `Mcp-Session-Id` minted under one account is no session under
    /// another, and the refusal comes from the middleware every request passes.
    struct NoAssets;

    impl Assets for NoAssets {
        fn get(&self, _: &str) -> Option<crate::assets::Asset> {
            None
        }
        fn how_to_embed(&self) -> String {
            String::new()
        }
    }

    /// The body `/mcp` reads is bounded by the account: 1 MB on a server, with
    /// the limit in the refusal; a local user's 32 MB is untouched.
    #[test]
    fn a_body_past_the_accounts_limit_is_refused_naming_the_limit() {
        let tenants = tenant::tests::fresh_root("tenants");
        let five_mb = axum::body::Body::from("x".repeat(5 * 1024 * 1024));
        let post = |tenant: Arc<tenant::Tenant>, body: axum::body::Body| {
            let mut request = axum::http::Request::builder()
                .method("POST")
                .uri("/mcp")
                .header("content-type", "application/json")
                .body(body)
                .unwrap();
            request.extensions_mut().insert(tenant);
            let mut router = service(Arc::new(NoAssets), &[], Around::default());
            run(tower_service::Service::call(&mut router, request)).expect("the router answers")
        };
        let refused = post(tenant::tests::hosted_at("a", &tenants), five_mb);
        assert_eq!(refused.status(), axum::http::StatusCode::PAYLOAD_TOO_LARGE);
        let text = String::from_utf8_lossy(&run(axum::body::to_bytes(refused.into_body(), 4096)).unwrap()).into_owned();
        assert!(text.contains("larger than 1.0 MB, the most this server reads"), "the refusal names the limit: {text}");

        let local = post(tenant::tests::local_at(&tenants), axum::body::Body::from("x".repeat(5 * 1024 * 1024)));
        assert_ne!(local.status(), axum::http::StatusCode::PAYLOAD_TOO_LARGE, "a local user's limit is still 32 MB");
        let _ = std::fs::remove_dir_all(&tenants);
    }

    #[test]
    fn a_session_minted_for_one_account_is_refused_under_another() {
        let tenants = tenant::tests::fresh_root("tenants");
        let a = tenant::tests::hosted_at("a", &tenants);
        let b = tenant::tests::hosted_at("b", &tenants);
        tenant::scope(a.clone(), || note_session("s-1", Some("claude 1.0".into())));
        assert_eq!(tenant::scope(a.clone(), || note_request(Some("s-1"), false, b"{}")), Ok(None));
        assert_eq!(tenant::scope(a, status).clients, 1);
        assert_eq!(tenant::scope(b.clone(), status).clients, 0, "the session is not counted for the other account");

        let mut request = axum::http::Request::builder()
            .method("POST")
            .uri("/mcp")
            .header("mcp-session-id", "s-1")
            .header("content-type", "application/json")
            .body(axum::body::Body::from("{}"))
            .unwrap();
        request.extensions_mut().insert(b);
        let mut router = service(Arc::new(NoAssets), &[], Around::default());
        let response = run(tower_service::Service::call(&mut router, request)).expect("the router answers");
        assert_eq!(response.status(), axum::http::StatusCode::NOT_FOUND);
        let body = run(axum::body::to_bytes(response.into_body(), 4096)).unwrap();
        let text = String::from_utf8_lossy(&body);
        assert!(text.contains("no such session \"s-1\""), "{text}");
        assert!(text.contains("initialize again"), "the refusal names the fix: {text}");
        let _ = std::fs::remove_dir_all(&tenants);
    }

    /// An edit is built, measured and then written: the file holds the new
    /// text, the old text is a snapshot, and the reply says what was done.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn an_edit_is_built_measured_and_then_written() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                projects::create("block", "return box(10, 20, 30);").unwrap();
                let reply = run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "block",
                    "expect_sha256": service::script_sha256("return box(10, 20, 30);"),
                    "edits": [{ "old": "30", "new": "40" }],
                }))))
                .expect("built and written");
                let measured = reply.structured_content.unwrap();
                assert_eq!(measured["volume_mm3"], 8000.0);
                assert_eq!(measured["edits_applied"], 1);
                assert_eq!(measured["script_sha256"], service::script_sha256("return box(10, 20, 40);"));
                assert!(measured["path"].as_str().unwrap().ends_with("part.js"));
                assert!(measured.get("on_screen").is_none(), "not open on screen, so not put there");
                assert_eq!(projects::read("block").unwrap(), "return box(10, 20, 40);");
                let kept = crate::versions::snapshots("block").unwrap();
                assert_eq!(kept.len(), 1);
                assert_eq!(std::fs::read_to_string(&kept[0].path).unwrap(), "return box(10, 20, 30);");
                assert_eq!(measured["snapshot"], kept[0].path);
                let drawn = projects::pictured("block").unwrap().expect("a picture, though no window is open");
                assert_eq!(drawn.source, projects::digest("block").ok(), "of the text as it now is");
            })
        })
    }

    /// The door: a part whose own check fails is not exported, saved or
    /// written by an edit, and the refusal names the check and what was
    /// measured; `allow_failing` opens it and the reason is in the reply. A
    /// screen edit is not gated.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_failing_check_refuses_the_file_unless_told_why() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/checked-holder.js")).unwrap();
                let named = "clear plate↔stack atLeast 0.2 measured 0.13 mm (coins must not bind on the plate)";

                let refused = run(Parcad::new().save_project(Parameters(Args(SaveRequest {
                    file: None,
                    name: "holder".into(),
                    script: script.clone(),
                    timeout_s: None,
                    allow_failing: None,
                }))))
                .err()
                .expect("refused");
                assert!(refused.message.starts_with("save_project refused: 1 of the part's own check fails — "), "{}", refused.message);
                assert!(refused.message.contains(named), "{}", refused.message);
                assert!(projects::read("holder").is_err(), "nothing was written");

                let saved = run(Parcad::new().save_project(Parameters(Args(SaveRequest {
                    file: None,
                    name: "holder".into(),
                    script: script.clone(),
                    timeout_s: None,
                    allow_failing: Some("the user accepts coins binding on this plate".into()),
                }))))
                .expect("saved over the failing check");
                assert_eq!(saved.0.allow_failing.as_deref(), Some("the user accepts coins binding on this plate"));
                let checks = saved.0.verdicts.checks.as_ref().expect("the verdict rides with the save");
                assert_eq!((checks.verdict, checks.passed, checks.failed[0].measured_mm), ("failed", 4, Some(0.13)));
                assert_eq!(projects::read("holder").unwrap(), script);

                let export = |allow: Option<&str>| {
                    let request: Args<ExportRequest> = serde_json::from_value(serde_json::json!({
                        "project": "holder", "format": "stl", "allow_failing": allow,
                    }))
                    .unwrap();
                    run(Parcad::new().export_part(Parameters(request)))
                };
                let refused = export(None).err().expect("refused");
                assert!(refused.message.starts_with("export_part refused: "), "{}", refused.message);
                assert!(refused.message.contains(named), "{}", refused.message);
                let exported = export(Some("printing a test piece")).expect("exported over the failing check").0;
                assert_eq!(exported.measured.allow_failing.as_deref(), Some("printing a test piece"));
                assert_eq!(exported.measured.verdicts.checks.as_ref().unwrap().verdict, "failed");
                assert!(std::path::Path::new(&exported.measured.path).exists(), "a local reply's path is the file itself");
                assert_eq!(exported.measured.url, None, "and a local reply carries no url");

                // An edit that keeps the check failing is refused before the
                // write; one with a reason lands; one that fixes the part needs none.
                let edit = |edits: serde_json::Value, allow: Option<&str>| {
                    run(Parcad::new().edit_part(edit_request(serde_json::json!({
                        "project": "holder", "edits": edits, "allow_failing": allow,
                    }))))
                };
                let refused = edit(serde_json::json!([{ "old": "coins must not bind", "new": "coins must not stick" }]), None).err().expect("refused");
                assert!(refused.message.starts_with("edit_part refused: "), "{}", refused.message);
                assert_eq!(projects::read("holder").unwrap(), script, "refused before the write");
                let measured = edit(serde_json::json!([{ "old": "coins must not bind", "new": "coins must not stick" }]), Some("wording only")).unwrap().structured_content.unwrap();
                assert_eq!(measured["allow_failing"], "wording only");
                assert_eq!(measured["checks"]["verdict"], "failed");
                assert!(projects::read("holder").unwrap().contains("must not stick"));
                let measured = edit(serde_json::json!([{ "old": "13.13", "new": "13.5" }]), None).unwrap().structured_content.unwrap();
                assert_eq!(measured["checks"]["verdict"], "passed");
                assert!(measured.get("allow_failing").is_none());
                assert!(projects::read("holder").unwrap().contains("13.5"));

                // The screen is a proposal: never gated.
                session::push(Some("holder".into()), script.clone(), "tab-a".into(), None);
                let measured = run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "@session", "edits": [{ "old": "13.13", "new": "13.1" }],
                }))))
                .expect("a screen edit is never refused for a check")
                .structured_content
                .unwrap();
                assert_eq!(measured["checks"]["failed"][0]["measured_mm"], 0.1);
            })
        })
    }

    /// The door reads every variant a part declares: one that fails refuses the
    /// save, the edit and the export of a part that passes as it opens, and the
    /// refusal names the variant.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_failing_variant_refuses_the_write_though_the_part_opens_passing() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/board-box.js")).unwrap();
                let named = "refused: in variant \"narrow\", 1 of the part's own check fails — clear board↔tray atLeast 1 measured 0.5 mm";
                let save = |script: &str, allow: Option<&str>| {
                    run(Parcad::new().save_project(Parameters(Args(SaveRequest {
                        file: None,
                        name: "box".into(),
                        script: script.into(),
                        timeout_s: None,
                        allow_failing: allow.map(str::to_string),
                    }))))
                };
                let refused = save(&script, None).err().expect("refused");
                assert!(refused.message.starts_with(&format!("save_project {named}")), "{}", refused.message);
                assert!(projects::read("box").is_err(), "nothing was written");
                let saved = save(&script, Some("the user keeps the narrow one to show it")).expect("saved with a reason").0;
                assert_eq!(saved.verdicts.checks.as_ref().unwrap().verdict, "passed", "the verdicts are the part's as it opens");
                assert_eq!(saved.variants, ["usual: passed", "open: passed", "narrow: failed"]);

                let edit = |old: &str, new: &str| {
                    run(Parcad::new().edit_part(edit_request(serde_json::json!({ "project": "box", "edits": [{ "old": old, "new": new }] }))))
                };
                let refused = edit("const HEIGHT = 20;", "const HEIGHT = 22;").err().expect("refused");
                assert!(refused.message.starts_with(&format!("edit_part {named}")), "{}", refused.message);
                let measured = edit("narrow: { width: 65 }", "narrow: { width: 68 }").expect("every variant passes").structured_content.unwrap();
                assert_eq!((&measured["variants"]["verdict"], &measured["variants"]["judged"]), (&serde_json::json!("passed"), &serde_json::json!("3 of 3")));
                assert_eq!(measured["checks"]["verdict"], "passed", "beside the whole reply for the part as it opens");

                let export = |variant: Option<&str>| {
                    let request: Args<ExportRequest> =
                        serde_json::from_value(serde_json::json!({ "project": "box", "format": "stl", "variant": variant })).unwrap();
                    run(Parcad::new().export_part(Parameters(request))).map(|reply| reply.0)
                };
                let narrow = export(Some("narrow")).expect("exported");
                assert!(narrow.measured.path.ends_with("box-narrow.stl"), "{}", narrow.measured.path);
                assert_eq!((narrow.variant.as_deref(), narrow.measured.measured.size[0]), (Some("narrow"), 68.0));
                assert!(export(None).expect("exported").measured.path.ends_with("box.stl"), "the one it opens as keeps the part's name");
            })
        })
    }

    /// A reply about one variant says which, and that the others were not judged.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_reply_about_one_variant_names_the_ones_it_did_not_judge() {
        let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/board-box.js")).unwrap();
        let evaluate = |extra: serde_json::Value| {
            let mut request = serde_json::json!({ "script": script });
            request.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
            run(Parcad::new().evaluate_part(Parameters(serde_json::from_value(request).unwrap()))).unwrap()
        };
        let reply = evaluate(serde_json::json!({ "variant": "narrow" })).structured_content.unwrap();
        assert_eq!(reply.as_object().unwrap().keys().next().unwrap(), "variants");
        assert_eq!((&reply["variants"]["built"], &reply["variants"]["not_judged"]), (&serde_json::json!("narrow"), &serde_json::json!(["usual", "open"])));
        assert_eq!(reply["checks"]["verdict"], "failed");
        let all = evaluate(serde_json::json!({ "variant": "all", "views": ["iso"], "image_size": 128 }));
        assert_eq!(all.content.len(), 4, "the rows, and a picture of each variant");
        let rows = &all.structured_content.unwrap()["variants"]["rows"];
        assert_eq!(rows[2]["views"][0]["view"], "iso");
        assert!(rows[0].get("named_bodies").is_none(), "a row is short");
    }

    /// A close-up of a feature one variant lacks is refused in that row, and in the whole reply only where none has it.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn a_variant_without_the_feature_is_the_only_one_not_drawn() {
        let script = "const { lug } = partParams({ lug: 1 }, { variants: { full: {}, plain: { lug: 0 } } });\n\
                      const plate = box(40, 40, 6);\nreturn lug ? plate.union(box(8, 8, 8).at(0, 0, 6).tag(\"lug\")) : plate;";
        let evaluate = |tag: &str| {
            let request = serde_json::json!({ "script": script, "variant": "all", "views": [{ "tag": tag }], "image_size": 128 });
            run(Parcad::new().evaluate_part(Parameters(serde_json::from_value(request).unwrap())))
        };
        let reply = evaluate("lug").expect("one of them has it");
        assert_eq!(reply.content.len(), 2, "the rows, and one picture");
        let rows = &reply.structured_content.unwrap()["variants"]["rows"];
        assert_eq!(rows[0]["views"][0]["close_up"]["of"], "lug");
        assert!(rows[1]["not_drawn"].as_str().unwrap().contains("no close-up of tag \"lug\""), "{rows}");
        assert!(rows[1].get("views").is_none());
        assert!(evaluate("slot").err().expect("none has it").message.contains("no close-up of tag \"slot\""));
    }

    /// An edit to the screen is an ordinary revision: every window is told,
    /// the text before it is kept, and the file is not touched.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn an_edit_to_the_screen_is_an_ordinary_revision() {
        projects::tests::scoped(|_| {
            session::tests::scoped(|| {
                projects::create("block", "return box(10, 20, 30);").unwrap();
                let before = session::push(Some("block".into()), "return box(10, 20, 30);".into(), "tab-a".into(), None);
                let mut events = session::subscribe();
                let reply = run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "@session",
                    "edits": [{ "old": "30", "new": "40" }],
                }))))
                .expect("built and shown");
                let measured = reply.structured_content.unwrap();
                assert_eq!(measured["volume_mm3"], 8000.0);
                let now = session::get();
                assert_eq!(now.revision, before.revision + 1);
                assert_eq!(now.script, "return box(10, 20, 40);");
                assert_eq!(now.origin, session::AGENT_ORIGIN);
                assert_eq!(events.try_recv().unwrap(), now, "every window was told");
                assert_eq!(measured["on_screen"]["revision"], now.revision);
                assert_eq!(measured["on_screen"]["script_sha256"], measured["script_sha256"]);
                assert!(measured.get("path").is_none());
                assert_eq!(projects::read("block").unwrap(), "return box(10, 20, 30);", "the screen, not the file");
                let kept = crate::versions::snapshots("block").unwrap();
                assert_eq!(std::fs::read_to_string(&kept[0].path).unwrap(), "return box(10, 20, 30);");
                // Editing the saved part while it is open, and unchanged on
                // screen, puts the edit on screen too.
                session::push(Some("block".into()), "return box(10, 20, 30);".into(), "tab-a".into(), None);
                let reply = run(Parcad::new().edit_part(edit_request(serde_json::json!({
                    "project": "block",
                    "edits": [{ "old": "20", "new": "25" }],
                }))))
                .expect("built, written and shown");
                let measured = reply.structured_content.unwrap();
                assert_eq!(projects::read("block").unwrap(), "return box(10, 25, 30);");
                assert_eq!(session::get().script, "return box(10, 25, 30);");
                assert_eq!(measured["on_screen"]["revision"], session::get().revision);
            })
        })
    }

    /// `bodies` lists the bodies named and the pairs with them; a name the
    /// part lacks is refused with the names it has, before anything is built
    /// twice or written.
    #[test]
    #[ignore = "needs the kernel worker"]
    fn bodies_lists_what_the_budget_left_out() {
        let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/scripts/pantry-rack.js")).unwrap();
        let evaluate = |bodies: serde_json::Value| {
            let request: Args<EvaluateRequest> =
                serde_json::from_value(serde_json::json!({ "script": script, "bodies": bodies, "timeout_s": 120 })).unwrap();
            run(Parcad::new().evaluate_part(Parameters(request)))
        };
        let reply = evaluate(serde_json::json!(["jar4e"])).expect("built").structured_content.unwrap();
        let names: Vec<&str> = reply["named_bodies"].as_array().unwrap().iter().map(|b| b["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["jar4e"]);
        let pairs = reply["between_bodies"].as_array().unwrap();
        assert_eq!((pairs[0]["a"].as_str(), pairs[0]["verdict"].as_str()), (Some("shelf4"), Some("touching")), "what it stands on, first");
        assert!(pairs.iter().all(|p| p["a"] == "jar4e" || p["b"] == "jar4e"));
        let refused = refused(evaluate(serde_json::json!(["jar9"])));
        assert!(refused.contains("this part has no body named `jar9`; its bodies are `left`, `right`, `back`"), "{refused}");
    }
}
