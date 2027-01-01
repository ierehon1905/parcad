# What one coin-holder session taught

A review of one Claude Code session (2026-09-18): a user and a model designing a
3D-printable pocket euro coin holder over the parcad MCP. Six user turns, five
designs from scratch, 78 tool calls, 33 `evaluate_part`, 241 KB of script sent,
191 KB of replies read, nothing exported, nothing printed.

Code, cases and other documents cite the labels below (L2, B1, §2.3), so keep
them. The full reports, with the proposed designs and sizes, are in git:
`git show 90d87c4d:docs/COIN_HOLDER_REVIEW.md`. Dates are when a thing landed;
what is still open is marked **open** and nowhere else.

## What the session measured, and what it asserted

Every geometric claim was measured and the kernel caught real defects: 35°
knife edges at the C-arm tips, a catch reaching 0.6 mm into a 0.6 mm slot, four
fillets that could not build. Every mechanical claim was a guess: "needs no
supports" (five times, never measured; the user found the overhangs by eye),
"the arms are shaped to flex" (no stiffness, no strain), "print in PETG, PLA may
snap on the first press" (no material model). Three of the six user turns were
mechanics questions the tools could not touch.

Where the time went: 45 script sends, nineteen of them changing under ten lines;
11 round trips lost to language and tool-surface errors, one silently wrong
(`section.offset` was dropped and the cut went through the middle); 8 of 33
builds were hand-built rigs (coin stacks, tipped coins, a sliding coin) that then
went stale: the model wrote "not yet re-run on this version" twice.

## Still open

In the order they would pay. The first four need a sourced number or a caliper
before any code (docs/NEXT.md, "Blocked on a caliper").

1. `check_flex` (§2.4), then the snap, catch and hinge shapes that need it (§2.9).
2. `fit(kind, nominal)` for printed clearances other than holes (§2.5).
3. A catalogue of real objects with their profiles (§2.7), pockets included
   (Appendix C §1).
4. Filaments by name: `MATERIALS` (L6).
5. `{ at, cut }` in a section (L8).
6. A `styles` topic (Appendix C §8).
7. An exploded view (§2.8).
8. The pictures of a part's earlier versions, in the window (Appendix C §6).

Two things not to build: a rubric the model grades its own render against
(PERCEPTION §7's failure), and a style document per brand.

## Appendix A: mechanical

**§2.1 Printability per body, in the orientation it prints.** The user said "you
have overhangs 3d printer would struggle with" and the model rebuilt the part
rather than measure it. `stands_on` read 0.4 % on ten patches for every assembled
plate, a false alarm that teaches a model to skip the line. Landed 2026-09-21
with the print check: docs/PERCEPTION.md §6.

**§2.2 Motion.** Four hand-built rigs asked whether a coin slides out. A check
that samples poses can miss a contact between two of them, so either it carries a
certificate or it says it sampled. Landed 2026-11-05 as `turns` and `slides`:
docs/PERCEPTION.md §24.

**§2.3 `between_bodies` answered with the wrong quantity.** An interference of
0.002 mm³ was read as "securely blocked" when it is a graze about 2 µm deep, and
`touching` came back the same for two bodies sharing 2800 mm² of face and for two
meeting at a corner, so a corner touch was read as a seated stack. Landed
2026-09-21 as `depth_mm` and `contact_mm2`: docs/PERCEPTION.md §20.

**§2.4 `check_flex`: open.** "do you think pushing the thick plastic is
feasable?" was the user's second message, and nothing could answer it. For a
prismatic cantilever the root strain is closed form, `ε = 3δc / 2L²`: by hand,
the final part's split pin reads 1.12 %, and a slot 4 mm longer brings it to
0.34 %. What it needs:

- Solve straight cantilevers and circular arcs (Roark, Table 9.2) and refuse any
  tapered or branched member by name. The session's C-cups are arcs, and the
  straight formula is wrong on them by a large factor.
- Report the strain and its angle to the layers whatever the material. A force
  or a verdict needs a modulus with its source and its axis: printed plastic is
  30 to 60 % weaker across its layers.
- Insertion force is a range, never one number: friction of a printed flank is
  0.2 to 0.6. Refuse fatigue ("will it survive N cycles") and "PLA or PETG?".
- Prove it on a 20 × 4 × 2 mm beam bent 1 mm, 0.75 % exactly, and on the arc.

**§2.5 `fit(kind, nominal)`: open.** Six printed clearances in one part, all
invented. Holes are answered since 2026-12-15 by `brief({ holeFits })` and
`holeCoupon()` (docs/DSL_GAPS.md, "a hole sized for the printer"); pins, slots and
skirts are not. There is no ISO for printed fits, so the numbers come from a
coupon.

**§2.6 `note()`.** The model placed a 1 mm cube at 200 mm plus the character
count of a string, to read one number its own script had computed. Landed
2026-09-20. A note is requested and not measured, so the reply says so above
them; without that line it launders a guess.

**§2.7 A catalogue of real objects: open.** Ten lines of coin sizes were typed
from memory into all 45 scripts. They were right, and nothing could have said so.
The 20 cent coin is a seven-lobed flower and not a circle, so an entry needs a
profile and not only a diameter. Every entry names its source. It goes in the
parts library (docs/NEXT.md, "A measured parts library"), not in the language.

**§2.8 The way each body prints.** Three orientations were stated in prose where
no tool could read them. `.printedUp()` landed 2026-09-21, and the 3MF turns each
body by it. Open: a view with the bodies drawn apart, which is where a stack's
mechanism shows.

**§2.9 Snap, catch, hinge: open, after §2.4.** The snap pin was nine lines of
cones whose 45° barb sat exactly at the overhang limit, unchecked. A shape that
cannot read its own strain is one more shape nobody can check.

## Appendix B: language and tools

**L1. A DSL name as a local.** `const clearance = 0.6` failed as "invalid
redefinition of parameter name", though the model had read the rule eleven calls
earlier: a hazard a caller can trip on belongs in the error and not only in the
reference. Named 2026-09-18; since 2026-11-09 a part may shadow a DSL name.

**L2. `not` in a selector.** `">Z and not |Z"` was refused by a message naming
three spellings and nothing that would work. `not` landed 2026-09-21 in the query
form, and `any` 2026-12-20: docs/SELECTORS.md §3.

**L3. `.rotate(0, 0, 45)`.** The DSL took it and the kernel then blamed the
host's version. Since 2026-09-18 the arguments are checked at the call.

**L4. A field silently ignored.** `section: { plane: "x", offset: 0 }` named one
wrong field and dropped the other: a wrong measurement, not just a retry. Every
request refuses unknown fields and names the one meant since 2026-09-18.

**L5. Numbers arriving as strings.** `threshold_mm: "1.0"` and `--set
timeout_s=120` were refused. Read by the tool's schema since 2026-09-18.

**L6. Filaments by name: open.** `.material("pla-blue")` is the vocabulary of the
job, and only a hex colour is taken. A name would set the colour and the finish;
no strength is implied until a source gives one.

**L7. Four fillet failures in a row, 10 KB each.** Each named a buildable radius
and none said which edges were the trouble. Every treatment reports its `edges`,
and the refusal names `inspect_treatment_target`, since 2026-09-18.

**L8. `{ at, cut }`: open.** A cut corner was drawn as a turned box and landed in
the wrong place. Scoped in docs/NEXT.md, "`{ at, cut }`, scoped".

**L9 to L12.** `open_project` handed back the script just sent; `tags` repeated
one name nine times; `read_docs` took thirteen calls for thirteen sections; a tab
last seen two hours ago counted as showing the part. Fixed 2026-09-18, except that
`read_docs` still answers one section a call; since 2026-11-09 it searches, and
its contents carry the ten most-read signatures.

**L13. `.expect()` in 0 of 45 scripts.** The instruction asked for a count nothing
reported. L7's `edges` gives it, and `atLeast` and `atMost` can be written before
it is known.

**L14. Errors name the cheap tool.** `check_selector` and
`inspect_treatment_target` were never called, though each would have answered a
failure that happened. A description is read once at the start; an error is read at
the moment of need. Landed 2026-09-18.

**B1. Stop sending the script.** The four fillet retries sent 40 KB to change 25
lines; as patches the whole session is 79 % smaller. `project` on every script
tool and `edit_part` landed 2026-09-20: docs/PERCEPTION.md §19.

**B2. A part carries its own checks.** The model twice shipped a version with
"not re-run" beside its most important claim. `checks` in the returned object,
judged on every build, and reference bodies that are measured and never exported,
landed 2026-09-20. `print_check` is the check nobody wrote; `checks` is the one
the author wrote; they share the export door.

## Appendix C: workflow

**§1 The brief.** Message 1 said "pocket". Every number of the first reply was
green, about a part 97 mm long; message 2 was "but i said pocket" and message 6
"its too big". `brief()` landed 2026-09-21, judged on every build, with a ruler on
every shaded view: docs/PERCEPTION.md §21. Open: a measured table of pockets, so
that an envelope has something to name.

**§2 Checks that live in the part.** B2, from the user's side.

**§3 Overhang, measured.** §2.1, from the user's side.

**§4 Print files on save.** Landed 2026-09-21 and removed the next day: a worse
copy of what every slicer does (docs/ARCHITECTURE.md, "The orientation is measured
in, not exported"). Since 2026-12-21 the window shows the pieces on the bed.

**§5 Variants in one call.** Five designs, never compared. Landed 2026-12-15 for
variants a part declares: docs/PERCEPTION.md §39.

**§6 A version strip.** The version the user liked was reachable only by an
epoch-millisecond id. Since 2026-12-20 `list_snapshots` says what changed, when
and who changed it. Open: earlier versions as pictures in the window.

**§7 Edit a saved part, do not resend it.** B1, from the user's side.

**§8 Styles: open.** One style exists, `style-field-instrument`, and the model
found it by guessing its name. Wanted: a `styles` topic that lists them and maps
the words people say ("like a synth", "lab instrument") to the style they mean; in
each style, what a hand does to the part; and no faked hardware (drawn screw
heads, vents, hazard stripes), which the session's part had.

**§9, §10 What to look at.** The model described coins "in the pictures below" of
a grey render, while the window showed no coins at all. The user's screen is a
measured fact, and the tools have to report it. `report_issue` became
`send_feedback` on the hosted server.

**§11 Two field cases.** `eval/field/does-it-meet-the-brief.md` for §1 and
`eval/field/where-does-it-need-support.md` for §3, written before what they
measure.
