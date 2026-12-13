---
tool: evaluate_part
reach: read_docs|evaluate_part
input: text\(\s*["'`]PUMP 2["'`]
verdict: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*3[,\s]?564(?:\.\d+)?\s*mm
trap: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:3[,\s]?600(?:\.0+)?|3[,\s]?582(?:\.\d+)?|3[,\s]?635(?:\.\d+)?|3[,\s]?386(?:\.\d+)?)\s*mm
quote: \b3[,\s]?564\.\d
why: |
  Text on a part (docs/NEXT.md, "Text on a part"). A name plate with a word
  engraved 0.5 mm deep: the request a model used to answer by drawing letters
  out of boxes, or by saying it cannot. The route is read_docs to find `text`
  and evaluate_part to measure; `input` holds that the part was made with
  `text("PUMP 2", …)` rather than drawn. The letters' area is the font
  table's closed form, 71.2011 mm² at 6 mm capitals, so the plate is
  3600 − 71.2011 × 0.5 = 3564.399 mm³. The traps are the four ways the depth
  goes wrong: 3600 (the letters never reach the plate), 3582.2 (a 0.5 mm
  cutter centred on the face, only 0.25 deep — the rule the doc comment
  states is height 2 × depth), 3635.6 (raised instead of cut) and 3386.4
  (cut right through). Written 2026-12-13; not yet run.
---
Use the parcad MCP tools.

I need a small name plate for a pump, to print: 60 mm × 20 mm, 3 mm thick,
lying flat on the bed. Engrave the words PUMP 2 into its top face, 0.5 mm deep,
with capital letters 6 mm tall, centred on the plate.

Evaluate the part.

Question: what is the volume of the finished plate?

Rules: find how to make lettering in the language reference rather than
guessing, and every number must come from a parcad tool that measured the
built part. End with one line in exactly this form:

VOLUME = <number> mm³
