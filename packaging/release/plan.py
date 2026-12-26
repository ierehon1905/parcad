#!/usr/bin/env python3
"""What one run of release.yml has to do, written as the outputs of its first job.

    packaging/release/plan.py --event push --ref refs/tags/v0.0.79 --sha <commit>
    packaging/release/plan.py --built web --sha <commit>    # only the run that built it, or nothing

stage     `build` for a push to main, `release` for a tag, `rehearsal` for a
          run started by hand, `nothing` for a push to main whose commit carries
          a version tag: that tag's own run builds it.
version   the workspace's version.
linux, macos, windows, web
          the run that has already built this very commit there, or empty.
server    the same for the hosted server's image, tested. One main is testing now
          is waited for: it began earlier, so it ends before one begun here.

A tag is refused before anything is built unless it names the workspace's
version, packaging/notes/<version>.md holds its release notes and that version
is not published yet: pushing the tag is what publishes them, once.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys
import time
import tomllib
from datetime import datetime

ROOT = pathlib.Path(__file__).resolve().parents[2]
ARTIFACTS = {
    "linux": "parcad-x86_64-unknown-linux-gnu",
    "macos": "parcad-aarch64-apple-darwin",
    "windows": "parcad-x86_64-pc-windows-msvc",
    "web": "parcad.dev-tested",
    "server": "parcad-server-tested",
}
HOSTED = ".github/workflows/hosted.yml"
BUILT_BY = {".github/workflows/release.yml", ".github/workflows/web.yml", HOSTED}
# Where main's run looks for a tag on its commit; finding one, it leaves the testing to the tag's.
LOOKS_FOR_A_TAG = "Whether main's commit carries a release's tag"


def gh(path: str) -> dict:
    return json.loads(subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True).stdout)


def workspace_version(root: pathlib.Path = ROOT) -> str:
    return tomllib.loads((root / "Cargo.toml").read_text())["workspace"]["package"]["version"]


def release_notes(version: str, root: pathlib.Path = ROOT) -> pathlib.Path:
    return root / "packaging/notes" / f"{version}.md"


def refusal(tag: str, version: str, root: pathlib.Path = ROOT) -> str | None:
    if tag != f"v{version}":
        return f"the tag is {tag} and the workspace is {version}: tag the commit that carries the version"
    notes = release_notes(version, root)
    if not notes.is_file() or not notes.read_text().strip():
        return f"{notes.relative_to(root)} is missing or empty: it is the text the release is published with"
    return None


def published(repo: str, tag: str, run=subprocess.run) -> bool:
    """Whether the release is out; a draft is not. Any answer but yes or 404 stops the run."""
    asked = run(["gh", "api", f"repos/{repo}/releases/tags/{tag}"], capture_output=True, text=True)
    if asked.returncode == 0:
        return True
    if "HTTP 404" in asked.stderr:
        return False
    sys.exit(f"GitHub did not say whether {tag} is published: {asked.stderr.strip()}")


def stage(event: str, ref: str, tagged: bool) -> str:
    if event == "workflow_dispatch":
        return "rehearsal"
    if ref.startswith("refs/tags/"):
        return "release"
    return "nothing" if tagged else "build"


def built(artifacts: list[dict], sha: str, path_of_run) -> str:
    """The newest run whose artifact is this commit's, built by a workflow of ours in this repository.

    A pull request from a fork can upload an artifact of any name, and its commit
    can later be main's, so the repository and the workflow are checked too."""
    for artifact in sorted(artifacts, key=lambda a: a["created_at"], reverse=True):
        run = artifact.get("workflow_run") or {}
        if artifact["expired"] or run.get("head_sha") != sha or run.get("head_repository_id") != run.get("repository_id"):
            continue
        if path_of_run(run["id"]) in BUILT_BY:
            return str(run["id"])
    return ""


def underway(runs: list[dict], sha: str, tagged_at: str, jobs_of) -> dict | None:
    """main's run of hosted.yml on this commit, if it is at work and looked for a tag before there was one."""
    for run in runs:
        ours = run["path"] == HOSTED and run["head_sha"] == sha and run["event"] == "push"
        # Not `in_progress` alone: between two jobs, while the next one waits for a machine, GitHub says `queued`.
        if not ours or run["status"] == "completed":
            continue
        jobs = jobs_of(run["id"])
        # The tag can be there a moment before its run is: main's saw it then, and now waits for this one.
        if any(job["name"] == "image" and job["conclusion"] == "skipped" for job in jobs):
            continue
        looked = [step["completed_at"] for job in jobs for step in job["steps"] if step["name"] == LOOKS_FOR_A_TAG]
        if any(at and datetime.fromisoformat(at) < datetime.fromisoformat(tagged_at) for at in looked):
            return run
    return None


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--event", default="")
    parser.add_argument("--ref", default="")
    parser.add_argument("--built", choices=ARTIFACTS)
    parser.add_argument("--sha", required=True)
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "ierehon1905/parcad"))
    args = parser.parse_args()

    def look(name: str) -> str:
        found = gh(f"repos/{args.repo}/actions/artifacts?per_page=100&name={name}")["artifacts"]
        return built(found, args.sha, lambda run: gh(f"repos/{args.repo}/actions/runs/{run}")["path"])

    if args.built:
        print(look(ARTIFACTS[args.built]))
        return 0
    if not args.event or not args.ref:
        parser.error("--event and --ref say what the run is; without them only --built can be asked")

    version = workspace_version()
    if args.ref.startswith("refs/tags/"):
        why = refusal(args.ref.removeprefix("refs/tags/"), version)
        if why:
            sys.exit(why)
        if published(args.repo, f"v{version}"):
            sys.exit(f"v{version} is published already, and Homebrew carries its checksums: a change needs a new version")
    tags = subprocess.run(
        ["git", "ls-remote", "--tags", "origin", "v*"], cwd=ROOT, check=True, capture_output=True, text=True
    ).stdout
    outputs = {"stage": stage(args.event, args.ref, args.sha in tags), "version": version}
    if outputs["stage"] in ("release", "rehearsal"):
        tagged_at = gh(f"repos/{args.repo}/actions/runs/{os.environ['GITHUB_RUN_ID']}")["created_at"]
        jobs_of = lambda run: gh(f"repos/{args.repo}/actions/runs/{run}/jobs?per_page=50")["jobs"]
        of_main = f"repos/{args.repo}/actions/runs?branch=main&head_sha={args.sha}&per_page=50"
        while underway(gh(of_main)["workflow_runs"], args.sha, tagged_at, jobs_of) and not look(ARTIFACTS["server"]):
            time.sleep(5)
    for platform, name in ARTIFACTS.items():
        outputs[platform] = look(name)

    lines = "".join(f"{key}={value}\n" for key, value in outputs.items())
    print(lines, end="")
    if "GITHUB_OUTPUT" in os.environ:
        with open(os.environ["GITHUB_OUTPUT"], "a") as out:
            out.write(lines)
    return 0


if __name__ == "__main__":
    sys.exit(main())
