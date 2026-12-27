//! The builds this process keeps, and what each has been measured and judged
//! to be since: in memory for the turn under way, and on disk after it.

use parcad_evaluation::checks::ChecksReport;
use parcad_evaluation::{MeshMeasures, PrintCheck};
use parcad_occt::MeshFor;
use std::collections::VecDeque;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::Duration;

/// What a build came out of, for the copy of it on disk; a tab keeps none.
#[cfg(not(target_os = "emscripten"))]
pub(super) type MadeBy = Option<crate::disk_cache::MadeBy>;
#[cfg(target_os = "emscripten")]
pub(super) type MadeBy = ();

/// The programs a build started now comes out of: asked before it is built,
/// since the worker may be replaced while it is, or while it is kept.
pub(super) fn made_by_now() -> MadeBy {
    #[cfg(not(target_os = "emscripten"))]
    crate::disk_cache::MadeBy::this_host()
}

/// One exact build of a graph, as the worker returned it.
pub(super) struct Build {
    key: String,
    #[cfg_attr(target_os = "emscripten", allow(dead_code))]
    made_by: MadeBy,
    success: Arc<parcad_occt::Success>,
    /// Welded mesh measurements for `success`'s triangles, reused across warm
    /// hits, `finished()`, and every `measure_next` step without re-welding.
    measures: Option<Arc<MeshMeasures>>,
    /// The print check, once a build has been judged: the sweep is the same
    /// every time for one build, and in a browser tab each sweep is a pause.
    print_check: Option<Option<PrintCheck>>,
    /// The script's own checks, once judged on this build.
    pub(super) checks: Option<ChecksReport>,
    /// The STEP file, once something has asked for it.
    step: Option<Arc<Vec<u8>>>,
    /// The part meshed light, once a chat was sent it so; in memory only.
    glance: Option<Arc<parcad_occt::Success>>,
    wall_ms: u64,
}

/// Recent builds, newest first. A model's turn is evaluate, then render or
/// export or set_script, and the window then evaluates the same graph again:
/// every one of those was a fresh worker, and on a figurine each was most of
/// the 20 s budget. Keyed by the tenant and the whole serialised graph, so a
/// hit is the same part of the same account and never a similar one; failures
/// are not kept, because a timeout is a fact about the machine at the time.
static BUILDS: LazyLock<Builds> = LazyLock::new(Default::default);

pub(super) type Builds = Mutex<VecDeque<Build>>;

/// Builds kept: a handful of graphs, a few megabytes of mesh each.
const BUILDS_KEPT: usize = 8;

/// `work` on the cache the current tenant's builds are kept in: the process's,
/// or the one a test took for its tenants (`tests::own_build_cache`).
pub(super) fn with_builds<T>(work: impl FnOnce(&mut VecDeque<Build>) -> T) -> T {
    #[cfg(test)]
    if let Some(own) = super::tests::own_builds() {
        return work(&mut own.lock().unwrap_or_else(|e| e.into_inner()));
    }
    work(&mut BUILDS.lock().unwrap_or_else(|e| e.into_inner()))
}

/// A build as a caller holds it.
pub(super) struct Built {
    pub key: String,
    pub success: Arc<parcad_occt::Success>,
    measures: Option<Arc<MeshMeasures>>,
    pub step: Option<Arc<Vec<u8>>>,
    pub wall_ms: u64,
    pub reused: bool,
    /// Read back from disk just now, so no worker holds the part.
    pub from_disk: bool,
}

impl Build {
    fn held(&self, from_disk: bool) -> Built {
        Built {
            key: self.key.clone(),
            success: self.success.clone(),
            measures: self.measures.clone(),
            step: self.step.clone(),
            wall_ms: self.wall_ms,
            reused: true,
            from_disk,
        }
    }

    #[cfg(not(target_os = "emscripten"))]
    fn save(&self) {
        let Some(made_by) = &self.made_by else { return };
        let build = crate::disk_cache::CachedBuild {
            success: self.success.clone(),
            measures: self.measures.clone(),
            checks: self.checks.clone(),
            print_check: self.print_check.clone(),
            wall_ms: self.wall_ms,
        };
        crate::disk_cache::save_async(made_by, &self.key, parcad_occt::Options::default().deflection, build);
    }

    /// A tab has no disk of its own to keep builds on.
    #[cfg(target_os = "emscripten")]
    fn save(&self) {}
}

/// Newest first, in place of any other build of the same graph.
fn put_first(build: Build) {
    with_builds(|builds| {
        builds.retain(|b| b.key != build.key);
        builds.push_front(build);
        builds.truncate(BUILDS_KEPT);
    });
}

/// The build kept under `key`, if its mesh is as fine as `mesh_for` asks and
/// it has the STEP file where one is wanted.
pub(super) fn found(key: &str, want_step: bool, mesh_for: MeshFor) -> Option<Built> {
    let shown = parcad_occt::Options::default().deflection;
    let fine_enough = |success: &parcad_occt::Success| mesh_for == MeshFor::Overview || success.deflection_mm <= shown;
    let in_memory = with_builds(|builds| {
        let i = builds
            .iter()
            .position(|b| b.key == key && (b.step.is_some() || !want_step) && fine_enough(&b.success))?;
        let hit = builds.remove(i).expect("the index was just found");
        let built = hit.held(false);
        builds.push_front(hit);
        Some(built)
    });
    if in_memory.is_some() || want_step {
        return in_memory;
    }
    #[cfg(target_os = "emscripten")]
    return None;
    #[cfg(not(target_os = "emscripten"))]
    {
        let made_by = made_by_now();
        let loaded = crate::disk_cache::load(made_by.as_ref()?, key, mesh_for, shown).filter(|loaded| fine_enough(&loaded.success))?;
        let build = Build {
            key: key.to_owned(),
            made_by,
            success: Arc::new(loaded.success),
            measures: loaded.measures.map(Arc::new),
            print_check: loaded.print_check,
            checks: loaded.checks,
            step: None,
            glance: None,
            wall_ms: loaded.wall_ms,
        };
        let built = build.held(true);
        put_first(build);
        Some(built)
    }
}

/// Give a reply sent without its mesh the one `held` has, and say whether it
/// needed it. The deflection goes with the mesh: another worker may hold the
/// bodies meshed finer than the triangles kept here.
pub(super) fn take_mesh(reply: &mut parcad_occt::Success, held: &parcad_occt::Success) -> bool {
    if !reply.positions.is_empty() || held.positions.is_empty() {
        return false;
    }
    reply.positions = held.positions.clone();
    reply.normals = held.normals.clone();
    reply.indices = held.indices.clone();
    reply.face_runs = held.face_runs.clone();
    reply.edges = held.edges.clone();
    reply.deflection_mm = held.deflection_mm;
    for (body, prev) in reply.bodies.iter_mut().zip(&held.bodies) {
        if body.name == prev.name {
            body.triangle_start = prev.triangle_start;
            body.triangle_count = prev.triangle_count;
        }
    }
    true
}

/// A build the kernel has just made, kept for the next caller.
pub(super) fn keep(key: String, made_by: MadeBy, success: parcad_occt::Success, step: Option<Arc<Vec<u8>>>, wall_ms: u64) -> Built {
    let build = Build {
        key,
        made_by,
        success: Arc::new(success),
        measures: None,
        print_check: None,
        checks: None,
        step,
        glance: None,
        wall_ms,
    };
    build.save();
    let built = Built { reused: false, ..build.held(false) };
    put_first(build);
    built
}

/// Add to the build kept under `key`, in memory and on disk, if it is still kept.
fn change(key: &str, change: impl FnOnce(&mut Build)) {
    with_builds(|builds| {
        if let Some(build) = builds.iter_mut().find(|b| b.key == key) {
            change(build);
            build.save();
        }
    });
}

impl Built {
    /// What its welded mesh measures, worked out once for a build and kept with it.
    pub fn measures(&self) -> Result<Arc<MeshMeasures>, String> {
        if let Some(measures) = &self.measures {
            return Ok(measures.clone());
        }
        let measures = Arc::new(parcad_evaluation::measure_mesh(&self.success)?);
        change(&self.key, |build| {
            if Arc::ptr_eq(&build.success, &self.success) {
                build.measures = Some(measures.clone());
            }
        });
        Ok(measures)
    }

    /// This build with `success` in place of what it held, kept so for the
    /// next caller; `same_mesh` when its triangles are the ones already measured.
    pub fn with(self, success: parcad_occt::Success, same_mesh: bool) -> Built {
        let success = Arc::new(success);
        let measures = self.measures.filter(|_| same_mesh);
        change(&self.key, |build| {
            build.success = success.clone();
            if !same_mesh {
                build.measures = None;
            }
        });
        Built { success, measures, ..self }
    }
}

/// The light mesh kept with a build, if a chat was sent one.
pub(super) fn cached_glance(key: &str) -> Option<Arc<parcad_occt::Success>> {
    with_builds(|builds| builds.iter().find(|b| b.key == key).and_then(|b| b.glance.clone()))
}

pub(super) fn keep_glance(key: &str, glance: &Arc<parcad_occt::Success>) {
    with_builds(|builds| {
        if let Some(build) = builds.iter_mut().find(|b| b.key == key) {
            build.glance = Some(glance.clone());
        }
    });
}

/// The print check kept with a build, if it has been judged.
pub(super) fn cached_print_check(key: &str) -> Option<Option<PrintCheck>> {
    with_builds(|builds| builds.iter().find(|b| b.key == key).and_then(|b| b.print_check.clone()))
}

pub(super) fn keep_print_check(key: &str, print_check: &Option<PrintCheck>) {
    change(key, |build| build.print_check = Some(print_check.clone()));
}

/// The script's checks as judged on a build, if they have been.
pub(super) fn cached_checks(key: &str) -> Option<ChecksReport> {
    with_builds(|builds| builds.iter().find(|b| b.key == key).and_then(|b| b.checks.clone()))
}

pub(super) fn keep_checks(key: &str, checks: &ChecksReport) {
    change(key, |build| build.checks = Some(checks.clone()));
}

/// The most kernel time a window's first draw of a part, or one step of measuring it, gets,
/// within what the account may ask for: three times a call's default, since a
/// window has no `timeout_s` to raise. The showcase engine took 22 s to draw
/// on a busy machine, and a window that stopped at 20 showed nothing at all.
/// A browser tab's default is already that long.
pub fn patience_of_a_window() -> Duration {
    let times = if cfg!(target_os = "emscripten") { 1 } else { 3 };
    (times * parcad_occt::default_timeout()).min(crate::tenant::current().limits.kernel_timeout_max)
}

#[cfg(test)]
mod tests {
    use super::take_mesh;
    use crate::disk_cache::tests::sample_cube_success;

    /// A worker that never drew this part's overview may hold its bodies meshed finer.
    #[test]
    fn a_mesh_kept_from_an_overview_keeps_the_overviews_deflection() {
        let overview = sample_cube_success(0.05);
        let mut reply = sample_cube_success(0.01);
        reply.positions.clear();
        reply.indices.clear();
        assert!(take_mesh(&mut reply, &overview));
        assert_eq!(reply.positions, overview.positions);
        assert_eq!(reply.indices, overview.indices);
        assert_eq!(reply.deflection_mm, 0.05);

        let mut meshed = sample_cube_success(0.01);
        assert!(!take_mesh(&mut meshed, &overview), "a reply that brought its own mesh keeps it");
        assert_eq!(meshed.deflection_mm, 0.01);
    }
}
