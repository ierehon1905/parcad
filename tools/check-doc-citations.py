#!/usr/bin/env python3
"""Hold every citation of a document's section to one that is there.

    tools/check-doc-citations.py            # every tracked text file
    tools/check-doc-citations.py FILE...    # these

A citation is `docs/GOTCHAS.md, "A union that drops solids"`: a document, a comma and a
title, which may be the start of a longer one and may wrap over comment lines.
"""

import re
import subprocess
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OPENCASCADE = "vendor/occt-sys/OCCT/"

NEXT_LINE = r"\n[ \t]*(?://[/!]?|\*|\#)?[ \t]*"
A_CITATION = re.compile(
    rf"""([\w-]*[A-Z][\w-]*\.md)(?:\]\([^)\s]*\))?`?(?:[ ]§[\w.]+)?,(?:{NEXT_LINE}|[ ])
         (?:\\?"((?:[^"\\]|\\[^"])+?)\\?"|'([A-Z][^'"\n]+?)'(?=[.,;:) ]))""",
    re.X,
)
A_HEADING = re.compile(r"^#{1,6} (.+)$", re.M)
BOLD = re.compile(r"\*\*(.+?)\*\*", re.S)


def plain(text: str) -> str:
    text = re.sub(r"[`*\\]", "", text)
    return re.sub(r"\s+", " ", text).strip().rstrip(".,").lower()


def git_files() -> list[str]:
    listed = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    )
    return [f for f in listed.stdout.splitlines() if not f.startswith(OPENCASCADE)]


def read(name: str) -> str:
    try:
        return (ROOT / name).read_text(encoding="utf-8")
    except (UnicodeDecodeError, FileNotFoundError, IsADirectoryError):
        return ""


def main() -> int:
    files = git_files()
    titles: dict[str, list[str]] = defaultdict(list)
    for name in files:
        if name.endswith(".md"):
            text = read(name)
            found = A_HEADING.findall(text) + BOLD.findall(text)
            titles[name.rsplit("/", 1)[-1]] += [plain(title) for title in found]

    asked = [str(Path(a).resolve().relative_to(ROOT)) for a in sys.argv[1:]] or files
    cited = 0
    dead = []
    for name in asked:
        text = read(name)
        for match in A_CITATION.finditer(text):
            document = match[1]
            if document not in titles:
                continue
            cited += 1
            title = plain(re.sub(NEXT_LINE, " ", match[2] or match[3]))
            if any(title in known for known in titles[document]):
                continue
            line = text.count("\n", 0, match.start()) + 1
            elsewhere = [d for d, known in titles.items() if any(title in k for k in known)]
            fix = f"It is in {elsewhere[0]}." if elsewhere else "Cite the title it has now, or drop the citation."
            dead.append(f'{name}:{line}: {document} has no section "{title}". {fix}')
    if dead:
        print("doc citations check failed:\n  " + "\n  ".join(dead), file=sys.stderr)
        return 1
    print(f"doc citations ok ({cited} citations)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
