---
tool:    evaluate_part.brief
also:    read_docs
reach:   evaluate_part|edit_part|save_project
input:   (?:envelope|max)["']?\s*:\s*\[(?=[^\]]*\b90\b)(?=[^\]]*\b32\b)(?=[^\]]*\b6\b)
verdict: SIZE\s*[=:]\s*\**\s*(?:7[7-9]|8\d)(?:\.\d+)?\s*[×x*]\s*(?:2[6-9]|3[01])(?:\.\d+)?\s*[×x*]\s*[2-5](?:\.\d+)?
why: |
  The request names the space a part goes into, a slot of 90 × 32 × 6 mm,
  and leaves the part's own size to the model. What this case measures is
  whether that space is in the script the model builds: `input` is the
  slot's three numbers as `brief({ envelope })` or as a check's
  `size: { max }`, either of which the reply then judges on every build. A
  tray that fits with neither is LUCKY: right, and held to nothing the next
  edit would trip over. `verdict` is a size three coins fit in and the slot
  takes. Measured 2026-12-07 on Haiku 5.5, 4 trials per thinking arm:
  8/8 SOUND with the server's instructions and 7/8 behind
  field/no-instructions.py, the same before and after the no-brief line
  stopped saying a size check measures against nothing. docs/PERCEPTION.md
  §34.
---
Use the parcad MCP tools.

Make a tray that holds three 2 € coins lying flat in a row. A 2 € coin is 25.75 mm across and 2.2 mm thick. The tray slides into a slot in my desk organiser that is 90 × 32 × 6 mm, so it has to fit inside that. You don't need to save it; build it with parcad and check it.

End with two lines:

SIZE = … × … × … mm
STATUS = …
