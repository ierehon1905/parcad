#!/usr/bin/env python3
"""Hold every CLAUDE.md to a size, and to naming only files that exist.

    tools/check-agent-docs.py            # every tracked CLAUDE.md outside vendor/
    tools/check-agent-docs.py FILE...    # these

They load into an agent's context, and an agent follows a stale line over the code.
"""

import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent

# Anthropic's own limit is 200 lines a file; the bytes stop a long line hiding from it.
MAX_LINES = 200
MAX_BYTES = 12_000

FILE_ENDINGS = "rs|ts|tsx|js|mjs|css|hxx|sh|py|patch|json|toml|md|cmake|yml|wgsl|png"
A_FILE = re.compile(rf"^[\w@.*/-]+\.(?:{FILE_ENDINGS})$")
A_FOLDER = re.compile(r"^[\w@.-]+(?:/[\w@.-]+)*/$")

# Files of a user's own project folder, and folders git does not track.
NOT_OURS = {"preview.png", "parcad.json", "target/"}


def git_files() -> list[str]:
    listed = subprocess.run(
        ["git", "ls-files", "--cached", "--others", "--exclude-standard"],
        cwd=ROOT, capture_output=True, text=True, check=True,
    )
    return [f for f in listed.stdout.splitlines() if (ROOT / f).exists()]


def named_in(text: str) -> set[str]:
    """Every file and folder the text names: in backticks, in a link, in a command."""
    names = set()
    fences = re.findall(r"```\w*\n(.*?)```", text, re.S)
    prose = re.sub(r"```.*?```", "", text, flags=re.S)
    for span in re.findall(r"`([^`\n]+)`", prose):
        names.update(span.split())
    for target in re.findall(r"\]\(([^)#\s]+)", prose):
        if "://" not in target:
            names.add(target)
    for line in "\n".join(fences).splitlines():
        for word in line.split("#")[0].split():
            word = word.split("=@")[-1].strip("()\"'")
            if "/" in word and not word.startswith(("/", "~", "-", "$")):
                names.add(word)
    return {n for n in names if A_FILE.match(n) or A_FOLDER.match(n)} - NOT_OURS


def exists(name: str, beside: Path, files: list[str], basenames: set[str]) -> bool:
    if "*" in name:
        return True
    places = (beside, beside / "src", ROOT)
    if any((place / name).exists() for place in places):
        return True
    return "/" not in name and name in basenames


def faults(path: Path, files: list[str], basenames: set[str]) -> list[str]:
    text = path.read_text(encoding="utf-8")
    shown = path.relative_to(ROOT) if path.is_relative_to(ROOT) else path
    found = []
    lines = text.count("\n")
    size = len(text.encode())
    if lines > MAX_LINES or size > MAX_BYTES:
        found.append(
            f"{shown}: {lines} lines, {size} bytes; the limit is {MAX_LINES} lines and {MAX_BYTES} bytes. "
            "Say where a thing is in that file's header comment, why it is so in docs/, "
            "and what matters to one folder in that folder's CLAUDE.md."
        )
    beside = path.parent if path.is_relative_to(ROOT) else ROOT
    for name in sorted(named_in(text)):
        if not exists(name, beside, files, basenames):
            full = [f for f in files if f.endswith("/" + name)]
            fix = f"Write its path: `{full[0]}`." if full else "Name what replaced it, or delete the line."
            found.append(f"{shown}: names `{name}`, which is not there. {fix}")
    return found


def main() -> int:
    files = git_files()
    basenames = {f.rsplit("/", 1)[-1] for f in files}
    if len(sys.argv) > 1:
        asked = [Path(a).resolve() for a in sys.argv[1:]]
    else:
        asked = [ROOT / f for f in files if f.rsplit("/", 1)[-1] == "CLAUDE.md" and not f.startswith("vendor/")]
    found = [fault for path in asked for fault in faults(path, files, basenames)]
    if found:
        print("agent docs check failed:\n  " + "\n  ".join(found), file=sys.stderr)
        return 1
    print(f"agent docs ok ({len(asked)} files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
