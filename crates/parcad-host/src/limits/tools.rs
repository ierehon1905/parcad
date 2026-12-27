//! Which limit each tool's calls count against.

use super::Kind;

/// The tools that reach the kernel, a script or a render. A tool named in
/// neither list counts as a build; a test holds every tool to one of them.
pub const BUILD_TOOLS: &[&str] = &[
    "evaluate_part",
    "edit_part",
    "view_part",
    "list_entities",
    "inspect_treatment_target",
    "probe_part",
    "measure_wall_thickness",
    "export_part",
    "photograph_part",
    "probe_step_export",
    "check_fit",
    "save_project",
    "share_part",
];

/// The tools that read or write a little text and nothing else.
pub const LIGHT_TOOLS: &[&str] = &[
    "read_docs",
    "check_selector",
    "list_projects",
    "read_project",
    "get_session",
    "open_project",
    "my_parts",
    "parts_page",
    "watch_part",
    "set_script",
    "list_snapshots",
    "restore_snapshot",
    "send_feedback",
];

/// Called by the in-chat viewer, not the model: every viewer of a part in a
/// long chat asks for it with the same arguments as it loads, which is no loop.
/// Nor is the list of parts read again each time the person comes back to it.
pub(super) const NOT_A_LOOP: &[&str] = &["view_part", "parts_page"];

pub fn kind(tool: &str) -> Kind {
    if LIGHT_TOOLS.contains(&tool) {
        Kind::Light
    } else {
        Kind::Build
    }
}
