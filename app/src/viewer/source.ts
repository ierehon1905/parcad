/**
 * Which part the in-chat viewer draws, from the call it was rendered beside:
 * `open_project`, which names a project, or `export_part`, whose reply names
 * only the file, so the part is what the export was asked to write.
 */

/** What `view_part` builds from: a project or a script, with an export's edits and one body. */
export type Source = ({ project: string } | { script: string }) & { edits?: unknown[]; body?: string };

/** The part a call's arguments ask for, and whether the call was an export. */
export interface Asked {
  source: Source;
  exported: boolean;
}

export function askedFor(args: Record<string, unknown> | undefined): Asked | undefined {
  if (!args) return undefined;
  if (typeof args.name === "string") return { source: { project: args.name }, exported: false };
  const part = typeof args.script === "string" ? { script: args.script }
    : typeof args.project === "string" ? { project: args.project }
    : undefined;
  if (!part) return undefined;
  const source: Source = { ...part };
  if (Array.isArray(args.edits) && args.edits.length > 0) source.edits = args.edits;
  if (typeof args.body === "string") source.body = args.body;
  return { source, exported: true };
}

/**
 * The part to draw for a call's reply. open_project's reply names the project,
 * or carries the script when asked (`script: true`). A chat reloaded from
 * history may deliver it without either (claude-ai-mcp #1158), and an export's
 * reply names neither: the call's own arguments are what to build then.
 */
export function toDraw(reply: { name?: unknown; script?: unknown } | undefined, asked: Asked | undefined): Source | undefined {
  if (!asked?.exported) {
    if (typeof reply?.script === "string") return { script: reply.script };
    if (typeof reply?.name === "string") return { project: reply.name };
  }
  return asked?.source;
}
