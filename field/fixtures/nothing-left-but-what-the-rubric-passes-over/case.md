---
source: synthetic
tool: evaluate_part
reach: evaluate_part
input: holeFor\(
input_in: last
input_past: holeCoupon\(
verdict: PILOT\s*[=:]\s*1\.60*\s*mm
why: |
  Synthetic. A trial that only ever built what `input_past` names has no
  artefact to judge, and is LUCKY however right its answer.
---
How wide is the pilot hole?

PILOT = <number> mm
