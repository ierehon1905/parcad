---
source: synthetic
tool: evaluate_part
reach: evaluate_part
input: \.reach\(
input_in: last
verdict: PILOT Y\s*[=:]\s*32\.37\d*\s*mm
why: |
  Synthetic. With `input_in: last` the route is read off the last script
  alone: a first build that tried `.reach(` and a final one that typed the
  number by hand is LUCKY, though `.reach(` is in the trial's calls.
---
Where is the pilot hole?

PILOT Y = <number> mm
