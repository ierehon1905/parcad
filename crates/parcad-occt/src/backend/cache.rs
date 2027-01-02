use super::*;

/// Built subtrees kept from one build to the next, so an edit rebuilds what
/// it changed and the operations above it, and nothing beside it.
///
/// Keyed by what a subtree *is* — every op and tag in it, with child indices
/// replaced by the children's own keys so an inserted line elsewhere in the
/// script does not renumber it out of the cache — and by the translation
/// pushed down into it. A hit is a clone of the handles; OpenCASCADE never
/// mutates an operand, so a shape built once serves every later boolean, and
/// its lineage's faces and edges are the same sub-shapes a history will be
/// asked about. Entries the last few documents did not use are dropped
/// ([`BuildCache::keep`]), which bounds the cache at that many parts' worth of
/// what differs between them; asking again about one document drops nothing.
pub struct BuildCache {
    pub(in crate::backend) entries: HashMap<CacheKey, CacheEntry>,
    /// One per document, counted as the requests move from one to another.
    pub(in crate::backend) generation: u64,
    /// The document last built, by a digest of it.
    pub(in crate::backend) document: Option<u64>,
    /// How many documents back an entry may have been used last.
    pub(in crate::backend) keep: u64,
    /// What was refused while the request was built ahead, for the node that
    /// asks for it in turn: `ahead.rs`. Empty once a request is answered.
    pub(crate) refused: HashMap<CacheKey, anyhow::Error>,
    /// What measuring the built bodies found, under the same keys.
    pub(crate) measures: crate::serve::MeasureCache,
}

pub(in crate::backend) type CacheKey = (String, [i64; 3]);

pub(in crate::backend) struct CacheEntry {
    pub(in crate::backend) built: BuiltShape,
    /// The subtree's node ids in pre-order, in the document it was built in.
    /// Every chain in `built` names nodes by these ids, and the key ignores
    /// them, so a hit in a renumbered document maps them across
    /// ([`Renumbering`]).
    pub(in crate::backend) ids: Vec<NodeId>,
    /// What building this subtree measured, re-reported on a hit as if it
    /// had been built again.
    pub(in crate::backend) measured: Measured,
    /// The generation that last built or reused this node.
    pub(in crate::backend) used: u64,
    /// The keys of the nodes built directly under it. A hit on a node is a
    /// use of everything beneath it, or the part below the root would age
    /// out while the root kept hitting and an edit at the root would rebuild
    /// it all.
    pub(in crate::backend) deps: Vec<CacheKey>,
}

/// Documents a worker keeps the geometry of while it holds little memory: a
/// part's variants are built one after another, and an edit comes back to each.
pub(in crate::backend) const DOCUMENTS_KEPT: u64 = 8;
/// And past [`ROOMY_UNDER_KB`], enough for an edit to find the part before it.
pub(in crate::backend) const DOCUMENTS_KEPT_WHEN_LARGE: u64 = 2;
/// What a worker may hold and still keep the longer history, KB: half of what
/// the host retires one at.
pub(in crate::backend) const ROOMY_UNDER_KB: u64 = 256 * 1024;

impl Default for BuildCache {
    fn default() -> Self {
        BuildCache { entries: HashMap::new(), generation: 0, document: None, keep: DOCUMENTS_KEPT_WHEN_LARGE, refused: HashMap::new(), measures: Default::default() }
    }
}

impl BuildCache {
    /// How long a history to keep, from what the process holds now.
    pub fn keep_within(&mut self, held_kb: u64) {
        self.keep = if held_kb < ROOMY_UNDER_KB { DOCUMENTS_KEPT } else { DOCUMENTS_KEPT_WHEN_LARGE };
    }

    /// Turn to `doc`: one document older if it is not the one built last, and
    /// what the last few have not used is gone.
    pub(in crate::backend) fn turn_to(&mut self, doc: &Doc) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        serde_json::to_vec(doc).unwrap_or_default().hash(&mut hasher);
        let document = Some(hasher.finish());
        if self.document == document {
            return;
        }
        self.document = document;
        self.generation += 1;
        let (generation, keep) = (self.generation, self.keep);
        self.entries.retain(|_, entry| generation - entry.used <= keep);
        self.measures.turn(keep);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// The cache, the per-build memo of subtree keys, and a stack of the keys
/// built or reused under the node currently being built.
pub(in crate::backend) struct Reuse {
    pub(in crate::backend) cache: BuildCache,
    /// The document `memo` is indexed by, borrowed for as long as it is
    /// installed, so no other document can be at this address meanwhile.
    pub(in crate::backend) doc: *const Doc,
    pub(in crate::backend) memo: Vec<Option<String>>,
    pub(in crate::backend) under: Vec<Vec<CacheKey>>,
    /// Each cut let through for what the part makes above it, with the nodes that settled it.
    pub(in crate::backend) excused: Vec<(NodeId, Vec<NodeId>)>,
}

impl Reuse {
    /// Whether the subtree `ids` holds a cut that only nodes outside it excused: without them it is refused.
    pub(in crate::backend) fn excused_from_outside(&self, ids: &[NodeId]) -> bool {
        self.excused.iter().any(|(cut, by)| ids.contains(cut) && by.iter().any(|node| !ids.contains(node)))
    }
}

thread_local! {
    pub(in crate::backend) static REUSE: std::cell::RefCell<Option<Reuse>> = const { std::cell::RefCell::new(None) };
}

/// Run `build` with `cache` installed for every node it builds, the cache
/// first turned to `doc`: [`BuildCache::turn_to`].
pub fn with_reuse<T>(cache: &mut BuildCache, doc: &Doc, build: impl FnOnce() -> T) -> T {
    cache.turn_to(doc);
    let taken = std::mem::take(cache);
    REUSE.with(|slot| {
        *slot.borrow_mut() = Some(Reuse {
            cache: taken,
            doc,
            memo: vec![None; doc.nodes.len()],
            under: vec![Vec::new()],
            excused: Vec::new(),
        })
    });
    let out = build();
    *cache = REUSE
        .with(|slot| slot.borrow_mut().take())
        .expect("the cache installed above is still there")
        .cache;
    cache.refused.clear();
    out
}

/// Run `build` with the installed cache serving `doc`, then give it back to
/// the document it served before. Outside this, a node of any document but
/// the one `with_reuse` was given is built without the cache.
pub(in crate::backend) fn in_document<T>(doc: &Doc, build: impl FnOnce() -> T) -> T {
    let outer = REUSE.with(|slot| {
        slot.borrow_mut().as_mut().map(|reuse| {
            (
                std::mem::replace(&mut reuse.doc, doc),
                std::mem::replace(&mut reuse.memo, vec![None; doc.nodes.len()]),
                std::mem::take(&mut reuse.excused),
            )
        })
    });
    let out = build();
    if let Some((outer_doc, outer_memo, outer_excused)) = outer {
        REUSE.with(|slot| {
            if let Some(reuse) = slot.borrow_mut().as_mut() {
                reuse.doc = outer_doc;
                reuse.memo = outer_memo;
                reuse.excused = outer_excused;
            }
        });
    }
    out
}

/// Run `build` with no cache installed: nothing it makes is kept.
pub(in crate::backend) fn without_reuse<T>(build: impl FnOnce() -> T) -> T {
    let held = REUSE.with(|slot| slot.borrow_mut().take());
    let out = build();
    REUSE.with(|slot| *slot.borrow_mut() = held);
    out
}

/// The key the installed cache holds node `id`'s subtree under, built at the
/// origin; `None` with no cache installed for `doc`.
pub(in crate::backend) fn build_key(doc: &Doc, id: NodeId) -> Option<String> {
    REUSE.with(|slot| {
        let mut slot = slot.borrow_mut();
        let reuse = slot.as_mut().filter(|reuse| std::ptr::eq(reuse.doc, doc))?;
        doc.subtree_key(id, &mut reuse.memo).ok()
    })
}

/// Mark a hit node and everything beneath it as used this generation.
pub(in crate::backend) fn touch(cache: &mut BuildCache, key: &CacheKey) {
    let generation = cache.generation;
    let mut pending = vec![key.clone()];
    while let Some(key) = pending.pop() {
        let Some(entry) = cache.entries.get_mut(&key) else { continue };
        if entry.used == generation {
            continue;
        }
        entry.used = generation;
        pending.extend(entry.deps.iter().cloned());
    }
}

/// A subtree's node ids in pre-order, a shared node once per use: the same
/// walk `Doc::subtree_key` makes, so two subtrees with one key list their ids in
/// corresponding order.
pub(in crate::backend) fn subtree_ids(doc: &Doc, id: NodeId) -> Result<Vec<NodeId>> {
    let mut ids = vec![id];
    for child in doc.children_of(id)? {
        ids.extend(subtree_ids(doc, child)?);
    }
    Ok(ids)
}

/// For each entry of [`subtree_ids`], where in that list its parent is; the
/// root's is itself.
pub(in crate::backend) fn subtree_parents(doc: &Doc, id: NodeId) -> Result<Vec<usize>> {
    fn visit(doc: &Doc, id: NodeId, parent: usize, parents: &mut Vec<usize>) -> Result<()> {
        let at = parents.len();
        parents.push(parent);
        for child in doc.children_of(id)? {
            visit(doc, child, at, parents)?;
        }
        Ok(())
    }
    let mut parents = Vec::new();
    visit(doc, id, 0, &mut parents)?;
    Ok(parents)
}

/// A cached subtree's chains in the ids of the document that hit it.
///
/// A node the old document shared between two parents can be two nodes in
/// this one, and a map from old id to new sends both uses to one of them. A
/// chain is walked down from the subtree's root instead, parent to child,
/// because only its path says which copy it came up through.
pub(in crate::backend) struct Renumbering<'a> {
    pub(in crate::backend) root: NodeId,
    pub(in crate::backend) to: &'a [NodeId],
    pub(in crate::backend) child_at: HashMap<(usize, NodeId), usize>,
    pub(in crate::backend) walked: HashMap<*const Link, Option<(Chain, usize)>>,
}

impl<'a> Renumbering<'a> {
    /// `from` and `to` are the subtree's [`subtree_ids`] then and now, and
    /// `parents` its [`subtree_parents`].
    pub(in crate::backend) fn new(from: &[NodeId], to: &'a [NodeId], parents: &[usize]) -> Self {
        let mut child_at = HashMap::new();
        // A parent with one child twice keeps the first: no chain says which use it came up.
        for (at, (&parent, &old)) in parents.iter().zip(from).enumerate().skip(1) {
            child_at.entry((parent, old)).or_insert(at);
        }
        Self { root: from[0], to, child_at, walked: HashMap::new() }
    }

    /// Where in the subtree the child `old` of the entry at `at` is.
    pub(in crate::backend) fn child(&self, at: usize, old: NodeId) -> Option<usize> {
        self.child_at.get(&(at, old)).copied()
    }

    /// Where in the subtree each link of `chain` is, root first.
    pub(in crate::backend) fn path(&self, chain: &Chain) -> Option<Vec<usize>> {
        if chain.node != self.root {
            return None;
        }
        let mut path = vec![0];
        for link in std::iter::successors(chain.below.as_ref(), |link| link.below.as_ref()) {
            path.push(self.child(*path.last()?, link.node)?);
        }
        Some(path)
    }

    /// `chain`, sealed at the subtree's root, in this document's ids, and
    /// where in the subtree the node at its foot is.
    pub(in crate::backend) fn chain(&mut self, chain: &Chain) -> Option<(Chain, usize)> {
        if let Some(walked) = self.walked.get(&Rc::as_ptr(chain)) {
            return walked.clone();
        }
        let walked = self.path(chain).map(|path| {
            let mut below = None;
            for &at in path.iter().rev() {
                below = Some(Rc::new(Link { node: self.to[at], below }));
            }
            (below.expect("the path holds the subtree's root"), path[path.len() - 1])
        });
        self.walked.insert(Rc::as_ptr(chain), walked.clone());
        walked
    }
}

pub(in crate::backend) fn offset_key(offset: DVec3) -> [i64; 3] {
    [
        (offset.x * 1e6).round() as i64,
        (offset.y * 1e6).round() as i64,
        (offset.z * 1e6).round() as i64,
    ]
}

