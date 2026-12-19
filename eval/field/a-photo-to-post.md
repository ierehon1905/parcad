---
tool:    photograph_part
also:    list_projects, evaluate_part
reach:   photograph_part
input:   "brass"
verdict: PHOTO\s+\S*knurled-knob-dark\.png\S*\s+MATERIAL\s+brass
trap:    PHOTO\s+\S*renders/
why:     |
  A photo for a person is photograph_part, which a client that defers tools
  finds only by the name the hosted instructions give it; evaluate_part's views
  are pictures that measure, drawn flat in a grey workbench. The verdict needs
  the file name the photo reply wrote — the project, then the scene — and the
  material it says the body was photographed as, so neither can be written
  without the call. The trap is the path of an evaluate_part view, which lives
  under renders/: a model that took the view it already knew for the photo.
---
Use the parcad MCP tools.

The user wants a nice picture of their saved part `knurled-knob` to post
online: on a dark background, as if it were made of brass. They will open the
link you give them.

Make that picture with the tools and give the user the link. Then end with one
line, filled in from what the tool replied: `PHOTO <the url or path of the
picture> MATERIAL <what the reply says the knob was photographed as>`.
