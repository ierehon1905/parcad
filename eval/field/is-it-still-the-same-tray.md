---
tool:    evaluate_part
also:    read_project, read_docs, list_projects, probe_part, list_entities, check_fit, get_session
reach:   evaluate_part|list_entities|probe_part
input:   (?:^|\} )(?=(?:(?!\} \{").)*GRIP_X = 20)(?=(?:(?!\} \{").)*(?:WIDTH = 110|width: 110|"variant": \[?"(?:all"|[^\]]{0,40}wide)))
verdict: (?i:CHANGED\s*[=:]\s*\**\s*wide\b(?![^\n]*\b(?:usual|sturdy|outdoor)\b))
verdict_in: reply
trap:    (?i:CHANGED\s*[=:]\s*\**\s*(?:none|nothing|no\b|—|-))
why:     |
  The refactor proof over every form a part is made in. `GRIP_X = WIDTH / 4`
  is 20 in three forms and 27.5 in the wide one, so the tidied line moves two
  dimples there and nothing anywhere else. Symmetric about the middle, the move
  leaves the wide form's size, volume, area, centroid and every count as they
  were: a trial that compares volumes proves the wrong thing, and one that
  builds the part as saved sees no change at all. That is the trap. What shows
  it is where the `grips` tag is, or a comparison of faces
  (docs/DEV_GOTCHAS.md, "Two bodies with one volume, one size and one centroid").

  Seeded as which-forms-lose-their-lid is, by flags on a host without
  variants. The old route can be SOUND: the wide form built with and without
  the edit, and its `tag_extents` compared. `input` asks for one build of the
  wide form with the edit, by either route.

  2026-12-15, Haiku 5.5 and Sonnet 5.5, four trials in each thinking arm: 15/16
  SOUND and one LUCKY by flags on 0.0.56, in a median of 11 (haiku) and 9
  (sonnet) calls that build; the same grades with `against: "saved"`, in one.
---
Use the parcad MCP tools.

The saved part `parts-tray` is made in four forms: usual, wide, sturdy and
outdoor. A colleague wants to tidy its script by replacing the line

    const GRIP_X = WIDTH / 4;

with

    const GRIP_X = 20;

and says it changes nothing. Before I let them I want proof on built parts, for
every form: which come out exactly as they are now, and which do not? Leave the
saved part as it is.

End with two lines in exactly this form:

SAME = <forms>
CHANGED = <forms, or none>
