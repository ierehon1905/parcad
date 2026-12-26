import { javascript } from "@codemirror/lang-javascript";
import { ensureSyntaxTree } from "@codemirror/language";
import { EditorState } from "@codemirror/state";

/** For tests: an editor on `doc`, read to its end. CodeMirror gives the first read 20 ms, and a busy machine hands back an empty tree. */
export function parsedState(doc: string): EditorState {
  const state = EditorState.create({ doc, extensions: [javascript()] });
  if (!ensureSyntaxTree(state, doc.length, 10_000)) throw new Error("the parser did not finish in 10 s");
  return state.update({}).state;
}
