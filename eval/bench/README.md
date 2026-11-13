# The model bench — ten parts a person would print, measured

`eval/field/` asks whether a model can *read* one tool. This asks whether it
can *build the thing*: ten ordinary parts, given in the words a person would
use, each with a scoring spec the model never sees, and every number taken by
running parcad's own measurements on whatever solid came out.

**The model's own `checks` do not count.** A model that writes a weak check
cannot score with it, and one that writes none is not punished for it either.
The script a trial delivered is saved under a name of ours and measured from
the outside: `evaluate_part` for size and the print check,
`measure_wall_thickness` for the thinnest wall, `probe_part` for whether there
is material where the request asked for some, `check_fit` against a reference
object written here, a `turns` check of ours through `importPart` for anything
that moves, and `export_part` for whether a file could be written at all.

```bash
# a server of its own, with its own parts folder
PARCAD_PROJECTS_DIR=/tmp/bench-parts PARCAD_EXPORT_DIR=/tmp/bench-exports \
  PARCAD_HTTP_PORT=4357 PARCAD_OCCT_WORKER=$PWD/target/release/parcad-occt-worker \
  ./target/release/parcad serve &

eval/bench/run.py first --models claude-haiku-5-5,claude-opus-5-5 --trials 2 --port 4357
PARCAD_HTTP_PORT=4357 eval/bench/score.py --run eval/bench/runs/first
PARCAD_HTTP_PORT=4357 eval/bench/render.py --run eval/bench/runs/first
eval/bench/summarise.py --run eval/bench/runs/first --markdown
```

## The files

| | |
|---|---|
| `tasks/<part>.md` | the prompt the model sees, and nothing else. `{{SLUG}}` is the trial's own name |
| `specs/<part>.json` | the hidden spec: every check, with the one line it is worth in a write-up |
| `reference/<part>.js` | parcad's own answer. Every one passes its spec, which is what says the spec can be met |
| `run.py` | trials: one directory each, outside the repository, parcad's tools and no shell |
| `score.py` | the measuring, and `results.json` |
| `render.py` | one iso view per model per part, and the grid they make |
| `summarise.py` | the tables |
| `mcp_client.py`, `gateway.py` | an MCP client, and a tool loop for models whose own CLI cannot be used |

## The rules this was built under

**A reference solution is not optional.** A spec nobody has met is a spec that
may be unmeetable, and a column of zeroes then says nothing about the models.
Every `reference/*.js` here passes every hard check in its spec — 108 of them —
and a spec changed without re-running them is a spec that no longer means what
it says.

**Every number the prompt states must be measurable from outside.** That is why
each prompt ends with a short "where to put it": the bed at z = 0, the origin
named. It is prescriptive, and it is the price of a hidden spec that can be
checked without reading the model's script. A write-up should say so.

**What the scoring cannot see.** Whether the part is nice to use, whether a
wall is in a sensible place, whether the shape is what the person pictured.
It measures what was asked for in millimetres, and a part can pass every check
here and still be ugly or silly.

**Two harnesses, named.** Anthropic's models run under `claude -p`; anything
reached through the OpenCode gateway runs in `gateway.py`, because
`opencode run` (2.0.29) hangs as soon as any MCP server is configured — a dead
port and a local stdio command hang identically, and nothing ever reaches the
socket. A table that mixes them says which is which.

**A failure of ours is not a result about a model.** A trial whose transport
died, whose harness threw, or whose server was restarted under it is recorded
as what it was.

## One part that was written and withdrawn

A snap latch — a hook on the lid catching a lip on the base — was written,
specified and abandoned, and the reason is worth keeping. The check would have
been `clearOf` through the swing and `catches … deeperThan 0.8` over the last
few degrees, which is what the DSL offers and what the geometry wants. It
cannot pass on rigid bodies: a hook deep enough to hold has to travel through
the lip to get behind it, and a swept clearance check is right to refuse that.
Real snaps work because the hook bends. Nothing here models a part bending, so
the requirement is not expressible, and a spec no reference solution can meet
is not a spec — it is a column of zeroes that would read as a finding about
models.
