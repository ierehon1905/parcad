#!/usr/bin/env python3
"""Refuse to deploy a site that would undo what parcad.dev carries already.

    packaging/release/deployed.py --sha <commit to deploy>

Between releases the site is deployed by hand from a branch, and a tag cut from
an older commit would put it back without a word. A commit counts as carried
when the one to deploy has it, or has one of the same title: such a branch is
made of cherry-picks, and one adapted on the way is the same change with
another patch. A commit that touches only NOT_THE_SITE undoes nothing.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

ENVIRONMENT = "parcad.dev"
# Read by tests and by GitHub, never by what is deployed.
NOT_THE_SITE = ("eval/", "field/", ".github/")


def gh(path: str):
    return json.loads(subprocess.run(["gh", "api", path], check=True, capture_output=True, text=True).stdout)


def live(deployments: list[dict], states_of) -> str | None:
    """The commit of the newest deployment that succeeded; the job asking has one of its own, unfinished."""
    for deployment in deployments:
        if "success" in states_of(deployment["id"]):
            return deployment["sha"]
    return None


def undone(only_live: list[dict], only_new: list[dict], files_of) -> list[str]:
    def title(commit: dict) -> str:
        return commit["commit"]["message"].splitlines()[0]

    carried = {title(commit) for commit in only_new}
    return [
        f"{commit['sha'][:8]} {title(commit)}"
        for commit in only_live
        if len(commit["parents"]) < 2 and title(commit) not in carried
        and not all(file.startswith(NOT_THE_SITE) for file in files_of(commit["sha"]))
    ]


def commits(repo: str, base: str, head: str) -> list[dict]:
    """What `head` has and `base` has not, all pages of it."""
    found: list[dict] = []
    page = 1
    while True:
        reply = gh(f"repos/{repo}/compare/{base}...{head}?per_page=100&page={page}")
        found += reply["commits"]
        if len(found) >= reply["total_commits"] or not reply["commits"]:
            return found
        page += 1


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--sha", required=True)
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "ierehon1905/parcad"))
    args = parser.parse_args()

    where = f"repos/{args.repo}/deployments"
    deployed = live(
        gh(f"{where}?environment={ENVIRONMENT}&per_page=30"),
        lambda number: [status["state"] for status in gh(f"{where}/{number}/statuses")],
    )
    if deployed is None:
        print(f"nothing has been deployed to {ENVIRONMENT}")
        return 0
    lost = undone(
        commits(args.repo, args.sha, deployed),
        commits(args.repo, deployed, args.sha),
        lambda sha: [file["filename"] for file in gh(f"repos/{args.repo}/commits/{sha}")["files"]],
    )
    if lost:
        sys.exit(
            f"{ENVIRONMENT} runs {deployed[:8]}, and deploying {args.sha[:8]} would undo:\n  "
            + "\n  ".join(lost)
            + "\nRelease a commit that has them, or undo them on purpose: gh workflow run web.yml --ref <tag>"
        )
    print(f"{args.sha[:8]} has everything {ENVIRONMENT} runs now ({deployed[:8]})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
