/**
 * What is in a folder, on a tray: up to four of its parts' own pictures, and
 * the tray's edge, so that one picture is not taken for a part.
 */

import type { ComponentChildren } from "preact";
import { coverOf } from "../../listing";
import type { ProjectFolder, ProjectPart } from "../../projects";

/** As many pictures as stay readable on a tray. */
const ON_COVER = 4;

/** The sides are wider than the top by what makes four 4:3 pictures fill a 4:3 tray with even gaps. */
const SIZES = {
  tile: "aspect-4/3 w-full rounded-md gap-1 px-[9px] py-1.5",
  row: "h-[42px] w-14 flex-none rounded-sm gap-0.5 px-0.5 py-px",
} as const;

export function FolderCover({
  folder,
  size,
  picture,
}: {
  folder: ProjectFolder;
  size: keyof typeof SIZES;
  picture: (part: ProjectPart) => ComponentChildren;
}) {
  const parts = coverOf(folder, ON_COVER);
  return (
    <span class={`grid content-center overflow-hidden border border-line ${parts.length ? "bg-panel-2" : ""} ${parts.length > 1 ? "grid-cols-2" : ""} ${SIZES[size]}`}>
      {parts.map(picture)}
    </span>
  );
}
