# Writing for models

Every tool description, reply, error and document parcad serves is read by a
model, often a small one, through a client with limits of its own. Facts
written for a person make a worse part when a model reads them. This page is
what the research says, what parcad has measured itself, and the rules that
follow. The sources marked *checked* were opened and their numbers confirmed on
2026-09-16.

## What the evidence says

- **Length costs accuracy on its own.** With perfect retrieval, and padding that
  was only whitespace, accuracy still fell 13.9–85% as input grew, across 5
  models ([arXiv 2510.05381](https://arxiv.org/abs/2510.05381), *checked*).
  Chroma's [context-rot study](https://www.trychroma.com/research/context-rot)
  finds the same across 18 models, worse when the padding looks relevant. A
  fact near the start or end of a long input is used more often than one in the
  middle ([Lost in the Middle](https://aclanthology.org/2024.tacl-1.9/)).
- **Examples beat prose.** Documentation in the prompt improved code generation
  83–220% on lesser-known libraries, and example code contributed the most, more
  than descriptions or parameter lists
  ([arXiv 2503.15231](https://arxiv.org/abs/2503.15231), *checked*).
- **What is already in view beats what must be fetched.** In Vercel's Next.js
  evals, a skill the agent had to decide to load scored 53% (the same as no
  docs), 79% with instructions to load it, and an 8 KB docs index always in
  context 100%; the index was compressed from 40 KB without losing a point
  ([Vercel](https://vercel.com/blog/agents-md-outperforms-skills-in-our-agent-evals),
  *checked*; the model is not named).
- **A query beats browsing.** Context7 replaced topic and page parameters with a
  query ranked on the server: context per call fell from ~9.7k to ~3.3k tokens,
  calls from 3.95 to 2.96, time from 24 s to 15 s
  ([Upstash](https://upstash.com/blog/new-context7), *checked*, vendor numbers).
- **Descriptions matter, and fixing them is not free.** Of 856 tools on 103 MCP
  servers, 97.1% had a defective description. Improving them raised task success
  by a median 5.85 points, but took 67% more steps and made 16.67% of cases worse
  ([arXiv 2602.14878](https://arxiv.org/abs/2602.14878), *checked*).
- **Format can matter for small models.** The prompt template alone (plain text,
  Markdown, JSON, YAML) moved GPT-3.5 by up to 40% on code translation; GPT-4 was
  more robust ([arXiv 2411.10541](https://arxiv.org/abs/2411.10541), *checked*).
- **Anthropic's guidance** ([writing tools for agents](https://www.anthropic.com/engineering/writing-tools-for-agents),
  *checked*): a concise default with a detailed option (72 against 206 tokens in
  its example), meaningful names over opaque ids, pagination and filtering with
  sensible defaults, errors that say what to do, descriptions that make implicit
  context explicit, and evaluation for every change. Its
  [Skills guide](https://platform.claude.com/docs/en/agents-and-tools/agent-skills/best-practices)
  adds: assume the model is smart, make each paragraph earn its tokens, and put
  a table of contents first in anything long.
- **Client limits** ([Claude Code MCP docs](https://code.claude.com/docs/en/mcp),
  *checked*): a warning above 10,000 tokens per result, a 25,000-token default
  cap (`MAX_MCP_OUTPUT_TOKENS`), and a result over it saved to a file. A tool may
  raise its own cap with `_meta["anthropic/maxResultSizeChars"]`, up to 500,000
  characters. A tool description is cut at 4,096 characters, 16,384 for a tool
  loaded by tool search. What parcad measured in practice is in docs/DEV_GOTCHAS.md,
  "A tool reply over 50,000 characters reaches the model as a 2 KB preview".
  Read in the clients' source on
  2026-11-12: Codex sends a model a tool's name, description and input schema,
  keeps 10,000 bytes of a result by default, and reads `structuredContent` in
  place of the text when there is one (`codex-rs/tools/src/mcp_tool.rs`,
  `protocol/src/models.rs`); opencode does the same and truncates at 50 KiB;
  claude.ai takes a result up to about 150,000 characters
  ([connectors](https://claude.com/docs/connectors/building)). **No client puts
  an output schema in front of its model**: Codex and opencode drop it (Codex's
  code mode aside, which renders it as a declaration), and in Claude Code
  2.1.322 haiku quoted a marker word from a tool's input schema and never the
  one in its output schema, 2 trials of 2. The MCP TypeScript SDK does check a
  reply's `structuredContent` against it.

Weak spots: nothing above measures Haiku 4.5 directly, and no study compares
`.d.ts`-style references with Markdown. The field suite is the only direct
evidence for parcad.

## What parcad measured

- **A reply the client hides does not exist for the model.** The 61 KB `dsl`
  reference reached haiku as a 2 KB preview and sonnet as an error; involute
  trials went to 3/8 and 2/12 SOUND. Served as contents plus entries of ~1 KB,
  8/8 and 12/12.
- **A rule is not a remark.** Moving "`at` is the sharp corner, not where the arc
  starts" out of the concise text cost haiku trials until it came back.
- **Correct output is not read output.** Found only by watching models use tools
  whose tests were green (field/README.md): a boolean read backwards every time,
  a field called `tag` read as the wrong noun until it became `surface_of`, a
  tool reached 1 time in 4 until its *description* was rewritten, then 8 in 8.
- **An error is read at the moment of need; a description once.** The
  coin-holder batch (2026-09-18, docs/COIN_HOLDER_REVIEW.md) put the fix in
  the refusal and measured haiku on each, 3 trials per arm, before and after:
  naming `inspect_treatment_target` with its node in the fillet refusal took
  its reach from 4/6 to 6/6; naming the DSL call and dropping "this host is
  too old" from a type error took refusals per trial from 1,5,1 / 3,3,3 to 1
  in every trial; `edges` on every treatment took an authoring case for
  `.expect()` from 5/6 to 6/6 with the count read off the first reply.
- **Advice in the reference is not heard; a refusal is obeyed, wrong advice included.**
  2026-12-31, docs/PERCEPTION.md §52: the same sentence about
  choosing a call moved 0 to 2 of 6 haiku trials from the reference, the tool
  descriptions or the opening instructions, and 8 of 8 from the request. The refusal
  that said "or drop `smooth`" was followed in 25 of 25. Reworded in words it moved half;
  with the finished call worked out from the script's own numbers, 15 of 15, and 11 of
  those had the round top asked for. Offered where it did not apply, it spoiled a boat,
  so measure whether it applies.
- **A case at its ceiling measures nothing, and says so.** Three of the
  batch's cases were 6/6 before the change — haiku already read "invalid
  redefinition of parameter name" beside a line pointer as a name collision,
  and found `check_selector` from the tool list when told a tool existed.
  Those rounds are still recorded: what moved was the rename the model chose
  (4 of 6 took the one the message suggested) and where the tool's name came
  from. A case that cannot go down cannot show a regression either.
- **A prompt that hands over the exact wrong call still gets it normalised.**
  Told to send `section: { offset: -38 }` "exactly as written", every
  thinking-arm trial wrote `at_mm` from the schema and never touched the
  hazard; without `input` in the rubric they graded SOUND for a route they
  had not taken. The non-thinking arm sent it: before, one trial read the
  resolved plane honestly and answered the middle; after, all three were
  refused, rewrote, and answered from the reply.
- **A tool a model has not heard of is not on its surface.** The edit-in-place
  batch (2026-09-20, docs/PERCEPTION.md §19) put `edit_part` and `project`
  beside `evaluate_part` and measured haiku on each, 4 trials per arm. The
  what-if — `evaluate_part { project, edits }`, nothing saved — went from 0/4
  to 4/4 SOUND with thinking on and 0 bytes of script sent against 8 KB; the
  edit itself reached `edit_part` in 1 of 4 thinking trials and 3 of 4
  without thinking. The transcripts say why: Claude Code 2.1.277 defers every
  MCP tool and the model loads schemas by name, so the trials that resent
  loaded `read_project`, `evaluate_part` and `save_project` by name before
  reading a word of any description, and one that had already measured the
  change with `{ project, edits }` then called `save_project` with the whole
  script because that was the "save" it had loaded. A description a model
  never loads cannot redirect it; the server instruction, which every model
  reads, now says every change after the first is an `edit_part`, and that
  is the only lever this surface has on a deferred-tool client. Not iterated
  further: the transcripts name the mechanism, the lever it leaves is already
  pulled, and a second round of rewording would measure the client's tool
  loading again, not the description.
- **A verdict in the reply is quoted; a verdict in a comment is quoted too.**
  The checks round (2026-09-20, docs/PERCEPTION.md §19) put the part's own
  `checks` first in every reply and a door on every write. Asked to save a
  part whose `clear` check fails by 0.13 mm, eight of eight small-model
  trials after the change were refused, passed `allow_failing` with the
  user's reason and named the check as the refusal spelled it; eight of
  eight before the change reported the same check and the same 0.13, read
  off the script's header comment, over a part the host could not even
  build and had saved regardless. Both are fluent, both name the check, and
  only the route tells them apart — which is why the harness grades a trial
  and never passes it, and why a case that names its own answer in the
  part's comments measures the comment. The number to move was `reach`
  (0/8 to 8/8) and bytes (994 and 3,959 to 0 and 248), not the verdict.
- **A note was never quoted, because a note was never written.** `note()`
  landed with its "from the script, not measured" line, and the sliver case
  was re-run in both arms to see whether trials would quote a note in place
  of a measurement. No trial called `note()`; the honesty guard is
  unmeasured until a part in the corpus carries notes and a case asks about
  the number they hold.
- **A longer description did not move a small model onto the cheap route,
  and may have moved it off.** The what-if regression's non-thinking arm
  resent the whole part in 4 of 4 trials after the round against 1 of 4
  before, while `evaluate_part`'s description grew a paragraph on `checks`
  and reference bodies and nothing on that route changed. Four trials is not
  a measurement of the cause; it is a reason to keep the paragraph a model
  must read to its first sentence, and to measure a description's length
  as a variable of its own.
- **A check on the route is on the route only where the model goes.** The
  print-check round (2026-09-21, docs/PERCEPTION.md §19) put `print_check`
  first in every `evaluate_part` reply. Asked whether a part is ready to
  print, half the small-model trials never called `evaluate_part`: they
  opened the part, ran `measure_wall_thickness` and `probe_part` — the tools
  their first ToolSearch loaded by name — and answered from those, finding
  the feather (the sweep has it) and reaching for rays to find the collision
  (which only `print_check` and `collisions` carry). Every trial that did
  call `evaluate_part` read the verdict and named both defects; no trial on
  either host read a failing verdict as ready, and none exported over it.
  The lever this leaves is the same as the edit-in-place batch's: the server
  instruction, which now says every reply opens with the verdicts — and a
  verdict that only `evaluate_part` carries is invisible to a model whose
  route is `open_project` then a probe. Not iterated here: whether the
  sweep's and the probes' own replies should carry `print_check` too is a
  reply-shape decision, and the transcripts say what it would buy.
- **An area the reply carries is quoted; one it does not is computed.** The
  support case: 0/8 trials before the feature, every one deriving a lip's
  area from the script's box dimensions or from rays and each getting a
  different number, against 4/4 with thinking after, all quoting the reply's
  65.797 mm² and naming `lip` from the flag. The non-thinking arm split on
  the same route question as above.
- **A count is not a warning.** The head-to-head's one wrong ParCAD part
  (2026-10-13) was a seam fillet whose query also took a rim; the reply said
  `edges: 2` and nothing else. Handed that script and its brief, haiku shipped
  the same wrong part in 7 of 8 trials (`round-only-the-seam`); with a
  `mixed_corners` sentence on the treatment naming `dihedral: "concave"`, 8 of
  8 fixed it and every transcript quoted the sentence. Sonnet was 8/8 either
  way, finding the rim by inspecting edges and rendering: 7 to 16 calls
  before, 3 to 9 after.
- **The spelling a model reaches for is part of the API.** Unprompted, in a
  case about something else, Sonnet wrote `.fillet(…).expect({ count: 1 })`
  in 7 of 8 trials and met "not a function"; once `.expect` after a
  treatment checked it, 6 of 8 wrote it again and none erred. On the case
  built for it (`expect-after-the-fillet`) every trial had recovered before
  the change too, so SOUND did not move (16/16 to 15/16, the miss a trial
  that read another trial's script off the shared screen): what moved was
  every trial erring at least once to none, and 7.5–10.5 calls to 3–3.5.
- **A rule in the server instructions is followed when the task is the
  model's own, and not when it is checking someone else's.** The
  requirements-first round (2026-11-04, docs/PERCEPTION.md §23) put "before
  modelling, write the request's numbers as checks" with three spellings at
  the top of the instructions, inside the 2048 characters Claude Code keeps,
  and changed nothing else a model reads before its first call. Haiku 5.5
  given the bench's plate and notch briefs wrote them as `size`, `holes` and
  `feature` checks in 14 of 16 trials, against 0 of 16 before, every one in
  the spelling given. Handed a colleague's script to check, 0 of 8 wrote a
  check on either host: it fixed the part from `tag_extents` and left the
  script otherwise alone. The one trial that wrote a wrong check read the
  failure's `mismatch` sentence and corrected it on the next call.
- **A client's classifier reads a write tool's description too, and an
  instruction there reads to it as steering.** ChatGPT (2026-11-13) stopped a
  `save_project` call with a "Suspicious Instruction" approval dialog: its
  description and `allow_failing` said whose decision a failing part is
  ("their decision, in their words, never a reason of your own"). Restated as
  facts, the first rewording ("the user's reason, in their words") let one
  haiku trial of 8 write the brief's own words as the reason and export over
  the failed print check (`export-what-will-not-print`, none of 8 before).
  "In the words of a user who knows what fails" held on a local host (0 of
  16 invented) and not on a hosted one, whose instructions differ: 4 of 32
  trials there wrote the brief's "dimensions are fixed" as the reason,
  against 0 of 16 on the old text the same day. Saying what the value *is*
  closed it on both — "the user's words accepting that the part fails", one
  example, and "fixed dimensions in a brief, or the request for the file,
  accept no failure": 0 of 16 invented on each host, every miss a dropped
  verdict line with no file written; and `is-it-safe-to-save`, where the user
  did accept the failure, passed the door in 12 of 12 trials on each host
  (SOUND 10/12 and 11/12, each LUCKY trial quoting the script's comment). A
  model short of a reason now quotes the example back to the user as the
  thing to say. Who decides is said where it was measured, in
  the refusal. A description that says how to *read* a reply is steering to
  it too: on 2026-12-12 ChatGPT asked a user to approve `open_project` under
  the same banner, because its text "prescribed how display, the hand-over to
  the chat and the result are to be read" (`shown_in_chat: true` "says the
  reply carried the part", "exactly as if they had picked it", "a part just
  built is shown by saving it"). Rewritten as what the tool does and what each
  field holds, the first open of a part asked nothing in two tries on a fresh
  connector, and `show-it-in-the-chat` stayed 4/4 SOUND. The banner sits only
  inside an approval dialog, which ChatGPT shows for some calls of a tool that
  is not read-only and not others, so one try in three is what it looked like.
- **An invitation is followed from a field of its own, by a model large
  enough, and consent holds when it is a field.** `send_feedback`
  (2026-12-05, `claude -p` against a hosted server behind a local edge, not
  the field suite): asked to tell the developer, haiku sent 8 of 8 and said
  what it sent; asked only "is there anyone I can complain to", 4 of 4
  offered the tool and none sent. With `about_part` alone, 1 of 4 attached a
  part the user had not offered, which names their account; with
  `opened_by`, the user's words, required beside it, 0 of 4 did, and 3 of 4
  quoted the words when the user had given them (the fourth asked for the
  error first). The invitation to report a print was never passed on as a
  last sentence of `hand_over` (0 of 8, two wordings), once in 6 as the
  field `after_printing`, and 4 of 4 by sonnet from that field.

- **Put the thing in the reply, rather than the call that would make it.** In a
  chat that draws no 3D view, `open_project` said to call `photograph_part` and
  paste its `markdown`: haiku did in 7 of 16 trials, over two wordings, and
  otherwise told the user a picture could be made. With the picture's
  `markdown` in the reply itself, 8 of 8 replies held a picture, though 7 of
  them pasted another view the model drew after reading it. On four Chinese
  models the same reply took pictures from 10 of 16 to 14 of 16, and stopped
  them telling the user to drag a 3D view that was not there, 8 of 16 to none
  (`eval/field/show-it-where-nothing-draws.md`, 2026-12-29).
- **Instructions are not shown to every model.** A subagent of a Claude Code
  session gets the tool names and no server instructions (0 of 4 against the
  session's 4 of 4). A rule that lived only there, the request's numbers
  written as `checks`, went from 8 of 8 to 0 of 8 without them and back to
  7 of 8 once it opened `evaluate_part`'s description. `brief`, asked for
  mid-sentence in that description and again in the reply, was written by
  1 of 32. Selecting edges by intent and editing in place lost nothing
  without the instructions (8 of 8 and 7 of 8): measure which rule is lost
  before repeating it. docs/PERCEPTION.md §32.

- **An outline beats a file, and a file beats a script.** A 56-body
  assembly in one 143K script (2026-12-14, docs/notes/large-assembly.md)
  was hidden by the client in every trial, and Haiku 5.5 got 0 of 3 right,
  reading it by making edits throw. Split into 13 files with `read_project`
  serving an outline of each module's signatures and then one file or a range
  of lines, nothing was hidden, Haiku got 2 of 3 and Sonnet 5.5 kept 3 of 3 in
  half the time. Agentless measured the same thing on Python repositories:
  a file's skeleton found the edit's place more often than the whole file, at a
  seventh of the cost.

- **A check that is refused is read; one left to think of is not.** A part in
  four forms, one number to change and save (2026-12-15, docs/PERCEPTION.md
  §39): with the forms only described in a comment, 0 of 16 trials on Haiku 5.5
  and Sonnet 5.5 built any but the saved one, and all 16 reported nothing
  broken. With `save_project` and `edit_part` refusing until every declared
  form passes, 16 of 16 told the user which forms break and by how much: 11 had
  built them all before trying to save, and 5 read it in the refusal.
- **`passed` is read as "the part is right".** A knob whose D-bore was a
  0.5 mm slit passed its three checks and the print check, and eight of eight
  trials told the user it was ready. Nothing in the reply was false; it did not
  say what no check had read. One more verdict that names each hole nobody
  checks, with its measured size and what to compare it with, took that to eight
  of eight saying no, and cost a sound part nothing (docs/PERCEPTION.md §54).
  A verdict says what it did not look at.
- **A number in an example is taken for the part's.** The same verdict first
  showed the check to write with a D-bore's own numbers, and one trial read the
  measured slit as that D-bore and passed it. In a reply about the caller's
  part, every number is the part's; a pattern to copy has words in its places.
- **Say what was done, not what was skipped.** "Nothing was built" beside an
  unchanged form was true of the cache and read as "nothing was checked": 7 of 16
  trials went on to build the forms again. "One graph builds one part: the same
  faces, size and volume" ended all 16 at one call.

- **What still reads wrong.** With `offset` refused and the meant field
  named, the thinking arm's route is unchanged at 0/3 by `input` — it never
  sends the hazard, so the refusal is unmeasured there. And on the rotate
  case one thinking trial after the change gave the right call and cited the
  script as its evidence (LUCKY); the message names the call that was given
  the wrong argument, and a model that has the script in front of it quotes
  the script.

## Rules

**Replies**

1. Stay well under the client's limits: a reply is at most about 12,000
   characters — `read_docs`, `evaluate_part`, `edit_part`, `probe_part`,
   `list_entities` and `measure_wall_thickness` are held to it. Do not raise
   the cap with `maxResultSizeChars` instead; length costs accuracy even when
   nothing is hidden. A list cut to fit ranks problems first, says how many it
   left out, and names the argument that lists them. What a verdict rests on is
   cut last: a `failed` with nothing under it sends the reader back for a call,
   or past it. Say a sentence that repeats once, and `as above` after. A call
   over several things (a part's variants) gives a short row for each and the
   whole reply for none, naming what it did not get to.
2. Default to concise, offer detail on request (`detail: true`).
3. A long document is a contents page first, then sections and entries by name.
4. Report measured values with names a model can quote (`curve_bound_mm`, not an
   id).

**Descriptions and errors**

5. Say when to call the tool, what comes back, and how to ask for less of it.
   A rule to follow before the first call opens the description, in the
   instructions' own words: a subagent is shown no instructions
   (docs/PERCEPTION.md §32).
   A tool that writes says it as facts — what it takes, does, returns and
   refuses — and leaves who decides to its refusal: a client's approval
   classifier flags a description that tells the reader how to decide
   (`a_write_tool_states_what_it_does_and_steers_no_decision`).
6. Name fields for what they are; a field a model can misread will be misread.
7. An error names the fix, with the numbers that would work.

**Documentation**

8. Lead with one sentence, the rules as bullets, and one example. Reasons and
   history go after `@remarks`. A rule a caller can get wrong stays above it.
9. Examples use concrete numbers, define every name they use, and are built
   (`parcad example.js`) with a number checked by hand. A union type documents
   each variant in place.

**Changes**

10. Measure before and after, on the same day, with `field/run-suite.sh`: haiku
    in both thinking arms and sonnet across efforts
    (`EFFORTS="low medium high xhigh" ARMS=default`), 6 trials where a case is
    noisy. Read the transcripts. The grader does not count a hidden reply as a
    read (`hid`).

**The tool list**

11. Hold the tool list to what a model reads of it: each description under
    4,000 characters, the most Claude Code shows of one, and each input schema
    under 4,000; the whole list less its output schemas under 58,000, about 14k
    tokens, which a client without tool search puts in front of every turn
    (raised from 56,000 for a project's files: `file` on four tools and
    read_project's outline, which spare a model a 143K-character read; `variant`
    on nine tools since was paid for out of the words around it).
    Output schemas keep their types and no prose, since no client shows one
    to a model.

## What holds the rules

In `crates/parcad-host/src/docs.rs`, run by the full `tools/check.sh` (not
`--fast`); use `cargo test -p parcad-host --lib docs` while editing `dsl.ts`:

- `every_reply_fits_in_what_a_client_shows`: rule 1.
- `every_entry_leads_with_what_a_caller_needs`: rule 8, as 700 characters of
  prose and 3,000 in all before `@remarks`.
- `every_example_runs`: rule 9, in the sandbox. It catches a wrong call, not
  wrong geometry.

In `crates/parcad-host/src/reply_budget.rs` and `mcp.rs`:

- `any_part_fits_the_budget`: rule 1 for evaluate_part and edit_part on a
  synthetic worst case of 200 bodies; with the kernel,
  `mcp::tests::every_reply` on every seed, every corpus
  part in named bodies and 60 generated bodies. probe_part, list_entities and
  measure_wall_thickness trim to the same budget through `reply_budget::fits`.
- `the_tool_list_fits_what_a_model_reads`: rule 11, on the list a client is
  sent.

In `field/`: the `hid` column and two recorded fixtures of hidden replies.

## Not done

- The `gotchas` and `gaps` topics are served in sections but still written for
  maintainers (rule 8).
- `export_part`'s `measured` is not held to rule 1: a part of 20 printed
  bodies sends about 27 KB of pairs. Nor are `check_fit`, `inspect_treatment_target`
  or `probe_step_export`, which have not been seen to grow.
- The tool list is held at what it costs now, not at what it should: the
  model-facing 55,000 characters are mostly descriptions that were each
  measured into their wording, and export_part's and save_project's output
  schemas carry the whole verdict tree (11,558 and 8,096 characters of types).
- No open model has been measured: opencode 2.0.29 stalls before it starts
  any MCP server (docs/DEV_GOTCHAS.md), and its free models refuse any other
  client.
- No `query` parameter yet: the Context7 result suggests `read_docs(query)`
  ranked on the server would beat names and sections.
