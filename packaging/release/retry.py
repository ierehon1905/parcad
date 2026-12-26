#!/usr/bin/env python3
"""Run a release's missing jobs again when GitHub had no runner to give them.

    packaging/release/retry.py <run id> [--dry-run]

GitHub gives up on a job it finds no machine for after 15 minutes: the job is
`cancelled` with no step run, and its annotation says it was not acquired. That
is retried, up to ATTEMPTS runs in all, and only when every job that did not
pass ended that way. A job that failed at its work, or that a person cancelled,
is for a person. A push to main that a later one has overtaken is left alone:
builds of main take turns, and this one would push the later one out of its turn.

It stays until the run it restarted has ended, and decides again. GitHub does
not say whether a rerun asked for with a workflow's own token announces its end
to `workflow_run`; where it does, the second job of this finds nothing to do.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import time

ATTEMPTS = 6
NO_RUNNER = "was not acquired by Runner"
EVERY_S = 60


def gh(*args: str) -> str:
    return subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout


def patiently(ask, sleep=time.sleep):
    """One request in hours of waiting may fail; the same one failing for five minutes is an answer."""
    for _ in range(5):
        try:
            return ask()
        except subprocess.CalledProcessError as lost:
            print(f"GitHub: {(lost.stderr or '').strip()}", flush=True)
            sleep(EVERY_S)
    return ask()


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


class Run:
    def __init__(self, repo: str, number: str):
        self.repo = repo
        self.number = number

    def state(self) -> dict:
        return json.loads(gh("api", f"repos/{self.repo}/actions/runs/{self.number}"))

    def overtaken(self, state: dict) -> bool:
        on_main = state["event"] == "push" and state["head_branch"] == "main"
        return on_main and json.loads(gh("api", f"repos/{self.repo}/commits/main"))["sha"] != state["head_sha"]

    def jobs(self) -> list[dict]:
        listed = json.loads(gh("api", f"repos/{self.repo}/actions/runs/{self.number}/jobs?filter=latest&per_page=100"))
        jobs = listed["jobs"]
        for job in jobs:
            passed = job["conclusion"] in ("success", "skipped")
            notes = [] if passed else json.loads(gh("api", f"repos/{self.repo}/check-runs/{job['id']}/annotations"))
            job["annotations"] = [note["message"] for note in notes]
        return jobs

    def again(self) -> None:
        gh("run", "rerun", self.number, "--failed", "--repo", self.repo)


def restart(run: Run, attempt: int) -> None:
    # A request that failed may have been carried out all the same.
    if run.state()["run_attempt"] == attempt:
        run.again()


def ended(run: Run, attempt: int, sleep) -> dict:
    """The run's state once `attempt` is over."""
    while True:
        sleep(EVERY_S)
        state = patiently(run.state, sleep)
        if state["run_attempt"] >= attempt and state["status"] == "completed":
            return state


def see_through(run: Run, dry_run: bool = False, sleep=time.sleep) -> None:
    state = patiently(run.state, sleep)
    while True:
        attempt = state["run_attempt"]
        jobs = patiently(run.jobs, sleep)
        overtaken = patiently(lambda: run.overtaken(state), sleep)
        again, why = decide(attempt, jobs, overtaken)
        print(why, flush=True)
        if not again or dry_run:
            return
        patiently(lambda: restart(run, attempt), sleep)
        state = ended(run, attempt + 1, sleep)


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("run")
    parser.add_argument("--repo", default=os.environ.get("GITHUB_REPOSITORY", "ierehon1905/parcad"))
    parser.add_argument("--dry-run", action="store_true", help="say what it would do")
    args = parser.parse_args()
    see_through(Run(args.repo, args.run), args.dry_run)
    return 0


if __name__ == "__main__":
    sys.exit(main())
