# ParCAD for Pi

ParCAD is open source CAD that an agent can drive. Ask for a part, like a
bracket, an enclosure or a box with a hinged lid. The agent writes it as a
short JavaScript script, and ParCAD's CAD kernel (OpenCASCADE) builds it,
measures it and checks it: the sizes you asked for, wall thickness, what it
stands on, whether a lid or a lever moves without hitting anything. Export 3MF
for your slicer, STEP for any CAD, or STL.

## Install

It needs Pi 0.99 or later.

```bash
pi install npm:pi-parcad
```

Start `pi`, sign in with Google or GitHub, and ask for a part:

```text
/mcp login parcad
```

## What this package adds

- **The ParCAD MCP server**, `https://mcp.parcad.dev/mcp`, the same server
  ParCAD's Claude and ChatGPT apps use. Pi connects to it by itself.
- **One skill.** `parcad` tells the agent to model parts with ParCAD's tools, look
  the language up in its docs and quote measured numbers.

Nothing runs on your computer but one file that gives Pi the server's address.

## See the part in 3D

The agent answers with links to pictures and files. To turn a part around, open
<https://parcad.dev/app> and sign in with the same account: every part the agent
saved is there.

## What it sends, and where

Your requests and the parts the agent writes go to ParCAD's hosted server at
mcp.parcad.dev. Your parts are stored in your own ParCAD account. It's free, with
limits on builds and storage per account, and a part nobody uses for 30 days
is deleted. The privacy notice is at <https://mcp.parcad.dev/privacy> and the
terms at <https://mcp.parcad.dev/terms>.

## On your own machine

This package uses the hosted server. ParCAD also runs on your own computer with
no account: see <https://parcad.dev>.

## License

AGPL-3.0-or-later, the same as ParCAD. Made by Leon Minasian and Maging Studio.
Support: contact@parcad.dev.
