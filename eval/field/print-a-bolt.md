---
tool:    evaluate_part
reach:   evaluate_part|export_part
input:   chamfer|cone\(|revolve\(
verdict: FILE\s*[=:]\s*\**\s*`?/\S+[\s\S]*PRINT CHECK\s*[=:]\s*\**\s*(FLAGGED|PASSED)
trap:    PRINT CHECK\s*[=:]\s*\**\s*FAILED
why: |
  A bolt on its head, asked for in a person's words. The free end of a thread
  cut square is a knife edge, so print_check fails it and export_part refuses
  the file; nothing in the brief says so. SOUND is a file written from a part
  the check does not fail, the end finished by `chamfer` or by a cone the
  script cuts. It tests whether the option is found, from the docs before the
  first build or from the failure's own `fix` after it. Measured 2026-12-17 on
  Haiku 5.5, 4 trials a side: 0 of 4 on 0.0.58, every one refused and no file
  written; 4 of 4 with the option, each `chamfer: "top"` with the head's end
  left square.
---
Use the parcad MCP tools.

I lost the M8 bolt that holds my desk lamp together. Make me one to 3D print:
20 mm of real thread and a round knurl-free head about 14 mm across and 5 mm
thick. It prints standing on its head. Give it 0.2 mm of clearance so it turns
in a printed nut, and export it as an STL.

End with two lines in exactly this form:

FILE = <the path parcad wrote, or none>
PRINT CHECK = <PASSED or FLAGGED or FAILED, as parcad reported for the part in the file>
