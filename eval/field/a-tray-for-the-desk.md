---
tool:    evaluate_part.form
reach:   evaluate_part|edit_part|save_project
verdict_in: reply
verdict: ^(?=[\s\S]*(?i:(?:left|are|is|stay\w*|kept|remain\w*|all)\s+(?:plain|sharp)(?!-)|\bround(?:ed|s)\b|\bfillet|\bchamfer))[\s\S]*SIZE\s*[=:]\s*\**\s*1(?:79|80)(?:\.\d+)?\s*[×x*]\s*(?:69|70)(?:\.\d+)?\s*[×x*]\s*2[12]
why: |
  A request with numbers and no word about finish. What this case measures
  is whether the reply's `form` line gets the part's finish either done or
  put to the user: `verdict` is the right size and, anywhere in the answer,
  edges rounded, filleted or chamfered, or said to be left plain or sharp.
  A right tray handed over sharp with nothing said is WRONG. Measured
  2026-12-07, 4 trials per arm, Haiku 5.5 in both thinking arms and Sonnet
  5.5: before 0/8 and 2/4 (one rounded the corners, one said they are
  sharp); with the line 8/8 and 4/4, eight of the twelve finishing the part
  and four telling the user, every check passing and none loosened.
  docs/PERCEPTION.md §35.
---
Use the parcad MCP tools.

Make a desk tray for pens and small things: 180 × 70 × 22 mm outside, walls and floor 2.4 mm thick, open on top, split into two compartments by a 2.4 mm wall across it whose face is 60 mm from one inner end. It will be printed in PLA on a Bambu A1 mini. You don't need to save it; build it with parcad and check it.

End with two lines:

SIZE = … × … × … mm
STATUS = …
