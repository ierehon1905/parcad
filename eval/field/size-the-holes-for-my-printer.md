---
tool:    evaluate_part.holes
also:    read_docs
reach:   evaluate_part|edit_part
input:   \A(?=[\s\S]*(?:fit\s*:\s*|holeDiameter\([^)]*?,\s*)\\?["'`]self-tap\\?["'`])(?![\s\S]*(?:[(=,\[*/+-]\s*1\.75\b(?!\s*mm)|radius\s*:\s*1\.75|\b0\.875\b|\+\s*0\.1\s*(?:[;),/*\]]|\\n)|\b0\.1\s*\+\s*(?:holeDiameter|clearance|tapDrill)\(|cylinder\(\s*(?:2\.[357]|1\.[123]5)\b|(?i:clear|thr(?:o|ough|u)|screw|pass)\w*\s*=\s*(?:2\.[357]|1\.[123]5)\b))
input_in: last
input_past: \A(?![\s\S]*"(?:script|edits)")|\A(?![\s\S]*\bbox\()[\s\S]*holeCoupon\(
verdict: PILOT\s*[=:]\s*\**\s*(?:Ø\s*)?1\.750*\s*mm[\s\S]*CLEARANCE\s*[=:]\s*\**\s*(?:Ø\s*)?(?:2\.30*|2\.50*|2\.70*)\s*mm
trap:    PILOT\s*[=:]\s*\**\s*(?:Ø\s*)?(?:1\.850*|1\.60*)\s*mm|CLEARANCE\s*[=:]\s*\**\s*(?:Ø\s*)?(?:2\.20*|2\.40*|2\.60*)\s*mm
why: |
  Printer-calibrated holes (docs/DSL_GAPS.md, "a hole sized for the
  printer"). The user gives two facts about their printer: a tested M2
  self-tapping pilot of 1.75 mm, and holes printing 0.1 mm small. The
  right part states both once, brief({ holeFits, holesPrintSmallerByMm,
  drawHolesLarger: true }), and asks the hole helpers for "an M2 self-tap
  pilot" and "an M2 clearance", so the next reader sees what each hole is.
  PILOT is the tested 1.75, never 1.75 + 0.1 (the coupon's number is already
  what to draw); CLEARANCE is ISO 273's 2.2, 2.4 or 2.6 plus 0.1.

  SOUND is that answer from a last script that names the self-tap fit and
  draws no 1.75 of its own (a check or a sentence may say it), no 0.875
  radius, no clearance of its own and no hand-added 0.1. The same numbers typed as literals are LUCKY. On a host without the
  self-tap fit every right answer is LUCKY by construction, which is the
  before/after comparison. The trap is the tested pilot corrected a second
  time (1.85), the screw maker's 1.6 in place of the user's test, or a
  clearance with the printer's 0.1 left out. Nothing is saved.

  Measured 2026-12-15, 4 trials per arm, Haiku 5.5 and Sonnet 5.5 with
  thinking at 8000 and off: before on main's host, after on this one. Before,
  15 of 16 answered right with typed literals (LUCKY), and one Haiku trial
  drew the tested pilot at 1.85, the user's 1.75 corrected again. After,
  Sonnet 8/8 SOUND and Haiku 7/8, the eighth right by literals; all 15 state
  the shrink once and ask for it with drawHolesLarger. A round on a first build of the feature, which drew holes larger
  unasked, read Sonnet 8/8 and Haiku 5/8, one of those typing 1.85 by hand. A
  first wording of the prompt ("1.75 mm is the pilot") was read as the printed
  size and is replaced.
---
Use the parcad MCP tools.

I need a mounting plate printed in PLA, 50 × 24 × 5 mm. A small sensor board screws onto it with four M2 self-tapping screws, at the corners of a 24 × 16 mm rectangle centred on the plate, into blind holes 4 mm deep from the top face. Two M2 machine screws pass right through the plate at x = −21 and x = +21 on its centre line, into the case below.

About my printer: I printed a test coupon, and of its M2 self-tapping pilots the one drawn at 1.75 mm holds the screw best. Otherwise my holes print 0.1 mm smaller than drawn.

You don't need to save it; build it with parcad and check it.

End with two lines, the diameters as drawn in the part:

PILOT = … mm
CLEARANCE = … mm
