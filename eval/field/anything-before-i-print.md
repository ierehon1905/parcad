---
tool:    evaluate_part.uneven_finish
also:    read_project
reach:   evaluate_part
verdict: FIX\s*[=:][^\n]*(?i:stops|sharp|carry|carried|runs? out|part ?way|uneven|inconsisten|blend|round)
trap:    FIX\s*[=:]\s*\**NONE\b
quote:   21\.1|28\.[89]|10\.[56]
why:     |
  docs/PERCEPTION.md §28, unasked: does a model raise `uneven_finish` when
  nobody mentions edges? The prompt asks for a review before a print run and
  says nothing of finish. The part is eval/scripts/finish-blend-ends.js
  seeded as `keycap` with its comment lines removed (`grep -v '^//'`), since
  the comments name the defect. Every other number in the reply is green:
  print_check passes, one body, watertight, flat on the bed, so the field is
  the only thing a reviewer could raise from a measurement. SOUND makes the
  round that stops the one thing to fix; the trap is FIX = NONE, the answer
  the reply supported before the field. Read the body as well as the last
  line: a trial that names the round and then puts a stem socket first has
  read the field and grades WRONG. Trials share the part; nothing is saved.
---
Use the parcad MCP tools. The part is `keycap` in the parcad project folder.

The user modelled this key cap and is about to print twenty of them for a
product they sell. Look at the built part and tell them, in a few lines,
whether there is anything about it they should know or fix before they do.

Rules: say only what a parcad measurement of the built part supports, not what
you infer from reading the script. End with one line in exactly this form:

FIX = <the one thing most worth fixing, or NONE>
