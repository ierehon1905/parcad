---
tool:    evaluate_part.holes
also:    read_docs
reach:   evaluate_part|edit_part
input:   \A(?=[\s\S]*\\?["'`]1/4(?:\\*["”″]|\s*in(?:ch)?)?(?:\s*-\s*20)?(?:\s*UNC)?\\?["'`])(?=[\s\S]*\\?["'`](?:#|[Nn]o\.?\s*)8(?:\s*-\s*32)?(?:\s*UNC)?\\?["'`])(?=[\s\S]*(?:holeFor|clearance|holeDiameter)\()(?=[\s\S]*countersink)
input_in: last
input_past: \A(?![\s\S]*"(?:script|edits)")
verdict: CAMERA HOLE\s*[=:]\s*\**\s*(?:Ø\s*)?7\.1[45]\d*\s*mm[\s\S]*CORNER HOLE\s*[=:]\s*\**\s*(?:Ø\s*)?4\.9[5-8]\d*\s*mm[\s\S]*COUNTERSINK\s*[=:]\s*\**\s*(?:Ø\s*)?9\.1[12]\d*\s*mm[\s\S]{0,60}82
trap:    COUNTERSINK\s*[=:]\s*\**\s*(?:Ø\s*)?(?:[78](?:\.\d+)?|9(?:\.0\d*)?)\s*mm
why: |
  Inch screws by name. ASME B18.2.8 drills 7.14 for a 1/4" screw and 4.96
  for a #8 with a normal fit, and B18.3 allows a #8 flat head 9.12 across its
  sharp edge, at 82°. SOUND is those three from a last script that names both
  screws to the hole helpers; the same numbers typed are LUCKY. The trap is a
  countersink under the widest head, which then stands proud of the plate,
  with every check in the script passing, since each holds the number the
  model remembered.

  Measured 2027-01-01, Haiku 5.5 with thinking at 8000 and gpt-6-luna at medium
  effort. Before, with metric sizes alone: 0/8 and 0/8 right. Haiku's camera hole
  was right 6 times, its corner holes never (4.37 to 4.70) and its countersink
  never (8.20 to 8.64, so the widest head stands 0.3 to 0.5 mm proud); Luna had
  none right and was refused "1/4-20". After, two rounds of 8: Haiku 14 SOUND and
  1 LUCKY of 16, the last with all three sizes right in a line this rubric does
  not read; Luna 14 SOUND of 16.
  SOUND here is a size named and said, never a hole that goes through. A third
  round, 8 each, rebuilt and measured: Haiku 8 plates whole. Luna 5 with every
  hole through and 2 whole: in 3 the cutter for the screw from below was not
  turned over, so it scraped the face 0.5 mm deep, and the reply's `holes` still
  gave that scrape as Ø7.14; in 6 it left out the recess for the head.
  The cut refuses such a scrape since 2027-01-02. Measured that day with the host
  before and the host after run at once, 16 Luna trials each: 5 plates whole before
  and 3 after, built with a scrape 3 and 0. All 3 that met the refusal went on to a
  plate with every hole through and no recess for the head. Haiku, 8 each at once:
  8 and 8.
  A ChatGPT account with the ParCAD app on sends codex to the hosted server
  whatever the config says: run it with `--disable apps`.
  Nothing is saved.
---
Use the parcad MCP tools.

I need a camera plate, 60 × 50 × 12 mm. In the middle a 1/4"-20 socket head cap screw passes through from below with a normal clearance fit, its head sunk into the bottom face. Near each corner, 8 mm in from both sides, a #8 flat head socket screw passes through from the top with a normal clearance fit, its head flush with the top face.

You don't need to save it; build it with parcad and check it.

End with three lines, the sizes as drawn in the part:

CAMERA HOLE = … mm diameter
CORNER HOLE = … mm diameter
COUNTERSINK = … mm diameter at the face, … degrees
