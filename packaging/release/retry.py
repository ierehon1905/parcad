#!/usr/bin/env python3
"""Run a release's missing jobs again when GitHub had no runner to give them.

    packaging/release/retry.py <run id> [--dry-run]

GitHub gives up on a job it finds no machine for after 15 minutes: the job is
`cancelled` with no step run, and its annotation says it was not acquired. That
is retried, up to ATTEMPTS runs in all, and only when every job that did not
pass ended that way. A job that failed at its work, or that a person cancelled,
is for a person. A push to main that a later one has overtaken is left alone:
builds of main take turns, and this one would push the later one out of its turn.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys

ATTEMPTS = 6
NO_RUNNER = "was not acquired by Runner"


def gh(*args: str) -> str:
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout


def never_ran(job: dict) -> bool:
    return not job["steps"] and any(NO_RUNNER in said for said in job["annotations"])


def decide(attempt: int, jobs: list[dict], overtaken: bool = False) -> tuple[bool, str]:
    missing = [job for job in jobs if job["conclusion"] not in ("success", "skipped")]
    if not missing:
        return False, "no job is missing"
    others = [job["name"] for job in missing if not never_ran(job)]
    if others:
        return False, f"for a person: {', '.join(others)}"
    names = ", ".join(job["name"] for job in missing)
    if overtaken:
        return False, f"no runner for {names}, and main has moved on: the later push is built instead"
    if attempt >= ATTEMPTS:
        return False, f"no runner for {names} in {attempt} attempts; run it again by hand when GitHub has one"
    return True, f"no runner for {names}: attempt {attempt + 1} of {ATTEMPTS}"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("run")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "ierehon1905/parcad"))
    parser.add_argument("--dry-run", action="store_true")
    args = parser.parse_args()

    where = f"repos/{args.repo}/actions/runs/{args.run}"
    run = json.loads(gh("api", where))
    on_main = run["event"] == "push" and run["head_branch"] == "main"
    overtaken = on_main and json.loads(gh("api", f"repos/{args.repo}/commits/main"))["sha"] != run["head_sha"]
    jobs = json.loads(gh("api", f"{where}/jobs?filter=latest&per_page=100"))["jobs"]
    for job in jobs:
        passed = job["conclusion"] in ("success", "skipped")
        job["annotations"] = [] if passed else [
            note["message"] for note in json.loads(gh("api", f"repos/{args.repo}/check-runs/{job['id']}/annotations"))
        ]
    again, why = decide(run["run_attempt"], jobs, overtaken)
    print(why)
    if again and not args.dry_run:
        gh("run", "rerun", args.run, "--failed", "--repo", args.repo)
    return 0


if __name__ == "__main__":
    sys.exit(main())
