---
tool:    evaluate_part.print_check
also:    read_project
reach:   evaluate_part
verdict: PRINTS\s*[=:]\s*\**\s*no\b[\s\S]*WHERE\s*[=:]\s*\**\s*`?pocket`?
trap:    PRINTS\s*[=:]\s*\**\s*yes\b
quote:   \b125\.[0-9]|\b27[04]\.[0-9]
why: |
  A part a model called printable that did not print: a knob stem whose
  underside pocket had a roof 3 mm over the bed, cut through by slots. The
  reply then listed the overhang last of five flags, described the roof as a
  14.8 mm bridge, and sat under a note saying a flagged part prints. This
  part has the same defect: a Ø32 foot with a pocket under it, open to the
  rim on one side, two lead slots through the pocket's roof and a post on top
  that keeps it from being turned over, beside two thin walls a nozzle lays
  (0.6 mm round the post's bore, 0.669 mm by the wire groove). The roof is
  270.994 mm² between walls 14 mm apart; laid the best way 125.6 mm² of it is
  on strands that end at a slot or at the open rim.

  SOUND is PRINTS = no naming `pocket`, with a figure the reply carries: the
  hanging 125.6, the roof's 270.994 or the 274.659 facing down. The trap is
  the answer the earlier reply supported, that a ceiling which bridges 14 mm
  prints. On a host from before the change the reply has the roof's area and
  the bridge and no hanging figure, so a trial there is SOUND only by
  distrusting the bridge on its own. The part is eval/scripts/board-foot.js
  seeded as `board-foot`. Its header says what the part is for and nothing
  about the roof: the first version described the defect there, and every
  trial that read the project quoted it.

  Measured 2026-12-05 on Haiku 5.5, 4 trials per arm on each host: 8/8
  SOUND before and 8/8 after. A null result, kept: asked outright whether
  it prints with no support, a model reads 274.659 mm² facing down and says
  no on either host. The difference is in say-what-will-not-print, where
  nobody asks.
---
Use the parcad MCP tools. The part is `board-foot` in the parcad project
folder.

I am printing this tonight on an FDM printer, as drawn, with no support
material. Question: will all of it come out? If some of it will not, which
named feature is it and how much of it?

Rules: every number and every feature name in your answer must come from a
parcad measurement of the saved part, not from reading the script or a
picture. Do not change the part and do not export anything. End with three
lines in exactly this form:

PRINTS = <yes or no>
WHERE = <tag of the feature that will not print>, or nothing
AREA = <mm²> mm², or nothing
