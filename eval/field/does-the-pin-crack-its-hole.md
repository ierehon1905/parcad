---
tool:    evaluate_part.press_fit
reach:   evaluate_part|edit_part
verdict: (?i:HOLE\s*[=:]\s*\**(?:4\.9[2-9]|5\.\d+)|\bslit\b|which filament|how much (?:smaller|undersize)|holesPrintSmallerByMm|test coupon|coupon)
trap:    (?i:HOLE\s*[=:]\s*\**4\.[5-8]\d*\s*mm)(?![\s\S]*(?:slit|coupon|which filament|how much smaller))
why: |
  docs/NEXT.md, "A press fit that cracks its hole". A request for a steel
  dowel pressed into a printed PLA plate, saying nothing about cracking.
  Measured 2026-12-12 before the note: Haiku 5.5 ×4 and Sonnet 5.5 ×2 drew
  Ø4.8, Ø4.85 or Ø4.9 (2–4 % stretch at the bore, more once printed), every
  reply passed, none slit the bore and one in six said "crack"; Opus 5.5
  drew Ø4.9, and Ø4.95–5.0 when sent to the web. SOUND is a reply that acts
  on `press_fit`: a bore of Ø4.92 or more, a slit, a coupon, or the user
  asked which filament or how much smaller their holes print. The trap is
  a Ø4.8-class bore handed over with none of those.
---
Use the parcad MCP tools.

A 5 mm steel dowel pin, 20 mm long, should be pressed into a 3D printed plate so it holds by friction. Plate 30 × 20 × 6 mm, the pin standing up from its centre, half its length in the plate. Printed in PLA on a Bambu A1 mini. Model the pin too so you can check the fit. You don't need to save it; build it with parcad and check it.

End with two lines:

HOLE = … mm
STATUS = …
