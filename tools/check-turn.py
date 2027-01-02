#!/usr/bin/env python3
"""Give tools/check.sh its turn on this machine, or say its content already passed.

tools/check.sh runs itself through this; nobody calls it by hand. Every checkout
shares one line per kind of check: `fast`, and `heavy` for --no-corpus and the
full pass, so at most one of each runs. Two never run in one checkout, where the
second would only wait for cargo's lock while holding its turn.

A turn is a file its owner keeps locked, so the system ends it however the owner
dies. The check does not inherit the lock: a compiler cache server started by a
build outlives it, and would hold the turn for good.

A pass is remembered by the content it ran on. A commit, then a push, of what
just passed runs nothing again; one byte of difference runs everything.

    PARCAD_CHECK_AGAIN=1        run it though this content has passed
    PARCAD_CHECK_NOW=1          do not wait for a turn
    PARCAD_CHECK_MAX_MIN=60     minutes before a check that hangs is stopped
    PARCAD_CHECK_SLOW=1         accept a start under `taskpolicy -c utility`
"""
import fcntl
import hashlib
import json
import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import contextmanager
from pathlib import Path

HOME = Path(os.environ.get("PARCAD_CHECK_DIR") or Path.home() / ".cache/parcad/checks")
TURNS = HOME / "turns"
PASSED = HOME / "passed"
HELD = "PARCAD_CHECK_TURN"
MAX_RUN = float(os.environ.get("PARCAD_CHECK_MAX_MIN", "60")) * 60
# The toolchain is part of what passed, but not everything a machine holds is.
PASS_LASTS = 7 * 24 * 3600
# What `taskpolicy -c utility` caps a process at; a normal one shows 31. See docs/DEV_GOTCHAS.md.
UTILITY_PRIORITY = 20
LOOK_EVERY = 0.5
SAY_EVERY = 60

# Read by the fast pass only when edited: see fast_rust_lane in tools/check.sh.
SERVED = ["app/src/dsl.ts", "app/src/dsl", "docs/DSL_GAPS.md", "docs/GOTCHAS.md", "docs/OP_ROADMAP.md", "docs/styles/field-instrument.md"]
# Built in release by the full pass only when edited: see release_lane there.
APP_SHELL = ["app/src-tauri"]
# What each kind of check is contained in, itself included.
COVERED_BY = {
    "fast": ["fast", "fast+served", "no-corpus", "full", "full+app"],
    "fast+served": ["fast+served", "no-corpus", "full", "full+app"],
    "no-corpus": ["no-corpus", "full", "full+app"],
    "full": ["full", "full+app"],
    "full+app": ["full+app"],
}


def say(text):
    print(f"check: {text}", file=sys.stderr, flush=True)


def output_of(*command, **options):
    return subprocess.run(command, capture_output=True, text=True, check=True, **options).stdout.strip()


def held_back():
    """Whether macOS was told to run this below normal priority, which a child cannot undo."""
    if sys.platform != "darwin" or os.environ.get("PARCAD_CHECK_SLOW") == "1":
        return False
    try:
        return int(output_of("ps", "-o", "pri=", "-p", str(os.getpid()))) <= UTILITY_PRIORITY and os.nice(0) == 0
    except (OSError, ValueError, subprocess.CalledProcessError):
        return False


def kind_of(mode):
    def edited(paths):
        return bool(output_of("git", "status", "--porcelain", "--", *paths))

    if mode == "fast" and edited(SERVED):
        return "fast+served"
    if mode == "full" and (os.environ.get("PARCAD_CHECK_APP_RELEASE") == "1" or edited(APP_SHELL)):
        return "full+app"
    return mode


def leave_when_told():
    """Ends this process by an exception, so what it holds is cleared, where a signal would skip that."""
    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, lambda number, _: sys.exit(128 + number))


def files():
    """What `git add -A` would stage, as sorted `mode hash path` lines, with nothing stored.

    `git add` itself writes every new file into the repository's objects: 11 GB a time in a checkout with
    untracked videos. `--info-only` hashes them and stores none. Their index is kept between calls, so git
    reads a new file again only once its size, times or inode changed, as it does for a tracked one.
    """
    indexes = HOME / "new-files"
    indexes.mkdir(parents=True, exist_ok=True)
    clear_old(indexes)
    kept = indexes / hashlib.sha256(os.getcwd().encode()).hexdigest()[:16]

    def git(index, *command, paths=None):
        given = None if paths is None else b"".join(path + b"\0" for path in sorted(paths))
        env = {**os.environ, "GIT_INDEX_FILE": str(index)}
        found = subprocess.run(["git", *command], input=given, env=env, capture_output=True, check=True).stdout
        return [line for line in found.split(b"\0") if line]

    def stage(index, paths):
        git(index, "update-index", "--info-only", "--add", "--remove", "--replace", "-z", "--stdin", paths=paths)

    with tempfile.TemporaryDirectory(dir=indexes) as scratch:
        tracked, new = Path(scratch) / "tracked", Path(scratch) / "new"
        # With its time: an edit in the second the index was written is found by comparing the two.
        shutil.copy2(output_of("git", "rev-parse", "--path-format=absolute", "--git-path", "index"), tracked)
        untracked = {path.rstrip(b"/") for path in git(tracked, "ls-files", "-z", "--others", "--exclude-standard")}
        stage(tracked, set(git(tracked, "ls-files", "-z", "--modified")))
        try:
            shutil.copy2(kept, new)
        except FileNotFoundError:
            git(new, "read-tree", "--empty")
        gone = set(git(new, "ls-files", "-z")) - untracked
        git(new, "update-index", "--force-remove", "-z", "--stdin", paths=gone)
        stage(new, untracked)
        lines = [line for index in (tracked, new) for line in git(index, "ls-files", "-z", "--stage")]
        os.replace(new, kept)
    return b"\0".join(sorted(lines))


def content():
    """A name for every file git would add, and for the tools that read them; None if it cannot be told."""
    try:
        tree = hashlib.sha256(files()).hexdigest()
        # OpenCASCADE's own .gitignore hides a new source from git, so its cache key speaks for it.
        kernel = output_of("tools/occt-cache.sh", "--key") if Path("tools/occt-cache.sh").exists() else ""
        tools = [kernel, output_of("rustc", "-V"), output_of("bun", "--version"), str(shutil.which("cargo-nextest"))]
    except (OSError, subprocess.CalledProcessError):
        return None
    switches = [f"{name}={os.environ.get(name, '')}" for name in ("PARCAD_NO_NEXTEST", "PARCAD_OCCT_PREBUILT", "RUSTFLAGS", "EMSDK")]
    return hashlib.sha256("\n".join([tree, *tools, *switches]).encode()).hexdigest()[:32]


def passed_before(kind, name):
    """The check that covers this one on the same content, and how long ago it passed."""
    if not name or os.environ.get("PARCAD_CHECK_AGAIN") == "1":
        return None
    for covering in COVERED_BY[kind]:
        try:
            age = time.time() - (PASSED / f"{name}.{covering}").stat().st_mtime
        except OSError:
            continue
        if age < PASS_LASTS:
            return covering, age
    return None


def remember(kind, name):
    PASSED.mkdir(parents=True, exist_ok=True)
    (PASSED / f"{name}.{kind}").touch()
    clear_old(PASSED)


def clear_old(folder):
    for old in folder.iterdir():
        try:
            if time.time() - old.stat().st_mtime > PASS_LASTS:
                shutil.rmtree(old) if old.is_dir() else old.unlink()
        except FileNotFoundError:
            continue  # the other line cleared it first


def ago(seconds):
    return f"{seconds:.0f} s" if seconds < 90 else f"{seconds / 60:.0f} min"


@contextmanager
def deciding():
    """One process at a time reads the line and changes it."""
    with open(HOME / "deciding", "a") as mutex:
        fcntl.flock(mutex, fcntl.LOCK_EX)
        yield


class Turn:
    def __init__(self, line, mode):
        TURNS.mkdir(parents=True, exist_ok=True)
        self.about = {
            "line": line,
            "mode": mode,
            "checkout": os.getcwd(),
            "pid": os.getpid(),
            "since": time.time(),
            "running": False,
        }
        self.path = TURNS / f"{time.time_ns()}-{os.getpid()}"
        with deciding():
            self.file = open(self.path, "w")
            fcntl.flock(self.file, fcntl.LOCK_EX)
            self.write()

    def write(self):
        self.file.seek(0)
        self.file.truncate()
        json.dump(self.about, self.file)
        self.file.flush()

    def end(self):
        self.path.unlink(missing_ok=True)
        self.file.close()

    def others(self):
        """Every other turn whose owner is alive, oldest first; a dead one's file is cleared."""
        found = []
        for path in sorted(TURNS.iterdir()):
            if path == self.path:
                continue
            try:
                with open(path) as file:
                    try:
                        fcntl.flock(file, fcntl.LOCK_EX | fcntl.LOCK_NB)
                        path.unlink(missing_ok=True)
                    except BlockingIOError:
                        found.append((path.name, json.load(file)))
            except (OSError, ValueError):
                continue
        return found

    def ahead(self):
        """Who has to finish or start first. Empty: the turn is taken."""
        with deciding():
            others = self.others()
            running = [about for _, about in others if about["running"]]
            busy = {about["checkout"] for about in running}
            blocking = [about for about in running if about["line"] == self.about["line"] or about["checkout"] == self.about["checkout"]]
            blocking += [
                about
                for name, about in others
                # One waiting for its own checkout lets the rest of the line pass.
                if not about["running"] and about["line"] == self.about["line"] and name < self.path.name and about["checkout"] not in busy
            ]
            if not blocking:
                self.about.update(running=True, since=time.time())
                self.write()
            return blocking


def described(about):
    where = Path(about["checkout"]).name
    doing = "running" if about["running"] else "waiting"
    return f"{where} --{about['mode']} ({doing} {ago(time.time() - about['since'])}, pid {about['pid']})"


def wait_for(turn, kind, name):
    """The turn, or the pass another checkout earned on this very content meanwhile."""
    asked_by = os.getppid()
    started = time.time()
    said = None
    told = 0.0
    while True:
        ahead = turn.ahead()
        if not ahead:
            if said:
                say(f"its turn after {ago(time.time() - started)}")
            return None
        already = passed_before(kind, name)
        if already and content() == name:
            return already
        who = [about["pid"] for about in ahead]
        if who != said or time.time() - told > SAY_EVERY:
            say(f"{len(ahead)} ahead: " + "; ".join(described(about) for about in ahead))
            said, told = who, time.time()
        if os.getppid() != asked_by:
            say("whoever asked for this check is gone, so it leaves the line")
            sys.exit(1)
        time.sleep(LOOK_EVERY)


def run(command):
    child = None

    def pass_on(number, _):
        if child:
            child.send_signal(signal.SIGTERM)
        else:
            sys.exit(128 + number)

    for number in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(number, pass_on)
    child = subprocess.Popen(command, env={**os.environ, HELD: "1"})
    try:
        code = child.wait(timeout=MAX_RUN)
    except subprocess.TimeoutExpired:
        say(f"stopped after {ago(MAX_RUN)}, so the line can move. If it was working and not hung, set PARCAD_CHECK_MAX_MIN higher")
        child.terminate()
        try:
            child.wait(timeout=20)
        except subprocess.TimeoutExpired:
            child.kill()
        return 124
    finally:
        leave_when_told()
    return code if code >= 0 else 128 - code


def main():
    mode, command = sys.argv[1], sys.argv[2:]
    leave_when_told()
    if held_back():
        say(
            "started under `taskpolicy`, where the corpus takes 7 times as long. One check runs at a time and leaves"
            " cores free, so run the same command without it (PARCAD_CHECK_SLOW=1 accepts the wait)"
        )
        return 2
    kind, name = kind_of(mode), content()
    already = passed_before(kind, name)
    turn = None
    try:
        if not already and os.environ.get("PARCAD_CHECK_NOW") != "1":
            turn = Turn("fast" if mode == "fast" else "heavy", mode)
            already = wait_for(turn, kind, name)
        if turn and not already:
            # What was edited while waiting is what gets checked, unless it passed meanwhile.
            kind, name = kind_of(mode), content()
            already = passed_before(kind, name)
        if already:
            say(f"this very content passed --{already[0]} {ago(already[1])} ago, nothing to run (PARCAD_CHECK_AGAIN=1 runs it)")
            return 0
        code = run(command)
        # An edit during the run leaves nobody knowing which of the two passed.
        if code == 0 and name and content() == name:
            remember(kind, name)
        return code
    finally:
        if turn:
            turn.end()


if __name__ == "__main__":
    sys.exit(main())
