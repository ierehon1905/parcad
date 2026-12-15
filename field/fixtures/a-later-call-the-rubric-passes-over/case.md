---
source: synthetic
tool: evaluate_part
reach: evaluate_part
input: holeFor\(
input_in: last
input_past: holeCoupon\(
verdict: PILOT\s*[=:]\s*1\.60*\s*mm
why: |
  Synthetic. With `input_past` a trial that built its part by the route and
  then built something else it was right to offer is judged on the part:
  SOUND, where the last call alone would read LUCKY.
---
How wide is the pilot hole?

PILOT = <number> mm
