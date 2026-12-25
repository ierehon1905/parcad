//! What a request will ask the kernel for, built side by side before it asks.
//!
//! Two levels, one rule. A part's bodies are built on threads of their own,
//! and so are the heavy shapes one body joins. Subtrees that have a node in
//! common are one [`Group`], built in the order the script reaches them; each
//! group has a [`BuildCache`] of its own, and the caches are joined again. The
//! request is then answered by the code that answers it on one thread, from a
//! cache that already holds what it asks for. No two threads reach one shape
//! or one maker chain, so what a subtree comes out as does not depend on what
//! was built beside it. docs/ARCHITECTURE.md, "Built side by side".

use super::*;
use crate::protocol::{on_thread, thread_waits};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A thread's stack: as much as the main thread has, for a graph walked by
/// recursion. A hosted worker's memory cap counts it whole, touched or not.
const STACK_BYTES: usize = 8 << 20;

/// Threads building now, at every level together.
static RUNNING: AtomicUsize = AtomicUsize::new(0);

/// Room for some threads among those building at once, given back when dropped.
pub(crate) struct Room(pub(crate) usize);

impl Room {
    /// Room for as many of `wanted` as are left: twice the cores in all, since
    /// a thread that has split its own work only waits.
    pub(crate) fn take(wanted: usize) -> Self {
        let most = 2 * threads();
        let mut got = 0;
        let _ = RUNNING.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |running| {
            got = wanted.min(most.saturating_sub(running));
            Some(running + got)
        });
        Self(got)
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        RUNNING.fetch_sub(self.0, Ordering::Relaxed);
    }
}

/// The least [`work`] inside one body that is worth a thread: one swept or lofted shape.
const HEAVY: usize = 40;

/// What is done with a body once it is built, on the thread that built it.
type Built<'a> = dyn Fn(&mut crate::serve::MeasureCache, &crate::perceive::Body, &Option<String>) + Sync + 'a;

/// A subtree, and where the node over it will ask for it.
#[derive(Clone, Copy)]
struct Piece {
    node: NodeId,
    offset: DVec3,
}

/// Pieces that share a node, by their place in the order they are asked for,
/// with what the cache held of them.
struct Group {
    pieces: Vec<usize>,
    cache: BuildCache,
    work: usize,
}

/// A group on its way to the thread that builds it, or back.
struct Sent(Group);
// Every shape and maker chain a group's cache reaches is reached from no other
// cache in use: a common one would be under a common key, and those are one group.
unsafe impl Send for Sent {}

/// The document, each node's [`Doc::subtree_key`] and each subtree's [`work`].
struct Plan<'a> {
    doc: &'a Doc,
    keys: Vec<Option<String>>,
}

thread_local! {
    /// For each set of pieces this thread is inside: the first refused so far, and the one being built.
    static BUILDING: std::cell::RefCell<Vec<(Arc<AtomicUsize>, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

fn wanted() -> bool {
    BUILDING.with_borrow(|building| building.iter().all(|(refused, piece)| refused.load(Ordering::Relaxed) >= *piece))
}

/// Refuses once something asked for before this was refused: nothing will read it.
pub(in crate::backend) fn still_wanted() -> Result<()> {
    if !wanted() {
        bail!("something before this was refused");
    }
    Ok(())
}

/// Build into `cache` what `doc` needs and it does not hold, handing each body
/// of several to `built`. A refusal is kept for the request to meet in its turn.
pub(crate) fn build_ahead(doc: &Doc, cache: &mut BuildCache, built: &Built) -> Result<()> {
    if threads() < 2 {
        return Ok(());
    }
    cache.turn_to(doc);
    let mut keys = vec![None; doc.nodes.len()];
    doc.subtree_key(doc.root, &mut keys)?;
    let plan = Plan { doc, keys };
    let Some(bodies) = doc.bodies() else {
        return plan.split(Piece { node: doc.root, offset: DVec3::ZERO }, cache);
    };
    let pieces: Vec<Piece> = bodies.iter().map(|body| Piece { node: body.child, offset: DVec3::ZERO }).collect();
    let alone = plan.side_by_side(&pieces, 0, cache, &|cache, at| {
        let body = &bodies[at];
        breadcrumb(&format!("body {} (node {})", body.name, body.child));
        plan.split(pieces[at], cache)?;
        let (names, shape, key) = with_reuse(cache, doc, || {
            let (shaped, _) = measuring_fits(|| build_node(doc, body.child, DVec3::ZERO));
            shaped.map(|shaped| (NamedFaces::of(doc, &shaped.lineage), shaped.shape, build_key(doc, body.child)))
        })?;
        if wanted() {
            built(&mut cache.measures, &crate::perceive::Body::new(Some(&body.name), &shape, &names), &key);
        }
        Ok(())
    })?;
    alone.into_iter().try_for_each(|at| plan.split(pieces[at], cache))
}

fn threads() -> usize {
    if cfg!(target_family = "wasm") {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

impl Plan<'_> {
    fn key(&self, piece: Piece) -> CacheKey {
        (self.keys[piece.node].clone().unwrap_or_default(), offset_key(piece.offset))
    }

    /// Build side by side the heavy shapes that `whole` joins, however many
    /// single-shape operations stand over the join.
    fn split(&self, whole: Piece, cache: &mut BuildCache) -> Result<()> {
        let mut at = whole;
        loop {
            if cache.entries.contains_key(&self.key(at)) {
                return Ok(());
            }
            let pieces = self.joined_by(at)?;
            match pieces[..] {
                [] => return Ok(()),
                [only] => at = only,
                _ => {
                    let build = |cache: &mut BuildCache, at: usize| {
                        let piece: Piece = pieces[at];
                        self.split(piece, cache)?;
                        with_reuse(cache, self.doc, || measuring_fits(|| build_node(self.doc, piece.node, piece.offset)).0).map(|_| ())
                    };
                    let alone = self.side_by_side(&pieces, HEAVY, cache, &build)?;
                    return alone.into_iter().try_for_each(|at| self.split(pieces[at], cache));
                }
            }
        }
    }

    /// The shapes `at` is made from, each where [`lower_node`] asks for it;
    /// none for an operation this does not look into, which costs nothing but
    /// the time it could have saved.
    fn joined_by(&self, at: Piece) -> Result<Vec<Piece>> {
        let here = |node: &NodeId| Piece { node: *node, offset: at.offset };
        let at_origin = |node: &NodeId| Piece { node: *node, offset: DVec3::ZERO };
        Ok(match &self.doc.node(at.node)?.op {
            Op::Union { children, .. } | Op::Intersection { children, .. } => children.iter().map(here).collect(),
            Op::Difference { base, tools, .. } => std::iter::once(base).chain(tools).map(here).collect(),
            Op::Translate { child, by } => vec![Piece { node: *child, offset: at.offset + v(*by) }],
            Op::Rotate { child, .. } | Op::Mirror { child, .. } | Op::Scale { child, .. } => vec![at_origin(child)],
            Op::Fillet { child, .. }
            | Op::Chamfer { child, .. }
            | Op::Shell { child, .. }
            | Op::Offset { child, .. }
            | Op::BridgeHoles { child, .. }
            | Op::TeardropHoles { child, .. } => vec![here(child)],
            _ => Vec::new(),
        })
    }

    /// Hand each of `pieces` the cache does not hold to `build`, the groups
    /// they fall into side by side. Where fewer than two groups come to
    /// `least` work there is nothing to gain: nothing is built, and the pieces
    /// that do are returned.
    fn side_by_side(
        &self,
        pieces: &[Piece],
        least: usize,
        cache: &mut BuildCache,
        build: &(dyn Fn(&mut BuildCache, usize) -> Result<()> + Sync),
    ) -> Result<Vec<usize>> {
        let lacks: Vec<bool> = pieces.iter().map(|piece| !cache.entries.contains_key(&self.key(*piece))).collect();
        let mut groups = self.grouped(pieces, &lacks)?;
        groups.retain(|(_, work)| *work >= least);
        if groups.len() < 2 {
            return Ok(groups.into_iter().flat_map(|(pieces, _)| pieces).filter(|at| lacks[*at]).collect());
        }
        let mut groups = self.apart(pieces, groups, cache)?;
        groups.sort_by_key(|group| group.work);
        let room = Room::take(threads().min(groups.len()));
        let refused = Arc::new(AtomicUsize::new(usize::MAX));
        let inside = BUILDING.with_borrow(Vec::clone);
        let waiting = Mutex::new(groups.into_iter().map(Sent).collect::<Vec<_>>());
        let work_through = || {
            let mut done = Vec::new();
            loop {
                let next = waiting.lock().unwrap_or_else(|e| e.into_inner()).pop();
                let Some(mut sent) = next else { break done };
                let Group { pieces: mine, cache, .. } = &mut sent.0;
                for &at in mine.iter() {
                    BUILDING.set(inside.iter().cloned().chain([(refused.clone(), at)]).collect());
                    let Err(refusal) = build(cache, at) else { continue };
                    if wanted() {
                        cache.refused.insert(self.key(pieces[at]), refusal);
                    }
                    refused.fetch_min(at, Ordering::Relaxed);
                    break;
                }
                done.push(sent);
            }
        };
        let done: Vec<Sent> = std::thread::scope(|scope| {
            let start = |_| std::thread::Builder::new().stack_size(STACK_BYTES).spawn_scoped(scope, || on_thread(work_through)).ok();
            // The system may refuse a thread; those that started do the work of the rest.
            let threads: Vec<_> = (0..room.0).map_while(start).collect();
            if threads.is_empty() {
                let done = work_through();
                BUILDING.set(inside.clone());
                return done;
            }
            thread_waits();
            threads.into_iter().flat_map(|thread| thread.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic))).collect()
        });
        for Sent(group) in done {
            cache.join(group.cache);
        }
        Ok(Vec::new())
    }

    /// `pieces` with the pieces they share a node with, and each such set's
    /// work; sets with nothing to build are left out.
    fn grouped(&self, pieces: &[Piece], lacks: &[bool]) -> Result<Vec<(Vec<usize>, usize)>> {
        fn root_of(set: &[usize], mut at: usize) -> usize {
            while set[at] != at {
                at = set[at];
            }
            at
        }
        let mut set: Vec<usize> = (0..pieces.len()).collect();
        let mut first: HashMap<&str, usize> = HashMap::new();
        let mut work_of = vec![0; pieces.len()];
        for (at, piece) in pieces.iter().enumerate() {
            self.each_under(piece.node, |node, key| {
                work_of[at] += work(&self.doc.nodes[node].op);
                let here = root_of(&set, at);
                let there = root_of(&set, *first.entry(key).or_insert(at));
                set[here.max(there)] = here.min(there);
            })?;
        }
        let mut groups: BTreeMap<usize, (Vec<usize>, usize)> = BTreeMap::new();
        for at in 0..pieces.len() {
            let (pieces, work) = groups.entry(root_of(&set, at)).or_default();
            pieces.push(at);
            *work += if lacks[at] { work_of[at] } else { 0 };
        }
        Ok(groups.into_values().filter(|(pieces, _)| pieces.iter().any(|at| lacks[*at])).collect())
    }

    /// Each group with what `cache` held of it moved out of `cache`.
    fn apart(&self, pieces: &[Piece], groups: Vec<(Vec<usize>, usize)>, cache: &mut BuildCache) -> Result<Vec<Group>> {
        let mut owner: HashMap<&str, usize> = HashMap::new();
        for (group, (mine, _)) in groups.iter().enumerate() {
            for at in mine {
                self.each_under(pieces[*at].node, |_, key| {
                    owner.insert(key, group);
                })?;
            }
        }
        let mut groups: Vec<Group> = groups.into_iter().map(|(pieces, work)| Group { pieces, cache: cache.empty_like(), work }).collect();
        for (key, entry) in std::mem::take(&mut cache.entries) {
            let to = match owner.get(key.0.as_str()) {
                Some(group) => &mut groups[*group].cache,
                None => &mut *cache,
            };
            to.entries.insert(key, entry);
        }
        cache.measures.hand_out(|key| owner.get(key).copied(), &mut groups.iter_mut().map(|group| &mut group.cache.measures).collect::<Vec<_>>());
        Ok(groups)
    }

    /// Every node under `node`, itself included, each once with its key.
    fn each_under<'s>(&'s self, node: NodeId, mut visit: impl FnMut(NodeId, &'s str)) -> Result<()> {
        let mut seen = HashSet::new();
        let mut under = vec![node];
        while let Some(node) = under.pop() {
            if seen.insert(node) {
                visit(node, self.keys[node].as_deref().unwrap_or_default());
                under.extend(self.doc.children_of(node)?);
            }
        }
        Ok(())
    }
}

/// A node's share of a build against other nodes', to start the slow pieces
/// first and leave the quick ones where they are; no answer depends on it.
fn work(op: &Op) -> usize {
    match op {
        Op::Sweep { .. } | Op::Loft { .. } | Op::Thread { .. } | Op::SurfaceLoft { .. } | Op::SurfaceSweep { .. } => HEAVY,
        Op::Fillet { .. } | Op::Chamfer { .. } | Op::Shell { .. } | Op::Offset { .. } | Op::Thicken { .. } | Op::SplitAt { .. } => HEAVY / 4,
        Op::Union { children, .. } | Op::Intersection { children, .. } => children.len(),
        Op::Difference { tools, .. } => tools.len(),
        _ => 1,
    }
}

impl BuildCache {
    /// A cache with nothing in it, serving the document this one serves.
    fn empty_like(&self) -> Self {
        Self {
            generation: self.generation,
            document: self.document,
            keep: self.keep,
            measures: self.measures.empty_like(),
            ..Self::default()
        }
    }

    /// Take in what a group's cache was given and what its thread added.
    fn join(&mut self, other: Self) {
        self.entries.extend(other.entries);
        self.refused.extend(other.refused);
        self.measures.join(other.measures);
    }
}
