/** The parts a host has, as its listing gives them. */

/** One part, as much as the host can say without evaluating it. */
export interface ProjectPart {
  kind: "part";
  /** The leaf, for a label. */
  name: string;
  /** Slash-separated from the project root. This is the id everything takes. */
  path: string;
  /** The manifest's title, or the file stem made readable. Never empty. */
  title: string;
  /** False for a loose `.js`, which cannot carry a title or a thumbnail. */
  bundle: boolean;
  /** The script's digest: what a thumbnail must have been drawn from to be current. */
  source: string;
  /** The `preview.png` there is to ask for, and what it was drawn from; null when there is none. */
  thumbnail: Drawn | null;
  tags: string[];
  /** Bodies the window hides when it opens the part, kept in its folder; absent when none are. */
  hidden?: string[];
  /** Seconds since the epoch, from the file itself. */
  modified: number | null;
  /** One of the parts a hosted server gives every account: saving it makes a copy of the account's own. */
  shipped?: boolean;
  /** In an account on a hosted server, the day (`YYYY-MM-DD`) this part is deleted unless it is opened, built or saved first. */
  expires?: string;
  /** The public link the part is shared by, while it is. */
  shared?: string;
}

/** All null for a picture from before thumbnails carried them. */
export interface Drawn {
  source: string | null;
  look: number | null;
  /** The box it was framed on, mm: the least x, y and z, then the most. */
  framed: number[] | null;
}

export interface ProjectFolder {
  kind: "folder";
  name: string;
  path: string;
  children: ProjectEntry[];
}

export type ProjectEntry = ProjectFolder | ProjectPart;

export interface ProjectList {
  /** Every part, flattened — the same paths MCP lists. */
  projects: string[];
  /** The same parts with their folders, which is what the picker draws. */
  tree: ProjectEntry[];
  /** The folder on disk, so the UI can tell the user where their parts are. */
  directory: string;
  /** The part to open on a first visit, when this transport has an opinion. */
  preferred?: string;
  /** Whether a part here can be shared by a public link. */
  shares?: boolean;
}
