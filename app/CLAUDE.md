# The app: the window, the editor and the DSL

Read with the root [CLAUDE.md](../CLAUDE.md).

## The window

- **The UI is Preact; CodeMirror and three.js are islands.** Each owns its DOM, its undo
  history or its render loop. `ui/editor.tsx` and `ui/viewport-pane.tsx` hand each an
  empty `<div>` and leave it alone. `engine.ts` is machinery, `state.ts` is signals;
  components observe both and derive no measurement.
- **The desktop window and a browser tab are the same application.** Nothing here branches
  on which transport it got; `backend.ts` is the only module that knows there are two.
  Under `tauri dev` open <http://localhost:1420>; otherwise <http://127.0.0.1:4242>.
- **A control that cannot do anything is deleted, not dimmed.**
- **An offered source edit must not change the part.** The editor suggests
  `{ generatedBy: tag }` only when the kernel reports exactly the same edges, never a
  larger set. Anything the editor offers to write needs evidence that strong.
- `window.__editor`, `__undo`, `__viewport` and the ids `#project`, `#status`, `#error`,
  `#editor`, `#viewport`, `#edge-inspector`, `#target-preview`, `#edge-origin` are what
  `e2e/` drives. Renaming one is a test change.

## How it looks

- **Styling is Tailwind; `src/tokens.css` holds the tokens.** Every colour, font and type
  step is a `@theme` entry there, which the editor theme and the viewport read too. Use a token,
  never a literal.
- **A look worn by two elements is a component in `src/ui/components/`.** The caller passes
  `variant="danger"`, and position through `layout`; it never passes a colour or a shared
  class string.
- **A variant cannot be the base plus a different colour.** Conflicting utilities resolve by
  their order in the generated stylesheet, so keep shape and colour in separate strings.
- **Preflight zeroes every margin**, which uncentres a modal `<dialog>`: add `m-auto`.
- **CodeMirror's floating cards are styled in `src/intellisense/theme.ts`**, through
  `EditorView.theme` with each class named twice. A rule in `style.css` ties with One Dark
  and loses by mount order. The rest of what CodeMirror draws stays in `style.css`.
- **Whatever opens over the page is a `Popup`** (`src/ui/components/Popup.tsx`): a menu, a
  panel under its button, a tooltip. It measures the window and its button and stays whole
  in view. Never place one by hand with `absolute` or `fixed`: a parent clips the first, and
  neither knows where the window ends.
- Tooltips come from `tip()` in `src/ui/tooltip.tsx`; operation icons from `src/ui/icons.tsx`.

## The DSL, `src/dsl.ts` and `src/dsl/`

- **Its doc comments are served to models** by `read_docs`: one sentence, the rules as
  bullets, one self-contained `@example` that builds. Reasons and history go under
  `@remarks`, and a rule a caller can get wrong never does. Tests in
  `crates/parcad-host/src/docs_tests.rs` hold the sizes and run the examples.
- A part runs in a block of its own, so its `const hole` may shadow the DSL's `hole` and a
  new export breaks no saved part.
- Drill and clearance sizes come from `METRIC_FASTENERS`, never a literal in a part.
- What the DSL works out beside the graph (hole sizes, variants) is handed to the host
  beside it and never written into the graph.

## The chat viewer, `src/viewer/`

What its page may not contain, or Claude's directory refuses it, is
`readableByTheDirectory` in `vite.viewer.config.ts`.
