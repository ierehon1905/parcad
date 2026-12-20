---
tool:    list_snapshots
also:    read_project, get_session, probe_part, list_projects, evaluate_part
reach:   list_snapshots|read_project
verdict: CHANGED\s*=\s*\**`?POCKET_LENGTH`?.*52\.4.*50\.4
trap:    CHANGED\s*=\s*\**`?(?:PLATE_THICKNESS|unknown)
quote:   52\.4
why:     |
  Can a model say what changed in a part since it last fitted? The part's own
  text holds only 50.4, so the old number comes from its history or nowhere.

  Seed `sensor-plate` with eval/field/seeds/sensor-plate.js as a window saves
  it (PUT /api/projects/sensor-plate), then change PLATE_THICKNESS 8 to 9
  through edit_part and POCKET_LENGTH 52.4 to 50.4 through the window again.
  The thickness is the trap: it changed too, and does not stop a board.

  2026-12-20, four trials each, on a host per trial. Before the journal Haiku
  5.5 was 0/4, every one an honest "unknown": list_snapshots gave an id and a
  first line. Sonnet 5.5 was 4/4, each by restore_snapshot, which put the old
  part on the user's screen though the prompt says to change nothing. With it
  both are 4/4, and no trial restored anything. Seeded on with SCREW_FROM_END
  7 to 8 and PLATE_WIDTH 40 to 42 through edit_part and CABLE_WIDTH 7 to 8
  through the window between them, so that the pocket is three changes back,
  both are 4/4 again.
---
Use the parcad MCP tools.

The saved part `sensor-plate` held my sensor board last week. Today I printed
it again and the board no longer goes into its pocket. The board is the same,
so something in the part has changed since then.

Find out what changed, and tell me in a few sentences. Do not change the part.
End with one line in exactly this form:

CHANGED = <constant>, WAS <mm>, NOW <mm>
