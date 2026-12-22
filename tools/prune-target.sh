#!/usr/bin/env bash
# Prune stale Cargo build artifacts so `target/` and worktrees stay bounded.
#
# Cargo hashes every crate by version, feature set and env vars, and never
# deletes superseded `.rlib`, `incremental/` or `build/` directories. Each
# `0.0.x` version bump in Cargo.toml otherwise leaves gigabytes behind.
#
# Usage:
#   tools/prune-target.sh                    # prune artifacts older than 5 days
#   tools/prune-target.sh --days 3           # custom age threshold
#   tools/prune-target.sh --auto 12          # only prune if target/ exceeds 12 GB
#   tools/prune-target.sh --worktrees        # also clear target/ in idle worktrees
#   tools/prune-target.sh --dry-run          # show what would be removed
set -euo pipefail
cd "$(dirname "$0")/.."

days=5
auto_gb=0
dry_run=0
clean_worktrees=0

while [ $# -gt 0 ]; do
  case "$1" in
    --days) days="${2:?--days needs a number}"; shift 2 ;;
    --auto) auto_gb="${2:-12}"; shift; [ $# -gt 0 ] && [[ "$1" =~ ^[0-9]+$ ]] && { auto_gb="$1"; shift; } ;;
    --worktrees) clean_worktrees=1; shift ;;
    --dry-run) dry_run=1; shift ;;
    -h|--help)
      sed -n '2,14p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) echo "unknown option: $1 (try --help)" >&2; exit 2 ;;
  esac
done

target="${CARGO_TARGET_DIR:-target}"
[ -d "$target" ] || exit 0

if [ "$auto_gb" -gt 0 ]; then
  # du fails when a build running beside this removes a file under it.
  kb=$({ du -sk "$target" 2>/dev/null || true; } | awk '{print $1}')
  limit_kb=$((auto_gb * 1024 * 1024))
  if [ "${kb:-0}" -lt "$limit_kb" ]; then
    exit 0
  fi
  echo "prune-target: $target is $((kb / 1024 / 1024)) GB (>= ${auto_gb} GB cap); pruning stale hashes..."
fi

python3 - "$target" "$days" "$dry_run" <<'PY'
import os
import re
import shutil
import sys
import time
from collections import defaultdict
from pathlib import Path

target = Path(sys.argv[1])
days = float(sys.argv[2])
dry_run = sys.argv[3] == "1"
cutoff = time.time() - days * 86400.0

freed = 0
removed = 0

def dir_size(p: Path) -> int:
    total = 0
    if p.is_symlink() or p.is_file():
        try:
            return p.lstat().st_size
        except OSError:
            return 0
    for root, _, files in os.walk(p):
        for f in files:
            try:
                total += os.lstat(os.path.join(root, f)).st_size
            except OSError:
                pass
    return total

def rm(p: Path):
    global freed, removed
    sz = dir_size(p)
    freed += sz
    removed += 1
    if dry_run:
        return
    try:
        if p.is_dir() and not p.is_symlink():
            shutil.rmtree(p, ignore_errors=True)
        else:
            p.unlink(missing_ok=True)
    except OSError:
        pass

def latest_mtime(p: Path) -> float:
    try:
        mt = p.stat().st_mtime
    except OSError:
        return 0.0
    if p.is_dir():
        try:
            for entry in os.scandir(p):
                try:
                    mt = max(mt, entry.stat(follow_symlinks=False).st_mtime)
                except OSError:
                    pass
        except OSError:
            pass
    return mt

# 1. incremental/<crate>-<hash>: the newest stays, an older one goes past the cutoff.
inc_re = re.compile(r"^(.+)-([0-9a-z]{10,})$")
# 2. deps/<stem>-<16hex>.<ext>: the same, per (stem, ext), our own crates only.
dep_re = re.compile(r"^(.+)-([0-9a-f]{16})(\..+)?$")
# 3. build/<crate>-<16hex>: the same, script binaries apart from their out dirs.
bld_re = re.compile(r"^(.+)-([0-9a-f]{16})$")

# Only this workspace's own crates leave an output behind at every version bump. A
# third-party crate can have two hashes in use at once, and cargo never touches one it reuses.
OURS = ("parcad", "libparcad", "opencascade", "libopencascade", "occt", "libocct")

profiles = [p for p in target.iterdir() if p.is_dir() and p.name in ("debug", "iterate", "release", "wasm-check")]

for prof in profiles:
    inc = prof / "incremental"
    if inc.is_dir():
        groups = defaultdict(list)
        for entry in inc.iterdir():
            if not entry.is_dir():
                continue
            m = inc_re.match(entry.name)
            stem = m.group(1) if m else entry.name
            groups[stem].append((latest_mtime(entry), entry))
        for stem, items in groups.items():
            items.sort(reverse=True)
            for idx, (mt, entry) in enumerate(items):
                if idx >= 1 and mt < cutoff:
                    rm(entry)

    deps = prof / "deps"
    if deps.is_dir():
        groups = defaultdict(list)
        for entry in deps.iterdir():
            m = dep_re.match(entry.name)
            if not m:
                continue
            stem, _hash, ext = m.group(1), m.group(2), m.group(3) or ""
            if not stem.startswith(OURS):
                continue
            try:
                mt = entry.lstat().st_mtime
            except OSError:
                continue
            groups[(stem, ext)].append((mt, entry))
        for _key, items in groups.items():
            items.sort(reverse=True)
            for idx, (mt, entry) in enumerate(items):
                if idx >= 1 and mt < cutoff:
                    rm(entry)

    bld = prof / "build"
    if bld.is_dir():
        groups = defaultdict(list)
        for entry in bld.iterdir():
            if not entry.is_dir():
                continue
            m = bld_re.match(entry.name)
            if not m:
                continue
            stem = m.group(1)
            if not stem.startswith(OURS):
                continue
            kind = "out" if (entry / "out").is_dir() else "script"
            groups[(stem, kind)].append((latest_mtime(entry), entry))
        for _key, items in groups.items():
            items.sort(reverse=True)
            for idx, (mt, entry) in enumerate(items):
                if idx >= 1 and mt < cutoff:
                    rm(entry)

verb = "would free" if dry_run else "freed"
print(f"prune-target: {verb} {freed / (1024**3):.2f} GB ({removed} stale entries in {target})")
PY

if [ "$clean_worktrees" = 1 ] && [ -d .claude/worktrees ]; then
  # A host started hours ago changes nothing in target/ but still needs its worker.
  running=$(lsof -d txt -Fn 2>/dev/null | sed -n 's/^n//p' || true)
  for wt in .claude/worktrees/*; do
    [ -d "$wt/target" ] || continue
    if grep -qF "$PWD/$wt/target/" <<<"$running"; then
      echo "prune-target: skipping $wt/target, a program is running from it"
      continue
    fi
    # Skip if something modified target/ in the last hour.
    if [ -n "$(find "$wt/target" -maxdepth 3 -mmin -60 2>/dev/null | head -1)" ]; then
      echo "prune-target: skipping active worktree $wt/target"
      continue
    fi
    sz=$(du -sh "$wt/target" 2>/dev/null | awk '{print $1}')
    if [ "$dry_run" = 1 ]; then
      echo "prune-target: would remove $wt/target ($sz)"
    else
      echo "prune-target: removing $wt/target ($sz)"
      rm -rf "$wt/target" || true
    fi
  done
fi
