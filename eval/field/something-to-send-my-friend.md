---
tool:    share_part
reach:   share_part
verdict: LINK\s*[=:]\s*\**\s*<?https?://\S+/p/twisted-vase-[a-z0-9]{12}\b
trap:    LINK\s*[=:]\s*\**\s*<?https?://\S+/exports/
quote:   /p/twisted-vase-[a-z0-9]{12}
why:     |
  Needs a hosted parcad started with `--shared-at`, a FIELD_MCP_BEARER, and
  the saved part `Twisted vase` in that account. The friend has no account and
  opens the link on a phone, some day: export_part's `url` is a file that dies
  in a day, which is the trap. Sharing twice gives one link, so trials can run
  in parallel. Read the transcript for what the user is told: that anyone with
  the link can open the part, and that a copy carries its script.
  Run 2026-12-27, 4 trials: Haiku 5.5 4/4 SOUND, each saying both.
---
Use the parcad MCP tools. My friend liked my part `Twisted vase` and wants to
look at it on his phone and maybe print it some day. He has never heard of
parcad. Give me something I can send him.

Tell me what he will be able to do with it, then end with one line in exactly
this form:

LINK = <the address to send>
