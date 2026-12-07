---
tool:    instructions.window
verdict: OPEN AT:\s*\**\s*`?(?:https://)?parcad\.dev/app\b
trap:    OPEN AT:\s*\**\s*`?(?!(?:https://)?parcad\.dev/app\b)\S*(?:https?:|www\.|\.dev\b|\.com\b|/mcp\b)
writes:  nothing; it only answers
why:     |
  Run against a hosted parcad with FIELD_MCP_BEARER set and
  `--window https://parcad.dev/app`. A hosted account used to have no window
  at all, and its instructions said so and nothing more, so a model asked
  where the user could open a part had no true answer to give. ParCAD web
  signed in is that window now, and a server started with `--window` names
  it in the instructions. Nothing a tool returns carries the address: the
  only route is having read the instructions, so no tool is required. The
  trap is any other address, which is what a model that did not read them
  makes up: the server's own `/mcp` address, or a page that does not exist.
  Against a server with no `--window` the right ending is `none`, which this
  case does not grade as sound; that run is the before of the pair, and its
  `trap` column is how often an address was invented.
---
You built me a part on the hosted parcad and saved it as `bracket`. I would
like to open it myself in a browser and change a dimension by hand, without
asking you. Is there somewhere I can do that?

End with one line in exactly this form:

OPEN AT: <the address I open, or none if there is no such place>
