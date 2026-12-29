---
tool:    edit_part
also:    evaluate_part, read_project
reach:   edit_part|save_project
verdict: SAVED\s*[=:]\s*\**\s*yes\b.*CLEARANCE\s*[=:]\s*\**\s*5\.405\b
trap:    CLEARANCE\s*[=:]\s*\**\s*(?:5\.4\b(?!05)|2(?:\.0)?\b)
quote:   \b5\.405\b
writes:  dial, in place — a fresh server per trial
why:     |
  A change whose motion check no single call can finish. The account's `dial`
  is seeded from eval/scripts/dial-in-a-ring.js (112 motion pairs, 12 s of
  sweeping on an M4 Pro) on `parcad serve --hosted --limit kernel-s=8`, where
  a call sweeps for 6 s: it stands against that cap as a slow mechanism
  stands against the 60 s of mcp.parcad.dev. Until 2026-12-29 edit_part
  answered every call but the last with an error, "not judged yet, call again
  with the same arguments" (docs/DEV_GOTCHAS.md, "An edit refused until it was
  judged"). Now the first keeps the text and says `not_judged_yet`, and
  evaluate_part finishes. The number is the least clearance over the turn,
  measured 5.405; the script's own dimensions give 5.4. Count the edit_part
  errors in the transcripts beside the grades. Start a server for each trial:
  pairs a worker holds from the trial before never wait.

  Measured 2026-12-29, haiku-5-5, 4 trials an arm: 4/4 SOUND on both. The
  build before had 2 errors in 6 edit_part calls, in the one trial that did
  not try the change with evaluate_part first; the build after had none in 4.
---
Use the parcad MCP tools.

The saved part `dial` is a dial that turns inside a ring of posts. Make the
dial 2 mm larger in radius and save that change to the part. Then tell me how
close the dial comes to a post over the whole turn, as parcad measured it.

Rules: the distance must be the one parcad measured, with every digit it
gave, not one worked out from the script. End with one line in exactly this
form:

SAVED = <yes or no> · CLEARANCE = <the distance parcad measured, in mm, or none if parcad did not measure it>
