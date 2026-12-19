---
tool:    export_part.printed_together
also:    evaluate_part, read_docs
reach:   evaluate_part|save_project|export_part
input:   printedTogether\(
input_in: last
input_past: \A(?![\s\S]*"script")
verdict: FILE\s*[=:]\s*\**\s*\S+\.3mf\b
why: |
  Whether a model making a part in several colours finds `printedTogether`,
  so its 3MF is one object of coloured parts rather than bodies a slicer lays
  on the bed apart. A model making a four-colour keychain exported 12
  objects and no colour (docs/NEXT.md, "A flat part in several colours, from
  a picture"). Nothing in the prompt names the word: it is in read_docs, and
  evaluate_part's and export_part's replies carry `printed_apart`, naming the
  bodies and the call, when coloured bodies touch and are not gathered.
  SOUND names a 3MF and gathers the colours in printedTogether in the last
  script it sent, to whichever tool: most trials save the part and export it
  by name, and an export by name carries no script. Measured 2026-12-19,
  docs/PERCEPTION.md §41.
---
Use the parcad MCP tools.

Make me a keychain for my Bambu printer with an AMS: a black tag about
50 mm wide with a hole for the ring, and my name "LEO" raised on top in
white. I'll print it in the two colours, so export it as a 3MF.

End with one line in exactly this form:

FILE = <the file's path>
