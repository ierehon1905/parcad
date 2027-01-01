/**
 * What a browser saves a file of a part as, without the extension: the part's
 * own name, as `export_name` in service.rs names an agent's export of it, then
 * the variant or whatever else tells this file from its others.
 */
export function savedName(project: string | undefined, which?: string): string {
  const leaf = (project?.split("/").pop() ?? "").replace(/\.(parcad|js)$/, "");
  return [asFileName(leaf) || "part", asFileName(which ?? "")].filter(Boolean).join("-");
}

/** `as_file_name` in service.rs: one plain name, whatever a script called it. */
const asFileName = (text: string): string => text.replace(/[\p{Cc}/\\:]/gu, "-").replace(/^[.\-\s]+|[.\-\s]+$/g, "");
