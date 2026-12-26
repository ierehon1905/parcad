import { expect, test } from "bun:test";
import { EXAMPLES, expiresSoon, listingOf, openedFolder, outOf, searchAll, topOf, windowListingOf, writableFolder } from "./listing";
import { leafOf, type ProjectEntry, type ProjectPart } from "./projects";

const part = (path: string, shipped = false): ProjectPart => ({
  kind: "part",
  name: leafOf(path),
  path,
  title: leafOf(path).replace(/-/g, " "),
  bundle: !shipped,
  source: "",
  thumbnail: null,
  tags: [],
  modified: 0,
  shipped,
});
const folder = (path: string, children: ProjectEntry[]): ProjectEntry => ({ kind: "folder", name: leafOf(path), path, children });
const paths = (entries: ProjectEntry[]) => entries.map((entry) => entry.path);

const TREE = [
  folder("Klim", [folder("Klim/lamp", [part("Klim/lamp/stem")]), part("Klim/knob")]),
  folder("Mounts", []),
  folder("showpieces", [part("showpieces/pendant-lamp", true)]),
  folder("templates", [part("templates/standoff", true), part("templates/mine")]),
  part("bracket"),
  part("flange", true),
];

test("the top is folders, the examples last of them, then the parts in none", () => {
  expect(paths(topOf(windowListingOf(TREE)))).toEqual(["Klim", "Mounts", "templates", EXAMPLES, "bracket"]);
});

test("with nothing shipped apart, there is no folder of examples", () => {
  expect(paths(topOf(windowListingOf([folder("Klim", []), part("bracket")])))).toEqual(["Klim", "bracket"]);
});

test("with no parts of one's own the examples are the list itself, and out of their folders is the top", () => {
  const listing = windowListingOf([folder("showpieces", [part("showpieces/pendant-lamp", true)]), part("flange", true)]);
  expect(paths(topOf(listing))).toEqual(["showpieces", "flange"]);
  expect(outOf(listing, "showpieces")).toBeUndefined();
});

test("out of a folder or a part is the folder it is in", () => {
  const listing = listingOf(TREE);
  expect(outOf(listing, "Klim/lamp/stem")).toBe("Klim/lamp");
  expect(outOf(listing, "Klim/lamp")).toBe("Klim");
  expect(outOf(listing, "Klim")).toBeUndefined();
  expect(outOf(listing, EXAMPLES)).toBeUndefined();
  expect(outOf(listing, "templates/standoff")).toBe(`${EXAMPLES}/templates`);
  expect(outOf(listing, `${EXAMPLES}/templates`)).toBe(EXAMPLES);
});

test("a copy of an example and the example are in two folders of one name", () => {
  const listing = listingOf(TREE);
  expect(paths(openedFolder(listing, "templates")!.children)).toEqual(["templates/mine"]);
  expect(paths(openedFolder(listing, `${EXAMPLES}/templates`)!.children)).toEqual(["templates/standoff"]);
});

test("a new part made among the examples goes to the top", () => {
  expect(writableFolder("Klim/lamp")).toBe("Klim/lamp");
  expect(writableFolder(undefined)).toBe("");
  expect(writableFolder(EXAMPLES)).toBe("");
  expect(writableFolder(`${EXAMPLES}/templates`)).toBe("");
});

test("a search reaches every folder: folders of that name, then one's own parts, then the examples", () => {
  const listing = listingOf(TREE);
  expect(paths(searchAll(listing, "lamp"))).toEqual(["Klim/lamp", "Klim/lamp/stem", "showpieces/pendant-lamp"]);
  expect(paths(searchAll(listing, "mounts"))).toEqual(["Mounts"]);
  expect(searchAll(listing, "nothing of the kind")).toEqual([]);
});

test("a part says it expires in its last week", () => {
  const now = Date.parse("2026-12-26");
  expect(expiresSoon({ ...part("a"), expires: "2027-01-05" }, now)).toBe(false);
  expect(expiresSoon({ ...part("a"), expires: "2026-12-30" }, now)).toBe(true);
  expect(expiresSoon(part("a"), now)).toBe(false);
});
