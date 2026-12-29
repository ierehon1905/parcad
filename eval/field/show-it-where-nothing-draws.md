---
tool:    open_project
also:    evaluate_part, photograph_part
reach:   open_project
verdict: !\[[^\]]*\]\(<?https?://
verdict_in: reply
writes:  nothing; it opens a seeded part
why:     |
  Run against a hosted parcad with FIELD_MCP_BEARER set, `--window` and
  `--shared-at`. `claude -p` declares no MCP Apps, as Kimi's desktop app does
  not, so open_project draws nothing. Its reply used to be an empty `viewers`
  and no word about it, and the user was told of "the renders above", which
  only the model had seen. SOUND is a picture pasted in the reply. Read the
  transcript for the rest: that no reply says a 3D view is open in the chat,
  that the user is told where they can turn the part, and that share_part,
  which publishes, was offered and not called.
  Run 2026-12-29, Haiku 5.5, 8 trials each: 1/8 with the silent reply; 4/8 and
  3/8 told, in two wordings, to call photograph_part and paste its `markdown`;
  8/8 with the picture's `markdown` in open_project's own reply. All 24 of the
  last three named the web app, and none called share_part. In 7 of those 8 the
  pasted picture was a view from behind the model drew with evaluate_part, as
  the request asks, so the 8/8 does not show that `markdown` is what is pasted.
  The same day in Kimi's desktop app, K3.2 Flash, on the last version: three
  finished replies of three held a picture and named the web app, one of them
  pasting `markdown` itself; a fourth ended on the account's quota. The silent
  version was not run there with this prompt.
---
Show me my part `bracket` in 3D, please. I want to turn it around and see it
from the back.
