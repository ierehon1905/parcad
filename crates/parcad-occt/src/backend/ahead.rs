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
use crate::threads::{at_once, side_by_side, Sets};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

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

/// A group on its way to the thread that builds it, or bodies to the one that draws them.
struct Sent<T>(T);
// Every shape and maker chain a group's cache reaches is reached from no other
// cache in use: a common one would be under a common key, and those are one group.
unsafe impl Send for Sent<Group> {}
// Bodies drawn at once hold no piece of topology in common, which `Shape::held_at`
// says of the finished shapes, and what is measured of them starts in a cache of its own.
unsafe impl Send for Sent<(Vec<&Finished<'_>>, crate::serve::MeasureCache)> {}

/// A body as it was built, for its drawing.
struct Finished<'a> {
    name: &'a str,
    names: NamedFaces,
    shape: Shape,
    key: Option<String>,
}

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
    if at_once() < 2 {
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
    let build = |cache: &mut BuildCache, at: usize| {
        breadcrumb(&format!("body {} (node {})", bodies[at].name, bodies[at].child));
        plan.split(pieces[at], cache)?;
        plan.build(pieces[at], cache)
    };
    let draw = |cache: &mut BuildCache, mine: &[usize]| {
        let finished = with_reuse(cache, doc, || {
            let finished = |at: &usize| {
                let shaped = build_node(doc, bodies[*at].child, DVec3::ZERO)?;
                Ok(Finished { name: &bodies[*at].name, names: NamedFaces::of(doc, &shaped.lineage), shape: shaped.shape, key: build_key(doc, bodies[*at].child) })
            };
            mine.iter().map(finished).collect::<Result<Vec<_>>>()
        });
        draw_apart(&finished?, &mut cache.measures, built);
        Ok(())
    };
    let alone = plan.in_groups(&pieces, 0, cache, &build, Some(&draw))?;
    alone.into_iter().try_for_each(|at| plan.split(pieces[at], cache))
}

/// Hand each of `finished` to `built`, side by side where they hold no topology
/// in common: a stick turned 25 times over is built once and drawn 25 times.
fn draw_apart(finished: &[Finished], measures: &mut crate::serve::MeasureCache, built: &Built) {
    let mut sets = Sets::of(finished.len());
    let mut first = HashMap::new();
    for (at, body) in finished.iter().enumerate().filter(|_| finished.len() > 1) {
        for piece in body.shape.held_at() {
            sets.join(at, *first.entry(piece).or_insert(at));
        }
    }
    let mut apart: BTreeMap<usize, Vec<&Finished>> = BTreeMap::new();
    for (at, body) in finished.iter().enumerate() {
        apart.entry(sets.root_of(at)).or_default().push(body);
    }
    let owner: HashMap<&str, usize> = apart.values().enumerate().flat_map(|(set, bodies)| bodies.iter().filter_map(move |body| Some((body.key.as_deref()?, set)))).collect();
    let mut own: Vec<_> = apart.iter().map(|_| measures.empty_like()).collect();
    measures.hand_out(|key| owner.get(key).copied(), &mut own.iter_mut().collect::<Vec<_>>());
    let drawings = apart.into_values().zip(own).map(Sent).collect();
    let inside = BUILDING.with_borrow(Vec::clone);
    let drawn = side_by_side(drawings, |mut sent: Sent<(Vec<&Finished>, crate::serve::MeasureCache)>| {
        BUILDING.set(inside.clone());
        let (bodies, measures) = &mut sent.0;
        for body in bodies.iter().take_while(|_| wanted()) {
            built(measures, &crate::perceive::Body::new(Some(body.name), &body.shape, &body.names), &body.key);
        }
        sent
    });
    BUILDING.set(inside);
    drawn.into_iter().for_each(|Sent((_, own))| measures.join(own));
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
                        self.split(pieces[at], cache)?;
                        self.build(pieces[at], cache)
                    };
                    let alone = self.in_groups(&pieces, HEAVY, cache, &build, None)?;
                    return alone.into_iter().try_for_each(|at| self.split(pieces[at], cache));
                }
            }
        }
    }

    fn build(&self, piece: Piece, cache: &mut BuildCache) -> Result<()> {
        with_reuse(cache, self.doc, || measuring_fits(|| build_node(self.doc, piece.node, piece.offset)).0).map(|_| ())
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
    /// they fall into side by side, and each group once it is built to `then`.
    /// Where fewer than two groups come to `least` work there is nothing to
    /// gain but from a `then` with several pieces: nothing is built, and the
    /// pieces that do are returned.
    fn in_groups(
        &self,
        pieces: &[Piece],
        least: usize,
        cache: &mut BuildCache,
        build: &(dyn Fn(&mut BuildCache, usize) -> Result<()> + Sync),
        then: Option<&(dyn Fn(&mut BuildCache, &[usize]) -> Result<()> + Sync)>,
    ) -> Result<Vec<usize>> {
        let lacks: Vec<bool> = pieces.iter().map(|piece| !cache.entries.contains_key(&self.key(*piece))).collect();
        let mut groups = self.grouped(pieces, &lacks)?;
        groups.retain(|(_, work)| *work >= least);
        let lacking: Vec<usize> = groups.iter().flat_map(|(pieces, _)| pieces).copied().filter(|at| lacks[*at]).collect();
        if groups.len() < 2 && (then.is_none() || lacking.len() < 2) {
            return Ok(lacking);
        }
        let mut groups = self.apart(pieces, groups, cache)?;
        groups.sort_by_key(|group| group.work);
        let refused = Arc::new(AtomicUsize::new(usize::MAX));
        let inside = BUILDING.with_borrow(Vec::clone);
        let done = side_by_side(groups.into_iter().map(Sent).collect(), |mut sent: Sent<Group>| {
            let Group { pieces: mine, cache, .. } = &mut sent.0;
            for &at in mine.iter() {
                BUILDING.set(inside.iter().cloned().chain([(refused.clone(), at)]).collect());
                let Err(refusal) = build(cache, at) else { continue };
                if wanted() {
                    cache.refused.insert(self.key(pieces[at]), refusal);
                }
                refused.fetch_min(at, Ordering::Relaxed);
                return sent;
            }
            if let Some(then) = then.filter(|_| wanted()) {
                // What it cannot do here is met again when the request is answered.
                let _ = then(cache, mine);
            }
            sent
        });
        BUILDING.set(inside);
        for Sent(group) in done {
            cache.join(group.cache);
        }
        Ok(Vec::new())
    }

    /// `pieces` with the pieces they share a node with, and each such set's
    /// work; sets with nothing to build are left out.
    fn grouped(&self, pieces: &[Piece], lacks: &[bool]) -> Result<Vec<(Vec<usize>, usize)>> {
        let mut sets = Sets::of(pieces.len());
        let mut first: HashMap<&str, usize> = HashMap::new();
        let mut work_of = vec![0; pieces.len()];
        for (at, piece) in pieces.iter().enumerate() {
            self.each_under(piece.node, |node, key| {
                work_of[at] += work(&self.doc.nodes[node].op);
                sets.join(at, *first.entry(key).or_insert(at));
            })?;
        }
        let mut groups: BTreeMap<usize, (Vec<usize>, usize)> = BTreeMap::new();
        for at in 0..pieces.len() {
            let (pieces, work) = groups.entry(sets.root_of(at)).or_default();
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

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// An edit that leaves one body to build still has the heavy shapes inside
    /// it built side by side.
    #[test]
    fn a_body_changed_alone_is_split() {
        let doc = |r: f64| -> Doc {
            let tube = |x: f64| json!({"op":"sweep","profile":[[-r,-r],[r,-r],[r,r],[-r,r]],"spline":[{"x":x,"y":0,"z":0},{"x":x,"y":2,"z":10},{"x":x,"y":0,"z":20}]});
            serde_json::from_value(json!({"units":"mm","root":4,"nodes":[
                tube(-4.0), tube(4.0), {"op":"union","children":[0,1],"blend":0}, {"op":"cylinder","r":2,"h":9},
                {"op":"bodies","bodies":[{"name":"tubes","child":2},{"name":"peg","child":3}]}]}))
            .unwrap()
        };
        let mut cache = BuildCache::default();
        build_ahead(&doc(1.0), &mut cache, &|_, _, _| {}).unwrap();
        let edited = doc(1.5);
        build_ahead(&edited, &mut cache, &|_, _, _| panic!("one body is drawn by the request itself")).unwrap();
        let mut keys = vec![None; edited.nodes.len()];
        edited.subtree_key(edited.root, &mut keys).unwrap();
        let held = |node: NodeId| cache.entries.contains_key(&(keys[node].clone().unwrap(), offset_key(DVec3::ZERO)));
        assert_eq!([0, 1, 2].map(held), [true, true, false]);
    }
}
