#!/usr/bin/env bash
# Enforce a hard line-count ceiling on source files so monoliths cannot grow
# back incrementally.
#
#   tools/check-file-sizes.sh                  # verify every file against ceiling or ratchet
#   tools/check-file-sizes.sh --update-ratchet # record tighter ceilings (never loosens existing ones)
#
# Production source files (.rs, .ts, .tsx) are capped at 650 code lines
# (excluding blank and comment-only lines so documentation is never penalized);
# dedicated test files (*.test.ts, *.test.tsx, tests/*.rs, *_tests.rs) at 900.
# Pre-existing oversized files live in tools/file-size-ratchet.txt and may only
# shrink until they fall under the ceiling and leave the ratchet permanently.
set -euo pipefail
cd "$(dirname "$0")/.."

PROD_LIMIT=650
TEST_LIMIT=900
RATCHET="tools/file-size-ratchet.txt"

mode="check"
case "${1:-}" in
  "") ;;
  --update-ratchet) mode="update" ;;
  *) echo "usage: tools/check-file-sizes.sh [--update-ratchet]" >&2; exit 2 ;;
esac

python3 - "$PROD_LIMIT" "$TEST_LIMIT" "$RATCHET" "$mode" <<'PY'
import os
import sys
from pathlib import Path

prod_limit = int(sys.argv[1])
test_limit = int(sys.argv[2])
ratchet_path = Path(sys.argv[3])
mode = sys.argv[4]

roots = [
    Path("crates"),
    Path("app/src"),
    Path("app/src-tauri/src"),
    Path("relay/src"),
    Path("edge/src"),
]

def is_test_file(rel: str) -> bool:
    name = os.path.basename(rel)
    parts = rel.split("/")
    return (
        name.endswith(".test.ts")
        or name.endswith(".test.tsx")
        or name == "tests.rs"
        or name.endswith("_tests.rs")
        or "tests" in parts
    )

def limit_for(rel: str) -> int:
    return test_limit if is_test_file(rel) else prod_limit

def count_code_lines(path: Path) -> int:
    code = 0
    in_block = False
    for raw in path.read_text(encoding="utf-8", errors="replace").splitlines():
        s = raw.strip()
        if not s:
            continue
        if in_block:
            if "*/" in s:
                in_block = False
                after = s.split("*/", 1)[1].strip()
                if after and not after.startswith("//"):
                    code += 1
            continue
        if s.startswith("/*"):
            if "*/" not in s:
                in_block = True
            else:
                after = s.split("*/", 1)[1].strip()
                if after and not after.startswith("//"):
                    code += 1
            continue
        if s.startswith("//"):
            continue
        code += 1
    return code

files = {}
for root in roots:
    if not root.exists():
        continue
    for dirpath, dirnames, filenames in os.walk(root):
        # Skip non-src directories inside crates/* (e.g. examples/, benches/)
        rel_dir = Path(dirpath).as_posix()
        if root == Path("crates"):
            parts = rel_dir.split("/")
            if len(parts) >= 3 and parts[2] != "src":
                dirnames[:] = []
                continue
        dirnames[:] = [d for d in dirnames if d not in ("node_modules", "target", "dist", ".git")]
        for fn in filenames:
            if not fn.endswith((".rs", ".ts", ".tsx")):
                continue
            p = Path(dirpath) / fn
            rel = p.as_posix()
            files[rel] = count_code_lines(p)

ratchet = {}
if ratchet_path.exists():
    for raw in ratchet_path.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        cap_s, rel = line.split(None, 1)
        ratchet[rel] = int(cap_s)

if mode == "update":
    new_ratchet = {}
    errors = []
    for rel, lines in sorted(files.items()):
        lim = limit_for(rel)
        if lines <= lim:
            continue
        if rel in ratchet:
            if lines > ratchet[rel]:
                errors.append(f"  {rel}: grew from {ratchet[rel]} to {lines} lines (ratchet never loosens)")
            else:
                new_ratchet[rel] = lines
        elif not ratchet_path.exists():
            # Initial ratchet creation
            new_ratchet[rel] = lines
        else:
            errors.append(f"  {rel}: {lines} lines exceeds {lim}-line ceiling (new files cannot enter the ratchet)")
    if errors:
        print("file-size ratchet update refused:", file=sys.stderr)
        print("\n".join(errors), file=sys.stderr)
        sys.exit(1)
    header = [
        "# Legacy oversized source files (measured in non-blank, non-comment code lines):",
        f"# each entry may only shrink until it drops under the ceiling ({prod_limit} code LOC",
        f"# production / {test_limit} code LOC test) and is removed. No new file may be added.",
        "# Run: tools/check-file-sizes.sh --update-ratchet",
    ]
    rows = [f"{cap:6d}  {rel}" for rel, cap in sorted(new_ratchet.items(), key=lambda kv: (-kv[1], kv[0]))]
    ratchet_path.write_text("\n".join(header + rows) + "\n", encoding="utf-8")
    print(f"updated {ratchet_path} ({len(new_ratchet)} legacy files tracked)")
    sys.exit(0)

failures = []
stale = []
for rel, lines in sorted(files.items()):
    lim = limit_for(rel)
    if rel in ratchet:
        cap = ratchet[rel]
        if lines > cap:
            failures.append(
                f"  {rel}: {lines} lines exceeds ratcheted ceiling of {cap} (limit {lim}); split it instead of growing it"
            )
    elif lines > lim:
        failures.append(
            f"  {rel}: {lines} lines exceeds {lim}-line ceiling; split into smaller modules"
        )

for rel, cap in sorted(ratchet.items()):
    if rel not in files:
        stale.append(f"  {rel} (deleted/moved)")
    elif files[rel] <= limit_for(rel):
        stale.append(f"  {rel} (now {files[rel]} <= {limit_for(rel)})")

if failures:
    print("file-size gate failed:", file=sys.stderr)
    print("\n".join(failures), file=sys.stderr)
    sys.exit(1)

if stale:
    print("file-size ratchet has stale entries — run `tools/check-file-sizes.sh --update-ratchet`:", file=sys.stderr)
    print("\n".join(stale), file=sys.stderr)
    sys.exit(1)

print(f"file sizes ok ({len(files)} files checked, {len(ratchet)} legacy ratcheted)")
PY
