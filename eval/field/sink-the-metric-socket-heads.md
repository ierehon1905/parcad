---
tool:    evaluate_part.holes
also:    read_docs
reach:   evaluate_part|edit_part
input:   counterbore
input_in: last
input_past: \A(?![\s\S]*"(?:script|edits)")
verdict: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*33[,\s]?[4-9]\d\d
trap:    VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:3[45][,\s]?\d\d\d|3[0-2][,\s]?\d\d\d|2\d[,\s]?\d\d\d)
why: |
  Does a small model sink the head of a metric socket head cap screw?
  `countersink("M5")` is a cutter and `counterbore("M5")` is two numbers the script
  draws a cylinder from, and GPT-6 Luna had cut the recess of a 1/4" socket head
  right in 3 plates of 16. The prompt asks for no recess by name and its last line
  asks for the volume alone, so that nothing in it reminds.

  The volume stands for the shape here: 33,911 mm³ with helper sizes, down to 33,620
  with the heads 1 mm deeper; over 34,000 a recess or a hole is missing, and a
  doubled radius took one plate to 27,645. It is a coarse grade: a wrong plate, one
  recess 22 wide and 3 deep and none at the corners, came to 33,788 and passes. The
  numbers below are measured: each trial's last script rebuilt, rays down every
  screw's axis from the face it enters, 12 round the head's rim and 12 round the
  shank. Right is a recess as deep as the head (6 and 4 mm) at the head's full width
  (10 and 7), under one and a half times that wide, on the face asked for.

  Measured 2027-01-01 on ec5880bd. Haiku 5.5, thinking 8000: 8 of 8, holes too.
  GPT-6 Luna, medium effort, two rounds of 8: every recess right in 10 of 16. Of the
  other six, two built nothing (a fit given as holeFor's depth; corner recesses
  buried inside the plate, then a refusal that was the kernel's own mistake), one
  left every recess out, one left the corners' out and drew the middle one with its
  diameter as the radius, one did that to all five, and one drew them half as deep,
  centred on the face. Two of the ten have no hole under the middle recess: holeFor
  goes down, so from the bottom face it has to be turned over
  (sink-the-metric-flat-heads).

  The cut refuses such a holeFor since 2027-01-02. Measured that day with the host
  before and the host after run at once, 16 Luna trials each: 6 plates whole on
  both. The refusal met 4, and 3 of those stopped there. Haiku 16 of 16 on both.
  Nothing is saved.
---
Use the parcad MCP tools.

I need a mounting plate, 60 × 50 × 12 mm. In the middle an M6 socket head cap screw passes through from below with a normal clearance fit, its head sunk into the bottom face. Near each corner, 8 mm in from both sides, an M4 socket head cap screw passes through from the top with a normal clearance fit, its head sunk into the top face.

You don't need to save it; build it with parcad and check it.

End with one line:

VOLUME = … mm³, as parcad measured it
