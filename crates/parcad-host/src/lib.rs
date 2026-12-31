//! Everything parcad can do, and the hosts that expose it — with no window in
//! the crate at all.
//!
//! `service` owns every capability. `http` and `mcp` are adapters onto it, and
//! so is the desktop app's IPC layer in `app/src-tauri`, which depends on this
//! crate rather than the other way round. That direction is the point: the
//! headless `parcad serve` and the desktop window run the same router, the same
//! MCP server and the same project folder, and neither can grow a feature the
//! other lacks.
//!
//! A browser tab is the third host. The crate compiles to WebAssembly
//! (`crates/parcad-wasm-host`), with `page` as its transport in place of a
//! socket: the same routes, the same MCP server and the same project folder,
//! kept in the browser's storage.

pub mod arguments;
pub mod assets;
#[cfg(feature = "bucket")]
pub mod bucket;
#[cfg(not(feature = "bucket"))]
#[path = "no_bucket.rs"]
pub mod bucket;
#[cfg(feature = "bucket")]
pub mod far;
#[cfg(not(feature = "bucket"))]
#[path = "no_far.rs"]
pub mod far;
pub mod spare;
mod chat_viewer;
pub mod close_up;
#[cfg(not(target_os = "emscripten"))]
pub mod disk_cache;
pub mod docs;
mod docs_most_read;
pub(crate) mod dsl_sources {
    include!(concat!(env!("OUT_DIR"), "/dsl_sources.rs"));
}
pub mod edge;
/// Not in a browser tab: there is no editor there to hand declarations to, and
/// the page's filesystem is the page's own.
#[cfg(not(target_arch = "wasm32"))]
pub mod editor_types;
mod folder_lock;
pub mod fonts;
pub mod generative;
pub mod guests;
pub mod journal;
pub mod limits;
#[cfg(not(target_os = "emscripten"))]
pub mod http;
pub mod mcp;
mod in_pieces;
mod kept_sessions;
pub mod meshed;
mod mesh_read;
mod mesh_walk;
mod mistakes;
pub mod page;
pub mod parts_page;
pub mod people;
#[cfg(feature = "gpu-photo")]
pub mod live_photo;
pub mod photo;
mod photo_scene;
mod png_text;
pub mod projects;
#[cfg(not(target_os = "emscripten"))]
mod ready;
pub mod reply_budget;
pub mod routes;
mod saving;
pub mod script;
pub mod service;
pub mod service_accounts;
pub mod session;
pub mod shared;
mod shared_page;
pub mod signing;
pub mod stats;
mod stopped;
pub mod storage;
pub mod tenant;
mod unbuilt;
pub mod variants;
pub mod versions;
mod marked_view;
mod part_watch;
mod viewer_pack;
mod verdict_reply;
mod words;
