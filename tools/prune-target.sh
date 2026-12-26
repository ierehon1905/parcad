#!/usr/bin/env bash
# Remove build output that no next build can use, and nothing else.
#
# Cargo hashes every crate by version, feature set and env vars, and never
# deletes what it superseded, so each `0.0.x` bump leaves gigabytes behind.
#
# The rule that keeps this from deleting what the next build makes again: size
# alone never removes anything. A build goes when its version is neither the one
# in Cargo.toml nor the one built before it. A target/ still over the cap after
# that is reported, not cut.
#
# Usage:
#   tools/prune-target.sh                    # this checkout: dead versions, and spare copies older than 5 days
#   tools/prune-target.sh --days 3           # another age for the spare copies
#   tools/prune-target.sh --auto 12          # what the gate runs: dead versions only, a word when over
#                                            # 12 GB, and once an hour the worktrees and Bun's leftovers
#   tools/prune-target.sh --worktrees        # also clear target/ in every idle worktree now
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
      sed -n '2,18p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *) echo "unknown option: $1 (try --help)" >&2; exit 2 ;;
  esac
done

exec python3 - "${CARGO_TARGET_DIR:-target}" "$days" "$auto_gb" "$dry_run" "$clean_worktrees" <<'PY'
import bisect
import os
import re
import shutil
import subprocess
import sys
import tempfile
import time
from collections import defaultdict
from pathlib import Path

GB = 1024**3
HOUR = 3600.0
DAY = 24 * HOUR

# A build may be under way: nothing this young is touched.
GRACE = HOUR
# Removing a whole target/ costs its owner one full build, so at most one per this long.
WORKTREE_IDLE = 2 * DAY
WORKTREE_IDLE_ASKED = HOUR
SWEEP_EVERY = HOUR
BUN_LEFTOVER_AGE = 2 * DAY

main_target = Path(sys.argv[1])
spare_age = float(sys.argv[2]) * DAY
cap_gb = int(sys.argv[3])
dry_run = sys.argv[4] == "1"
asked_for_worktrees = sys.argv[5] == "1"
now = time.time()

HASHED = re.compile(r"^(.+)-([0-9a-f]{16})(\..+)?$")
INCREMENTAL = re.compile(r"^(.+)-([0-9a-z]{10,})$")
STAMP = re.compile(r"^# env-dep:CARGO_PKG_VERSION=(\S+)", re.M)
# Our crates took the release's version until 2026-12-24, and a branch from before still does.
# Now a build outlives a bump and its age says nothing, so it is dead only by a version it
# recorded, or as one of these, the programs that recorded one, by every name cargo gives them.
RELEASED = {"parcad", "parcad-cli", "parcad-app", "parcad_app", "parcad_app_lib", "libparcad_app_lib"}
VERSIONED = ("parcad", "libparcad")
# Third-party crates can have two hashes in use at once, so only ours are ever spare.
OURS = VERSIONED + ("opencascade", "libopencascade", "occt", "libocct")
# What bun names a package while unpacking it, left behind when the command is stopped.
BUN_LEFTOVER = re.compile(r"^\.[0-9a-f]{16}-[0-9A-F]{8}\..+$")


def size_of(path):
    if path.is_symlink() or not path.is_dir():
        try:
            return path.lstat().st_blocks * 512
        except OSError:
            return 0
    total = 0
    for root, _, files in os.walk(path):
        for name in files:
            try:
                total += os.lstat(os.path.join(root, name)).st_blocks * 512
            except OSError:
                pass
    return total


def remove(path):
    """What removing it frees, in bytes."""
    size = size_of(path)
    if not dry_run:
        if path.is_dir() and not path.is_symlink():
            shutil.rmtree(path, ignore_errors=True)
        else:
            try:
                path.unlink(missing_ok=True)
            except OSError:
                pass
    return size


def built_at(path):
    try:
        newest = path.lstat().st_mtime
        if path.is_dir() and not path.is_symlink():
            for entry in os.scandir(path):
                newest = max(newest, entry.stat(follow_symlinks=False).st_mtime)
        return newest
    except OSError:
        # Gone, or being written: young enough to be left alone.
        return now


def listed(folder):
    try:
        return list(folder.iterdir())
    except OSError:
        return []


def profiles_of(target):
    """Every folder cargo builds a profile in, target/<profile> or target/<name>/<triple>/<profile>."""
    for pattern in ("*", "*/*", "*/*/*"):
        for profile in target.glob(pattern):
            # Rust 1.97 kept .fingerprint/; 1.101 keeps build/<package>/<hash>/fingerprint/.
            if (profile / ".fingerprint").is_dir() or next(profile.glob("build/*/*/fingerprint"), None):
                yield profile


class Unit:
    """One build of one crate, in the folder of its own that cargo 1.101 gives it."""

    def __init__(self, folder):
        self.folder = folder
        self.crate = folder.parent.name
        self.hash = folder.name
        # lib-parcad_host, test-lib-parcad_host, run-build-script-..: what of the crate this is.
        self.kind = next((entry.stem for entry in listed(folder / "fingerprint") if entry.suffix == ".json"), None)
        self.built_at = max((built_at(folder / part) for part in ("fingerprint", "out") if (folder / part).is_dir()), default=now)


def units_of(profile):
    return [Unit(marker.parent) for marker in profile.glob("build/*/*/fingerprint")]


def workspace_version(checkout):
    try:
        found = re.search(r'^version = "([^"]+)"', (checkout / "Cargo.toml").read_text(), re.M)
    except OSError:
        return None
    return found[1] if found else None


class Timeline:
    """Which version was being built when, from the builds that recorded theirs."""

    def __init__(self, deps, units, current):
        stamped = []
        self.version_of = {}
        self.unit_built_at = {unit.hash: unit.built_at for unit in units}
        notes = []
        for entry in deps:
            name = HASHED.match(entry.name)
            if entry.suffix == ".d" and name and entry.name.startswith(VERSIONED):
                notes.append((entry, name[2]))
        for unit in units:
            if unit.crate.startswith(VERSIONED):
                notes += [(entry, unit.hash) for entry in listed(unit.folder / "out") if entry.suffix == ".d"]
        for entry, unit in notes:
            try:
                stamp = STAMP.search(entry.read_text(errors="replace"))
                at = entry.stat().st_mtime
            except OSError:
                continue
            self.unit_built_at[unit] = at
            if stamp:
                self.version_of[unit] = stamp[1]
                stamped.append((at, stamp[1]))
        stamped.sort()
        self.times = [at for at, _ in stamped]
        self.versions = [version for _, version in stamped]
        others = [version for version in self.versions if version != current]
        # The version built last before this one stays, so going between two branches rebuilds neither.
        self.kept = {current, *others[-1:]}

    def is_dead(self, entry, crate, unit=None):
        # One time for every file of a unit, or it could lose some and keep the rest.
        at = self.unit_built_at.get(unit) or built_at(entry)
        if now - at < GRACE or not self.times:
            return False
        if unit in self.version_of:
            return self.version_of[unit] not in self.kept
        if crate not in RELEASED:
            return False
        # A crate that never reads its version is dead only between two builds that are.
        after = bisect.bisect_left(self.times, at)
        around = self.versions[max(after - 1, 0) : after + 1]
        return all(version not in self.kept for version in around)


def prune_dead_versions(target, version):
    freed = 0
    for profile in profiles_of(target):
        deps = listed(profile / "deps")
        units = units_of(profile)
        timeline = Timeline(deps, units, version)
        for unit in units:
            if unit.crate.startswith(VERSIONED) and timeline.is_dead(unit.folder, unit.crate, unit.hash):
                freed += remove(unit.folder)
        for entry in deps + listed(profile / ".fingerprint") + listed(profile / "build"):
            name = HASHED.match(entry.name)
            if name and entry.name.startswith(VERSIONED) and timeline.is_dead(entry, name[1], name[2]):
                freed += remove(entry)
        for entry in listed(profile / "incremental"):
            name = INCREMENTAL.match(entry.name)
            if name and timeline.is_dead(entry, name[1]):
                freed += remove(entry)
    return freed


def prune_spares(target):
    """Every copy of one of our crates but the newest, once it is older than the age asked for."""
    freed = 0
    for profile in profiles_of(target):
        copies = defaultdict(list)
        for unit in units_of(profile):
            if unit.crate.startswith(OURS):
                copies["unit", unit.crate, unit.kind].append((unit.built_at, unit.folder))
        for entry in listed(profile / "incremental"):
            name = INCREMENTAL.match(entry.name)
            if name:
                copies["incremental", name[1]].append((built_at(entry), entry))
        for entry in listed(profile / "deps"):
            name = HASHED.match(entry.name)
            if name and name[1].startswith(OURS):
                copies["deps", name[1], name[3]].append((built_at(entry), entry))
        for entry in listed(profile / "build"):
            name = HASHED.match(entry.name)
            if name and name[1].startswith(OURS):
                copies["build", name[1], (entry / "out").is_dir()].append((built_at(entry), entry))
        for found in copies.values():
            found.sort(key=lambda copy: copy[0], reverse=True)
            for at, entry in found[1:]:
                if now - at > spare_age:
                    freed += remove(entry)
    return freed


def last_build(target):
    """When cargo last built anything here."""
    newest = target.stat().st_mtime
    for profile in profiles_of(target):
        for folder in (profile, profile / "deps", profile / ".fingerprint", profile / "incremental"):
            if folder.is_dir():
                newest = max(newest, folder.stat().st_mtime)
        for entry in listed(profile / "incremental"):
            newest = max(newest, built_at(entry))
        for unit in units_of(profile):
            newest = max(newest, unit.built_at)
    return newest


def running_programs():
    """A host started days ago changes nothing in target/ but still needs its worker."""
    try:
        asked = subprocess.run(["lsof", "-d", "txt", "-Fn"], capture_output=True, text=True, errors="replace")
    except OSError:
        return None
    return asked.stdout or None


def say(freed, what):
    if freed >= GB / 200:
        print(f"prune-target: {'would free' if dry_run else 'freed'} {freed / GB:.2f} GB, {what}")


def prune_worktrees(idle_for):
    running = running_programs()
    if running is None:
        print("prune-target: kept every worktree's target/, lsof cannot say what runs from them")
        return
    for checkout in listed(Path(".claude/worktrees")):
        target = checkout / "target"
        if target.is_symlink() or not target.is_dir():
            continue
        idle = now - last_build(target)
        if idle > idle_for:
            if f"{target.resolve()}/" in running:
                print(f"prune-target: kept {target}, a program is running from it")
            else:
                say(remove(target), f"all of {target}: nothing was built there for {idle / HOUR:.0f} h")
                continue
        version = workspace_version(checkout)
        if version:
            say(prune_dead_versions(target, version), f"versions past in {target}")


def prune_bun_leftovers():
    freed = 0
    for entry in listed(Path(tempfile.gettempdir())):
        if BUN_LEFTOVER.match(entry.name) and entry.is_dir() and now - entry.lstat().st_mtime > BUN_LEFTOVER_AGE:
            freed += remove(entry)
    say(freed, "packages bun left half-installed")


def sweep_is_due():
    stamp = main_target / ".swept"
    if stamp.exists() and now - stamp.stat().st_mtime < SWEEP_EVERY:
        return False
    if not dry_run:
        stamp.touch()
    return True


if main_target.is_dir():
    freed = 0
    version = workspace_version(Path("."))
    if version:
        freed = prune_dead_versions(main_target, version)
        say(freed, f"versions past in {main_target}")
    size = size_of(main_target) - (freed if dry_run else 0)
    # Cargo does not date a build it reuses, so an old spare may be in use: only a run by hand takes them.
    if not cap_gb:
        say(prune_spares(main_target), f"spare copies in {main_target}")
    elif size > cap_gb * GB:
        print(f"prune-target: {main_target} is {size / GB:.0f} GB, over {cap_gb}; what is left is this version, the last one and third-party crates")

if asked_for_worktrees:
    prune_worktrees(WORKTREE_IDLE_ASKED)
    prune_bun_leftovers()
elif cap_gb and main_target.is_dir() and sweep_is_due():
    prune_worktrees(WORKTREE_IDLE)
    prune_bun_leftovers()
PY
