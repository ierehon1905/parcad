# A large assembly: its checks and its files (2026-12-13)

What a 56-body desk controller cost a model, what was measured and what was fixed.
What is left is in docs/NEXT.md, "A large assembly, what is left".

The desk controller (56 bodies; 142 checks: 106 clearances, 19 turns
through a travel, 14 contacts, 3 slides) is what a large part costs a model,
and almost none of it is geometry. Installed 0.0.39 worker, one host, under
`taskpolicy -c utility` at load 15 to 21; wall time of `parcad call
evaluate_part` with `timeout_s: 600`:

| what was evaluated | wall | build (`kernel_ms`) |
|---|---|---|
| the assembly, cold | 185.5 s | 27.0 s |
| the same after one key's dowel holes changed | 160.7 s | 0.36 s |
| that change with its checks removed | 0.87 s | 0.17 s |
| one key alone, from its own file | 0.14 s | 0.07 s |

- *The checks are the time, and an edit pays for all of them.* The build
  cache already rebuilds only what changed (27 s to 0.36 s); the 142 checks
  are judged again in full, one after another, whatever moved. On the
  light-pipe edit to that part (18 trials, Haiku, Sonnet and Opus), 14 trials
  hit `evaluate_part`'s 20 s default two or three times each.
- *Its agent split it into files, and every file carries the whole library.*
  The project came as 26 scripts: the assembly and one per printed body, each
  a copy of the same 1261-line, 106K-character library followed by one
  `return` of one body. A helper changed is a change in 26 places: a part
  cannot share code, since `importPart` hands back shapes and a project holds
  one `part.js`. The library's 65 function signatures are 1.6K of its 106K.
- *Reading it is the other cost.* `read_project` of the 143K-character
  assembly is hidden whole by the client; Sonnet made up to 32 `evaluate_part`
  calls in a trial, most of them to read the script by making it throw.

**Landed:** a motion check is its units — each pair, and a long clearance
pair in spans of its range — each kept under its two bodies' build keys,
swept side by side on copies of its own, longest first, and carried into the
next request when a request's time runs out (docs/ARCHITECTURE.md, "One
worker serves many requests"). The 120 checks that are not motions were 0.9 s
and already read kept pairs; the 22 motions were 151 s. Before spans and
deadlines the key edit went from 152 s to 2.5 s and cold from 180 s to 110 s,
every reply byte for byte the old one.

Since 2026-12-25 a sweep asks the kernel only what the meshes cannot settle: 77
motion pairs of a 66-body controller went from 508 s to 62 s, every least gap,
depth and verdict the same (docs/ARCHITECTURE.md, "One worker serves many
requests").

## In several files

A part can be several files since 2026-12-14 (docs/ARCHITECTURE.md, "A project in
several files"), and `read_project` outlines them and returns one file, a range of
lines or one symbol.

The controller split into 13 files (lib.js, eleven body modules, part.js;
two names moved into lib.js so no two files import each other) builds the
byte-identical graph of the one-file assembly, 2204 nodes, and each of its 25
print poses rebuilt over the same modules is byte-identical to its own file.
The light-pipe edit, same day, both hosts with the motion-check work of 2026-12-13,
3 trials per model, thinking 8000:

| | right | errors per trial | hidden replies | calls | seconds |
|---|---|---|---|---|---|
| Haiku 5.5, one file of 143K | 0/3 | 13, 10, 6 | 1–2 in every trial | 20, 22, 14 | 156, 91, 333 |
| Haiku 5.5, 13 files | 2/3 | 3, 5, 7 | none | 14, 14, 16 | 179, 260, 373 |
| Sonnet 5.5, one file of 143K | 3/3 | 3, 14, 3 | 1–2 in every trial | 16, 23, 16 | 276, 401, 236 |
| Sonnet 5.5, 13 files | 3/3 | 1, 2, 2 | none | 11, 12, 10 | 122, 108, 175 |

Every trial after read the outline and then one file or a range; none read
the script by making an edit throw. The grader marked two of Sonnet's three
LUCKY for quoting the script's comment on print orientation, not the volume,
which each measured; one before-trial is VOID for a stray tool. What still
costs is item 1: the one Haiku miss after timed out building the whole
assembly with its checks, and Sonnet built key1 alone, by an edit returning
only that body, to get past the same wait.
