# The host: one service behind every way in

Read with the root [CLAUDE.md](../../CLAUDE.md).

- **What the app can do lives in `service.rs`.** `routes.rs`, `http.rs` and `mcp.rs` carry
  it. There is no Tauri in this crate: the app, `parcad serve` and ParCAD web embed it.
- **`tools/list` has a size budget**, `TOOL_*_CHARS` in `mcp.rs`, held by a test. Output
  schemas carry types and no prose.
- **A tool reply has a budget too**, in `reply_budget.rs`. It shortens the MCP reply only;
  the window gets everything.
- **The reference is generated from `app/src/dsl.ts`** by `docs.rs`. Never write a copy.
- **A daily total holds only what the privacy notice in `edge/src/pages.ts` allows.** So does a count
  of what people do on parcad.dev, with `PRIVACY.md` beside it.
- "Open in editor" asks for the user's own editor, never the system's `.js` handler: that
  is a browser.
- Parts live in `~/Library/Application Support/parcad`, or `PARCAD_PROJECTS_DIR`. A test
  or a scratch host sets that variable, or it writes into the user's own parts. A second
  instance also needs `PARCAD_HTTP_PORT`.
- A seeded part is recorded in `.seeded`, so one the user moved is not placed again.
