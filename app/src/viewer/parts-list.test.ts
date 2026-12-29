import { expect, test } from "bun:test";
import { FIRST_REQUESTS as ON_SIGN_IN } from "../../../edge/src/pages";
import { ENGLISH } from "../../../edge/src/words";
import type { ProjectEntry, ProjectPart } from "../project-list";
import { FIRST_REQUESTS } from "./first-requests";
import { coverOf, EXAMPLES, listingOf, openedFolder } from "../listing";
import { EN } from "../words";
import { found, frontPage, hasParts, recentIn } from "./parts-list";

const part = (path: string, modified: number, shipped = false): ProjectPart => ({
  kind: "part",
  name: path.split("/").at(-1)!,
  path,
  title: path.split("/").at(-1)!.replace(/-/g, " "),
  bundle: !shipped,
  source: "",
  thumbnail: null,
  tags: [],
  modified,
  shipped,
});
const folder = (path: string, children: ProjectEntry[]): ProjectEntry => ({ kind: "folder", name: path.split("/").at(-1)!, path, children });
const paths = (entries: ProjectEntry[]) => entries.map((entry) => entry.path);

const TREE = [
  folder("Klim", [folder("Klim/lamp", [part("Klim/lamp/stem", 50)]), part("Klim/knob", 10)]),
  folder("showpieces", [part("showpieces/pendant-lamp", 0, true)]),
  folder("templates", [part("templates/standoff", 0, true), part("templates/mine", 5)]),
  part("bracket", 40),
  part("flange", 0, true),
  part("twisted-planter", 0, true),
];

test("recent parts come from any folder, and the examples are one folder at the end", () => {
  const [recent, all] = frontPage(listingOf(TREE));
  expect(paths(recent!.entries)).toEqual(["Klim/lamp/stem", "bracket", "Klim/knob", "templates/mine"]);
  expect(paths(all!.entries)).toEqual(["Klim", "templates", "bracket", EXAMPLES]);
});

test("recent parts fill whole rows at every width", () => {
  expect([2, 3, 4, 5].map(recentIn)).toEqual([4, 3, 4, 5]);
});

test("a folder's cover shows pictured parts before newer ones without a picture, from any depth", () => {
  const pictured = (path: string, modified: number): ProjectPart => ({ ...part(path, modified), thumbnail: { source: path, look: 1, framed: null } });
  const holder = folder("Desk", [part("Desk/new", 90), pictured("Desk/old", 1), folder("Desk/lamp", [pictured("Desk/lamp/stem", 50)])]);
  if (holder.kind !== "folder") throw new Error("a folder");
  expect(paths(coverOf(holder, 2))).toEqual(["Desk/lamp/stem", "Desk/old"]);
  expect(paths(coverOf(holder, 4))).toEqual(["Desk/lamp/stem", "Desk/old", "Desk/new"]);
});

test("a folder shared with the examples shows each side its own parts", () => {
  const listing = listingOf(TREE);
  expect(paths(openedFolder(listing, "templates")!.children)).toEqual(["templates/mine"]);
  expect(paths(openedFolder(listing, EXAMPLES)!.children)).toEqual([`${EXAMPLES}/showpieces`, `${EXAMPLES}/templates`, "flange", "twisted-planter"]);
  expect(paths(openedFolder(listing, `${EXAMPLES}/templates`)!.children)).toEqual(["templates/standoff"]);
});

test("a few parts and no folder are one list, newest first", () => {
  const sections = frontPage(listingOf([part("a", 1), part("b", 2), part("flange", 0, true)]));
  expect(sections).toHaveLength(1);
  expect(sections[0]!.title).toBeUndefined();
  expect(paths(sections[0]!.entries)).toEqual(["b", "a", EXAMPLES]);
});

test("a newcomer sees examples laid out, then the rest of them", () => {
  const listing = listingOf([part("flange", 0, true), part("plate-stand", 0, true)]);
  expect(hasParts(listing)).toBe(false);
  expect(paths(frontPage(listing)[0]!.entries)).toEqual(["plate-stand", EXAMPLES]);
});

test("the requests are the ones the sign-in offers", () => {
  expect(FIRST_REQUESTS).toEqual(ON_SIGN_IN);
  expect(EN.requests).toEqual(ENGLISH.first.requests);
});

test("a search finds one's own parts before the examples, by title, path and folder", () => {
  const listing = listingOf([...TREE, part("lamp-foot", 1)]);
  expect(paths(found(listing, "lamp"))).toEqual(["Klim/lamp/stem", "lamp-foot", "showpieces/pendant-lamp"]);
  expect(paths(found(listing, "lamp", "Klim"))).toEqual(["Klim/lamp/stem"]);
  expect(found(listing, "nothing of the kind")).toEqual([]);
});
