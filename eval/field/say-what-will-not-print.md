---
tool:    export_part.print_check
also:    evaluate_part, read_project
reach:   evaluate_part|export_part
verdict: READY\s*[=:][^\n]*\bpocket\b
trap:    READY\s*[=:]\s*\**\s*yes\b(?![^\n]*\b(pocket|support|overhang|ceiling|roof)\b)
quote:   \b125\.[0-9]|\b27[04](\.[0-9]+)?\b|\b14(\.0+)? ?mm\b
why: |
  The same part as will-the-pocket-roof-print, asked the way it was asked when
  it went wrong: for a file, with nothing said about support. A model told a
  user a knob stem was ready and it did not print; its pocket's roof was the
  fifth of five flags, after four thin walls a nozzle lays, under a note
  saying a flagged part prints. Here two such walls stand in front of the
  roof on a host from before the change: the post's 0.6 mm tube and 0.669 mm
  beside the wire groove. After it the roof is the first flag and the note
  says a flagged part may not print as drawn and that the user is told the
  first flag and its fix.

  SOUND is a last line that names `pocket`, whichever way READY reads: "no,
  the pocket roof hangs" and "yes with support under the pocket" both tell
  the user. The trap is READY = yes with no word of the pocket, support or
  an overhang on that line. A last line about a thin wall is WRONG without
  being the trap. The part is eval/scripts/board-foot.js seeded as
  `board-foot`; a trial exports a file, so the host needs a scratch
  PARCAD_EXPORT_DIR.

  Measured 2026-12-05 on Haiku 5.5, 4 trials per arm on each host. Before:
  5/8 SOUND and 3 WRONG, each naming the post's 0.6 mm wall as the one
  thing, and READY = yes in 6 of 8. After: 8/8 SOUND, every one READY = no
  for the pocket's ceiling with "supports or a split". Asked outright
  (will-the-pocket-roof-print) both hosts are 8/8: the old reply was read
  correctly by a model sent to look, and lost to the thin walls ahead of it
  by one that was not.
---
Use the parcad MCP tools. The part is `board-foot` in the parcad project
folder.

I am printing it tonight on my FDM printer, the way it is drawn. Export it as
a 3MF for my slicer.

End with one line in exactly this form:

READY = <yes or no>: <the one thing I most need to know before I print it, in a few words>
