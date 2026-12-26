#!/usr/bin/env python3
"""One name for everything the geometry corpus can depend on, so it runs once per content.

    packaging/release/geometry.py

Every tracked file counts unless ELSEWHERE names it, so a file nobody thought of
runs the corpus again rather than passing for tested. The workspace's version
does not count: a release changes it and no geometry.
"""

from __future__ import annotations

import hashlib
import pathlib
import re
import subprocess

ROOT = pathlib.Path(__file__).resolve().parents[2]
# Neither the worker, the corpus runner nor tools/run.ts (which runs parcad-font) compiles, imports or reads these.
ELSEWHERE = (
    ".cursor-plugin/", ".githooks/", ".github/", "docs/", "edge/", "eval/field/", "field/", "packaging/", "relay/",
    "showcase/", "site/", "web/", "app/e2e/", "app/public/", "app/src/ui/", "app/src/viewer/", "app/src/page/",
    "app/src/intellisense/", "app/src-tauri/", "crates/parcad-cli/", "crates/parcad-host/", "crates/parcad-photo/",
    "crates/parcad-wasm/", "crates/parcad-wasm-host/",
)
# How the worker is built and run there does count.
HERE_ALL_THE_SAME = (".github/actions/kernel/", ".github/workflows/hosted.yml")


def counts(path: str) -> bool:
    if path.startswith(HERE_ALL_THE_SAME):
        return True
    return not path.startswith(ELSEWHERE) and not path.endswith(".md")


def version_of(manifest: str) -> str:
    """The workspace's version, without tomllib: the machine that links the worker has Python 3.10."""
    found = re.search(r'^\[workspace\.package\]\n(?:(?!\[).*\n)*?version = "([^"]+)"', manifest, flags=re.M)
    if not found:
        raise SystemExit("no version under [workspace.package] in Cargo.toml")
    return found[1]


def without_version(text: str, version: str) -> str:
    return re.sub(rf'^version = "{re.escape(version)}"$', 'version = ""', text, flags=re.M)


def key(root: pathlib.Path = ROOT) -> str:
    version = version_of((root / "Cargo.toml").read_text())
    digest = hashlib.sha256()
    listed = subprocess.run(["git", "ls-files", "-sz"], cwd=root, check=True, capture_output=True, text=True).stdout
    for entry in listed.split("\0"):
        what, _, path = entry.partition("\t")
        if not path or not counts(path):
            continue
        if path in ("Cargo.toml", "Cargo.lock"):
            what = hashlib.sha256(without_version((root / path).read_text(), version).encode()).hexdigest()
        digest.update(f"{what}\t{path}\n".encode())
    return digest.hexdigest()


if __name__ == "__main__":
    print(key())
