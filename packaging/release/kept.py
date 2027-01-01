#!/usr/bin/env python3
"""Let cargo go on from a target/ that another checkout filled.

    packaging/release/kept.py use  target    # after restoring it, before cargo
    packaging/release/kept.py note target    # before saving it

Cargo tells what changed by file times, and a fresh checkout makes every file
new, so it would compile everything again. `note` writes down the content of
every tracked file the build was made from; `use` dates each file that still has
that content before the build, and leaves the rest as new as the checkout made
them. A folder is dated back only while it holds the same names, since a build
script that watches a folder has to hear of a file that is gone.
"""

from __future__ import annotations

import json
import os
import pathlib
import subprocess
import sys

NOTE = "built-from.json"
LONG_AGO = (946684800, 946684800)


def tracked(root: pathlib.Path) -> dict[str, str]:
    """Every tracked file's mode and blob, and every folder's names, as this checkout has them."""
    listed = subprocess.run(["git", "ls-files", "-sz"], cwd=root, check=True, capture_output=True, text=True).stdout
    changed = subprocess.run(["git", "diff", "--name-only", "-z"], cwd=root, check=True, capture_output=True, text=True).stdout
    edited = set(changed.split("\0"))
    found: dict[str, str] = {}
    names: dict[str, list[str]] = {}
    for entry in listed.split("\0"):
        what, _, path = entry.partition("\t")
        if not path or path in edited or not (root / path).exists():
            continue
        found[path] = what
        child = path
        while child:
            folder, _, name = child.rpartition("/")
            known = names.setdefault(folder, [])
            if name in known[-1:]:
                break
            known.append(name)
            child = folder
    for folder, inside in names.items():
        found[f"{folder or '.'}/"] = " ".join(sorted(set(inside)))
    return found


def note(root: pathlib.Path, target: pathlib.Path) -> None:
    target.mkdir(parents=True, exist_ok=True)
    (target / NOTE).write_text(json.dumps(tracked(root)))


def use(root: pathlib.Path, target: pathlib.Path) -> tuple[int, int]:
    """How many files stay as built, and how many do not."""
    noted = target / NOTE
    before = json.loads(noted.read_text()) if noted.is_file() else {}
    now = tracked(root)
    same = [path for path, what in now.items() if before.get(path) == what]
    for path in same:
        os.utime(root / path, LONG_AGO, follow_symlinks=False)
    files = sum(not path.endswith("/") for path in now)
    kept = sum(not path.endswith("/") for path in same)
    return kept, files - kept


def main() -> int:
    if len(sys.argv) != 3 or sys.argv[1] not in ("use", "note"):
        sys.exit(__doc__)
    root = pathlib.Path(subprocess.run(["git", "rev-parse", "--show-toplevel"], check=True, capture_output=True, text=True).stdout.strip())
    if sys.argv[1] == "note":
        note(root, pathlib.Path(sys.argv[2]))
    else:
        kept, changed = use(root, pathlib.Path(sys.argv[2]))
        print(f"{kept} files as they were built from, {changed} new or changed")
    return 0


if __name__ == "__main__":
    sys.exit(main())
