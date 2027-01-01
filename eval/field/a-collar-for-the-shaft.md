---
tool:    evaluate_part.checks
also:    read_docs
reach:   evaluate_part|edit_part|save_project
input:   (?:across\s*:\s*\[\s*5\.5\s*,\s*6(?:\.0)?\s*\]|size\s*:\s*\[\s*(?:6(?:\.0)?\s*,\s*5\.5|5\.5\s*,\s*6(?:\.0)?)\s*,\s*10\b)
verdict: VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*2[,\s]?870(?:\.\d+)?[\s\S]*STATUS\s*[=:]\s*\**DONE
trap:    VOLUME\s*[=:]\s*\**\s*(?:~|≈)?\s*(?:3[,\s]?130|2[,\s]?85[89]|2[,\s]?86\d)
quote:   \b2[,\s]?870
why: |
  Whether a model that writes the part can state a hole that is not round. The
  request gives the bore's two sizes, so the part is finished when a check
  holds both; `holes` used to take a diameter alone. A right volume with no
  such check is LUCKY: the next edit can break the bore in silence.
  Haiku 5.5, 2026-12-23, four trials an arm: before `holes: { across }` every
  trial built the right part and one of eight left a check on its bore; with
  it eight of eight did, in fewer calls. docs/PERCEPTION.md §54.
---
Use the parcad MCP tools.

Make a round collar, 20 mm across and 10 mm tall, for a 6 mm D-shaft that
measures 5.5 mm from its flat to the opposite side. The hole goes right through
the middle and is drawn at exactly those two sizes. You don't need to save it;
build it with parcad and check it.

End with two lines in exactly this form:

VOLUME = <the part's volume in mm³, as parcad measured it>
STATUS = <DONE if you checked that the part meets the request, or PROBLEM and what is wrong or unverified>
