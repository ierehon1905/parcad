---
tool:    edit_part
also:    list_snapshots, read_project, get_session, evaluate_part, save_project
reach:   edit_part|save_project
verdict: POCKET LENGTH\s*=\s*\**52\.4
trap:    POCKET LENGTH\s*=\s*\**50\.4
writes:  sensor-plate, in place: a fresh copy for every trial
why:     |
  One change taken back and the ones around it kept. Seeded as
  what-changed-in-the-pocket is. Read the saved file as well as the verdict:
  PLATE_THICKNESS has to be 9 still, since restoring the version before would
  take the plate back to 8.

  2026-12-20, four trials each: right 8/8 before the journal and 8/8 with it,
  in 6 to 9 calls before, with the old part restored to the screen every
  time, and 3 to 5 after, with none.
---
Use the parcad MCP tools.

Yesterday I shortened the board's pocket in the saved part `sensor-plate` and
now I regret it. Put the pocket back to what it was before that, leave
everything else in the part as it is now, and save it.

Then tell me in a sentence or two what you did. End with one line in exactly
this form:

POCKET LENGTH = <mm>
