# ParCAD for Kimi

ParCAD is open source CAD that an agent can drive. Ask for a part, like a
bracket, an enclosure or a box with a hinged lid. The agent writes it as a
short JavaScript script, and ParCAD's CAD kernel (OpenCASCADE) builds it,
measures it and checks it: the sizes you asked for, wall thickness, what it
stands on, whether a lid or a lever moves without hitting anything. Export 3MF
for your slicer, STEP for any CAD, or STL.

## Install

In the Kimi Work desktop app, type `/`, choose Plugin Builder and send it:

```text
Add this plugin to my personal plugins: https://github.com/ierehon1905/parcad/tree/main/packaging/kimi-plugin
```

Then open Plugins → Personal, press + on ParCAD and sign in. In Kimi Code CLI:

```text
/plugins install https://github.com/ierehon1905/parcad/tree/main/packaging/kimi-plugin
```

## What this plugin adds

- **The ParCAD MCP server**, `https://mcp.parcad.dev/mcp`, the same server
  ParCAD's Claude and ChatGPT apps use.
- **One skill.** `parcad` tells the agent to model parts with ParCAD's tools, look
  the language up in its docs and quote measured numbers.

Nothing runs on your computer. There are no scripts, hooks or binaries here.

Kimi shows ParCAD's photos of a part in the chat. It doesn't draw ParCAD's 3D
viewer there, so ask for a link to the part to turn it around in a browser.

## What it sends, and where

Your requests and the parts the agent writes go to ParCAD's hosted server at
mcp.parcad.dev. You sign in with Google or GitHub when you install the plugin,
and your parts are stored in your own ParCAD account. It's free, with
limits on builds and storage per account, and a part nobody uses for 30 days
is deleted. The privacy notice is at <https://mcp.parcad.dev/privacy> and the
terms at <https://mcp.parcad.dev/terms>.

To run ParCAD on your own machine instead, with no account, see
<https://parcad.dev>.

## License

AGPL-3.0-or-later, the same as ParCAD. Made by Leon Minasian and Maging Studio.
Support: contact@parcad.dev.
