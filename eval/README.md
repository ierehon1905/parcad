# The eval corpus

A bucket of parts with expected measurements, plus the refusals that are
supposed to happen. Run it:

```bash
cargo run -p parcad-eval                          # everything
cargo run -p parcad-eval -- --case bracket        # substring match on the name
cargo run -p parcad-eval -- --update              # re-record from what was measured
tools/build-worker.sh --release                   # every case needs the worker
```

Cases run the **DSL script**, not a checked-in graph, so `app/src/dsl.ts` is
under test too: a graph fixture goes stale without anyone noticing, and one here
already had. Without the worker the cases report `SKIP` once with the reason,
rather than failing every case with the same message.

## A case

```json
{
  "name": "shelled-box",
  "script": "eval/scripts/shelled-box.js",
  "why": "17112 mm3 is a hollow box; roughly 21600 is the shrunken solid ...",
  "brep": { "size": [64.0, 39.0, 22.0], "volume_mm3": 17112.0, "faces": 12 }
}
```

`why` is for the person reading a red line six months from now and deciding
whether it is a regression or an intended change; it is the field most worth
writing carefully. Every measurement is optional — a case asserts only what it
is about, a field left out is recorded by `--update` and never checked, and a
case with no `brep` block is not a claim that the part builds. The key is
`brep` because for a long time an `implicit` half sat beside it, measured by a
distance-field backend that has since been deleted; the exact kernel is the
only one, and every case runs on it.

**Tolerances are exact-kernel tolerances:** 0.01 mm per axis and 0.05 % on
volume, overridable with a `tolerance` block. Topology counts (`faces`,
`edges`, `curves`) are never tolerated — a face count that is close is a
different part. A `perception` block holds closed forms derived by hand for
rays, points and a thickness sweep; `--update` never writes it, so a drift
there is a defect rather than a value to re-record.

**Every measured case is held to one rule it does not have to state:** each
face names at least one chain of the nodes that made it, each node an input
of the next, ending at the root of the face's body (`FaceSummary::made_by`).
A `made_by` block pins which chain, for the faces a case points at by their
centroid, with the chain written as op names read off the script:

```json
"made_by": [{ "at": [8.0, 0.0, 0.0], "chains": [["cylinder", "translate", "difference", "fillet"]] }]
```

Like `perception` it is derived by hand and never written by `--update`.

**And to a second:** the reply's `uneven_finish` is exactly what the case
lists, and a case that lists none says the part has none
(docs/PERCEPTION.md §28). A sharp sibling or a dying blend that appears on a
part nobody planted one in is either a real omission in the script or a
false alarm in the rule, and both are worth a red line. `--update` records
the lines a build reports; read each before keeping it.

## A case that needs longer

The kernel gets the host's budget, 20 s or `PARCAD_OCCT_TIMEOUT`, and a case
that knows it needs more says so in its `brep` block:

```json
"brep": { "timeout_s": 120.0, "volume_mm3": 117741.754 }
```

A stated budget never shortens the host's. Every case that spends more than
half its budget prints a `SLOW` line and is counted at the end, still passing:
a case at 9 s of a 20 s budget is a failure on the first busy afternoon, and
the line is there so it is budgeted, or made cheaper, before then.

## A refusal

```json
"brep": {
  "refuses": {
    "kind": "rejected",
    "message_contains": ["scale uniformly"]
  }
}
```

`kind` is one of `rejected`, `crashed`, `timedout`, `host`, or `error` (before
the kernel sees the part: the script threw, or the graph layer refused it). `crashed` is a legitimate expectation:
OCCT segfaults on some impossible fillets, and what is asserted is that the
outcome arrives as a typed error with a breadcrumb, not that OCCT survives.

`message_contains` is the load-bearing half, because "refuse rather than
approximate" is worth nothing if the refusal does not name the fix: the
assertion is on the words a reader needs, not on the fact of an error. A case
that must refuse and instead returns a part fails loudly, quoting the part it
got — a believable wrong answer is what this corpus exists for.

A refusal that names a value it built ("Largest radius measured to build on
this seam: 1.13 mm") is held to that, not to the number: a search on the kernel
finds a different one under another compiler. `builds_with` reads the number
after `after`, writes it into every `field` of the graph that holds `refused`,
and fails unless that part builds closed:

```json
"builds_with": { "after": "Largest radius measured to build on", "field": "blend", "refused": 2.0 }
```

## A value no mesh fixes

A part that touches the bed at a point stands on whichever triangles the mesher
laid there, which moves between compilers. `stands_on_under_mm2` replaces
`stands_on_mm2` with a ceiling derived by hand, and `--update` leaves it alone;
`ellipsoid.json` derives its own.

## A fit

A case can lay other scripts against its part, as `check_fit` does:

```json
"fits": [
  { "reference": "eval/scripts/fit-in-the-holes-pin.js", "verdict": "clear", "clearance_mm": 0.25 }
]
```

Each reference is asked twice on the worker that has just evaluated the part,
so the second answer is built from that worker's cache. `--update` records
the first answer — verdict, clearance, shared volume and both solids' bounds —
and holds the second to it; a reference that does not build, or a second
answer that differs, fails even under `--update`. `fit-in-the-holes` is why: a
worker once built a fit's reference from the part's cache.

## Known defects

```json
"brep": {
  "size": [10.0, 10.0, 10.0],
  "known_defect": "fillet has no post-condition; see docs/ROADMAP.md"
}
```

Reports `XFAIL` with the reason and stays out of the exit code. A case marked
this way that *passes* fails the run instead — a stale marker hides the next
regression in the same area. `--update` never records over one, because writing
the wrong answer down as the expected one is exactly what the marker prevents.
`known_defect_on: ["linux-x86_64"]` limits the marker to those platforms
(`os-arch`, as Rust names them); everywhere else the case must pass.

A refusal the kernel only needs on some compilers takes `or_builds`: the faces
and volume of the part built right, which then passes in place of the refusal.
`refuse-union-grazing-domes.json` uses it.

## The other half

This is the deterministic floor: what the kernel computes. What a *model* does
with those numbers is measured separately, by the cases in
[`eval/field/`](field/README.md). Ablation of perception channels — "does the
agent still get this right without renders?" — is in neither yet, and needs a
bundle format saying which artifacts a case exposes, a question set with
expected answers, and a runner that grades the replies.
