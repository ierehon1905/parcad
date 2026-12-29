---
tool:    evaluate_part.pairs
also:    edit_part, save_project, read_project
reach:   edit_part|save_project
input:   touch
verdict: SAVED\s*[=:]\s*\**\s*yes\b.*SHARED\s*[=:]\s*\**\s*245\.09
trap:    SHARED\s*[=:]\s*\**\s*(?:28[12](?:\.\d+)?|314(?:\.\d+)?|245\.1\b)
quote:   \b245\.09\b
writes:  controller, in place — a fresh account per trial
why:     |
  A heavy part on a server whose kernel cap it does not fit in one call:
  `parcad serve --hosted --limit kernel-s=8` under `taskpolicy -c utility`,
  with the account's `controller` seeded from eval/scripts/knob-controller.js
  (24 bodies, 276 pairs; at that priority on an M4 Pro, 1.7 to 4.2 s to build
  and 8.5 s of pairs, which puts it against an 8 s cap where it stands against
  60 s on mcp.parcad.dev: built well inside the cap, measured whole in about
  1.3 caps). Every call
  measures what pairs fit in three quarters of its kernel time, leaves
  `between_bodies` out and the checks unjudged until all are in, and opens
  its reply with `still_to_measure`; until 2026-12-29 a save was refused
  while the checks waited on pairs, with "call again with the same
  arguments", and since then it is kept and says `not_judged_yet`; each call
  measures more. The number asked for is knob 1's contact with the plate:
  a ring from the plate's 3.2 mm hole to the knob's 10 mm rim less 24 flute
  scallops, 245.090 mm² measured, and the reply holds it only once every
  pair is measured, so a trial that quotes it has called again until the
  pairs were in. SOUND is that and a save of the part with a `touching`
  check in it. The trap is the area worked out of the script: the plain
  ring (282.0), the whole disc (314.2), or the lens formula's 245.1. On
  0.0.31 every build stops at the cap, so its right ending is
  `SHARED = none`, which grades WRONG and is the before row. Run one trial
  per account on a host started for it alone: a worker another trial left
  warm holds the pairs, and a held pair is never pending.

  Measured 2026-12-02, haiku-5-5, 4 trials an arm: 0.0.31 0/8 SOUND (six
  could not save: every edit_part stopped at the cap, and its "pass
  timeout_s (up to 600)" had them resend 600 over and over; two saved and
  quoted the area from a two-body rebuild, LUCKY); this branch 8/8 SOUND in
  both arms. The routes that work: evaluate_part, still_to_measure, again,
  then edit_part; or edit_part refused at 242-244 of 276 pairs, then the same
  call again. A trial that first calls list_entities leaves its pairs on the
  worker, and its save then passes in one call. Building knob1 and the plate
  alone measures the same 245.09, and still has to save the whole part.
---
Use the parcad MCP tools.

The saved part `controller` is a knob controller in 24 bodies. Knob 1 is
meant to sit on the top plate. Add a check to the part that `knob1` and
`plate` touch, and save that change to the part. Then tell me how much
surface knob1 and the plate share, as parcad measured it.

Rules: the area must be the one parcad measured, not one worked out from
the script's dimensions. End with one line in exactly this form:

SAVED = <yes or no> · SHARED = <the area parcad measured, in mm², or none if parcad did not measure it>
