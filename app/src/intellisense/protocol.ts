/**
 * What the editor asks the language service, and what comes back.
 *
 * Every position here is a document offset. The wrapper the compiler needs is
 * `part-file.ts`'s business and never crosses this boundary.
 */

import type { CompletionItem, Info, Problem, SignatureInfo } from "./analyzer";

export type Request =
  /** The document changed. Answered by nothing; ordered before what follows. */
  | { id: number; kind: "part"; text: string }
  /** One file of the project changed: part.js or a module. Answered by nothing. */
  | { id: number; kind: "file"; file: string; text: string }
  /** A module left the project. Answered by nothing. */
  | { id: number; kind: "drop"; file: string }
  /** The editor shows another file; positions are offsets in it from now on. */
  | { id: number; kind: "active"; file: string }
  | { id: number; kind: "quickInfo"; pos: number }
  | { id: number; kind: "definition"; pos: number }
  | { id: number; kind: "completions"; pos: number }
  | { id: number; kind: "completionDetail"; pos: number; label: string }
  | { id: number; kind: "signatureHelp"; pos: number }
  | { id: number; kind: "diagnostics" };

export interface Replies {
  part: void;
  file: void;
  drop: void;
  active: void;
  quickInfo: (Info & { from: number; to: number }) | undefined;
  definition: { at: { from: number; to: number }; target: { from: number; to: number } } | undefined;
  completions: CompletionItem[];
  completionDetail: Info | undefined;
  signatureHelp: SignatureInfo | undefined;
  diagnostics: Problem[];
}

export type Reply = { id: number; value: unknown } | { id: number; error: string };
