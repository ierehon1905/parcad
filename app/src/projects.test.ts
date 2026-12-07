import { describe, expect, test } from "bun:test";
import {
  day,
  flatten,
  folderPaths,
  freePath,
  join,
  leafOf,
  nameProblem,
  parentOf,
  partAt,
  partsToBring,
  search,
  when,
  within,
  type ProjectEntry,
} from "./projects";

const part = (path: string, extra: Partial<ReturnType<typeof bare>> = {}) => ({
  ...bare(path),
  ...extra,
});

function bare(path: string) {
  const name = leafOf(path);
  return {
    kind: "part" as const,
    name,
    path,
    title: name.replace(/-/g, " "),
    bundle: true,
    source: "",
    thumbnail: null,
    tags: [] as string[],
    modified: null as number | null,
  };
}

const tree: ProjectEntry[] = [
  {
    kind: "folder",
    name: "Mounts",
    path: "Mounts",
    children: [
      { kind: "folder", name: "Legacy", path: "Mounts/Legacy", children: [part("Mounts/Legacy/old-plate")] },
      part("Mounts/motor-mount", { tags: ["nema17"] }),
    ],
  },
  part("bracket"),
];

describe("the tree", () => {
  test("flattens depth first, folders in order", () => {
    expect(flatten(tree).map((p) => p.path)).toEqual([
      "Mounts/Legacy/old-plate",
      "Mounts/motor-mount",
      "bracket",
    ]);
  });

  test("finds a part by its path", () => {
    expect(partAt(tree, "Mounts/motor-mount")?.title).toBe("motor mount");
    expect(partAt(tree, "Mounts")).toBeUndefined();
  });

  test("lists every folder", () => {
    expect(folderPaths(tree)).toEqual(["Mounts", "Mounts/Legacy"]);
  });

  test("reads the entries under a folder at any depth", () => {
    expect(within(tree, "Mounts").map((e) => e.path)).toEqual([
      "Mounts/Legacy",
      "Mounts/motor-mount",
    ]);
    expect(within(tree, "Mounts/Legacy").map((e) => e.path)).toEqual(["Mounts/Legacy/old-plate"]);
  });

  test("reports nothing for a folder that is gone", () => {
    // What the picker leans on when a folder is deleted from Finder under it:
    // an empty list, not a throw and not the whole tree.
    expect(within(tree, "Mounts/Gone")).toEqual([]);
    expect(within(tree, "bracket")).toEqual([]);
  });
});

describe("search", () => {
  test("keeps a matching part and the folders above it", () => {
    const found = search(tree, "motor");
    expect(found).toHaveLength(1);
    expect(flatten(found).map((p) => p.path)).toEqual(["Mounts/motor-mount"]);
  });

  test("matches a tag", () => {
    expect(flatten(search(tree, "nema17")).map((p) => p.path)).toEqual([
      "Mounts/motor-mount",
    ]);
  });

  // Typing a folder's name should show you the folder, not empty it.
  test("a folder that matches by name keeps its contents", () => {
    expect(flatten(search(tree, "legacy")).map((p) => p.path)).toEqual([
      "Mounts/Legacy/old-plate",
    ]);
  });

  test("an empty query is the whole tree", () => {
    expect(search(tree, "  ")).toBe(tree);
  });

  test("nothing matching is nothing, not everything", () => {
    expect(search(tree, "zzz")).toEqual([]);
  });
});

describe("names", () => {
  test("accepts what the host accepts", () => {
    for (const name of ["bracket", "pipe-tee", "Motor Mount 2", "v_block"]) {
      expect(nameProblem(name)).toBeNull();
    }
  });

  // These mirror `safe()` in projects.rs; if that changes, this goes red.
  test("refuses what the host refuses", () => {
    for (const name of ["", "   ", "a/b", ".hidden", "bracket.js", "x.parcad", "a\\b", "a:b"]) {
      expect(nameProblem(name)).toBeString();
    }
  });

  test("joins and splits a path", () => {
    expect(join("Mounts", "bracket")).toBe("Mounts/bracket");
    expect(join("", "bracket")).toBe("bracket");
    expect(parentOf("Mounts/Legacy/old-plate")).toBe("Mounts/Legacy");
    expect(parentOf("bracket")).toBe("");
    expect(leafOf("Mounts/bracket")).toBe("bracket");
  });

  test("suffixes until the path is free", () => {
    const taken = ["bracket", "bracket-2"];
    expect(freePath(taken, "", "bracket")).toBe("bracket-3");
    expect(freePath(taken, "Mounts", "bracket")).toBe("Mounts/bracket");
  });
});

describe("when", () => {
  const now = 1_700_000_000_000;
  const ago = (seconds: number) => when(now / 1000 - seconds, now);

  test("reads as a person would say it", () => {
    expect(ago(5)).toBe("just now");
    expect(ago(600)).toBe("10 min ago");
    expect(ago(7200)).toBe("2 h ago");
    expect(ago(86_400)).toBe("yesterday");
    expect(ago(86_400 * 3)).toBe("3 days ago");
  });

  test("says nothing when the host could not read a time", () => {
    expect(when(null, now)).toBe("");
  });
});

describe("day", () => {
  test("reads the host's date as a day and a month, whatever the time zone", () => {
    expect(day("2027-01-05")).toBe("5 Jan");
    expect(day("2026-12-31")).toBe("31 Dec");
  });
});

describe("partsToBring", () => {
  const kept = (path: string, source: string) => ({ ...bare(path), source });
  const none = { examples: new Set<string>(), there: new Set<string>(), before: new Set<string>() };

  test("is what the visitor made or changed, each script once", () => {
    const browser = [kept("bracket", "seed-a"), kept("planter", "edited"), kept("stands/phone", "new"), kept("phone copy", "new")];
    expect(partsToBring(browser, { ...none, examples: new Set(["seed-a", "seed-b"]) }).map((part) => part.path)).toEqual(["planter", "stands/phone"]);
  });

  test("leaves what the account holds and what was brought before", () => {
    const browser = [kept("a", "in-account"), kept("b", "brought-then-deleted"), kept("c", "fresh")];
    const known = { ...none, there: new Set(["in-account"]), before: new Set(["brought-then-deleted"]) };
    expect(partsToBring(browser, known).map((part) => part.path)).toEqual(["c"]);
  });
});
