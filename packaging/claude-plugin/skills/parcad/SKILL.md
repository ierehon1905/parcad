---
name: parcad
description: Model a physical part — a bracket, enclosure, mount, holder, adapter or anything to 3D print or export as 3MF/STEP/STL — with the ParCAD tools. Use when the user wants a part designed, changed, measured, or checked against the object it holds.
---

Build every part with the ParCAD tools.

1. Look the language up in `read_docs`, its reference manual, before you write
   a part: `dsl` documents every function, `gaps` and `gotchas` what the kernel
   refuses and what silently goes wrong. A long topic answers with its
   contents: call again with `section` set to a section or entry name it lists.
2. Look at a nearby part with `list_projects` and `read_project` before writing
   a new one.
3. Evaluate before you save, and quote the report's measured numbers — bounds,
   volume, what the part stands on — never the script's.
4. A refusal names its fix. Change the script; do not work around the kernel.
5. To show the user a part, `save_project` it and `open_project` it. When the
   reply says `shown_in_chat: true`, the chat draws it in 3D beside your reply.
   Give them `export_part`'s link for a file, and `photograph_part`'s (when that
   tool is available) for a photo to keep or share.

If no ParCAD tools are available, ParCAD is not connected or not signed in.
Ask the user to connect ParCAD and sign in with Google or GitHub.

Parts live in the user's ParCAD account at mcp.parcad.dev. One nobody opens,
builds or saves for 30 days is deleted, so tell the user to export what they
want to keep.
