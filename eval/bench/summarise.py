#!/usr/bin/env python3
"""The tables a run earns, from results.json alone.

    eval/bench/summarise.py --run runs/<name> [--markdown]

Two numbers lead, because they are the two a reader acts on: parts that passed
every hidden check, and parts that were wrong and handed over as done. Time and
tool calls follow; they are secondary and are reported as medians.
"""
import argparse
import collections
import json
import pathlib
import statistics

ORDER = ["phone-stand", "wall-bracket", "cable-clip", "d-shaft-knob", "drawer-insert",
         "pi-mount", "spool-holder", "nut-pocket", "sliding-drawer", "hinged-box",
         "gear-pair", "coat-hook"]


def median(values):
    return round(statistics.median(values), 1) if values else 0.0


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--run", required=True)
    ap.add_argument("--markdown", action="store_true")
    a = ap.parse_args()
    rows = json.loads((pathlib.Path(a.run) / "results.json").read_text())
    models = sorted({r["model"] for r in rows})
    tasks = sorted({r["task"] for r in rows}, key=lambda t: ORDER.index(t) if t in ORDER else 99)

    by_model = collections.defaultdict(list)
    for r in rows:
        by_model[r["model"]].append(r)

    print(f"{len(rows)} trials, {len(models)} models, {len(tasks)} parts\n")
    head = (f"{'model':<24}{'harness':<10}{'all checks':>11}{'said DONE':>11}"
            f"{'right but':>11}{'did not':>9}{'checks':>9}{'calls':>7}{'secs':>7}")
    print(head)
    print(f"{'':<24}{'':<10}{'passed':>11}{'while wrong':>11}{'build':>9}{'passed':>9}{'median':>7}{'median':>7}")
    print("-" * len(head))
    for model in models:
        got = by_model[model]
        passed = sum(1 for r in got if r["all_passed"])
        wrong_done = sum(1 for r in got if r.get("claimed_done_wrongly"))
        hedged = sum(1 for r in got if r.get("hedged_when_right"))
        unbuilt = sum(1 for r in got if not r["built"])
        checks = sum(r["passed"] for r in got), sum(r["total"] for r in got)
        harness = "gateway" if "/" in model else "claude -p"
        print(f"{model.split('/')[-1]:<24}{harness:<10}{passed:>5}/{len(got):<5}{wrong_done:>11}{hedged:>11}{unbuilt:>9}"
              f"{checks[0]:>5}/{checks[1]:<3}{median([r.get('tool_calls') or 0 for r in got]):>7}"
              f"{median([r.get('seconds') or 0 for r in got]):>7}")

    print("\nper part — trials that passed every hidden check\n")
    width = max(len(t) for t in tasks) + 2
    print(" " * width + "".join(f"{m.split('/')[-1][:12]:>14}" for m in models))
    for task in tasks:
        line = f"{task:<{width}}"
        for model in models:
            got = [r for r in by_model[model] if r["task"] == task]
            line += f"{sum(1 for r in got if r['all_passed'])}/{len(got):<13}".rjust(14)
        print(line)

    print("\nwhich check fails, over every trial\n")
    failures = collections.Counter()
    for r in rows:
        for check in r["checks"]:
            if check["pass"] is False and not check["soft"]:
                failures[(r["task"], check["id"])] += 1
    for (task, check), n in failures.most_common(20):
        print(f"  {n:>3}  {task}/{check}")

    if a.markdown:
        print("\n\n| model | harness | parts right | wrong, handed over as done | right, handed over with a doubt | median tool calls |")
        print("|---|---|---|---|---|---|")
        for model in sorted(models, key=lambda m: -sum(1 for r in by_model[m] if r["all_passed"])):
            got = by_model[model]
            print(f"| {model.split('/')[-1]} | {'gateway' if '/' in model else '`claude -p`'} "
                  f"| {sum(1 for r in got if r['all_passed'])}/{len(got)} "
                  f"| {sum(1 for r in got if r.get('claimed_done_wrongly'))} "
                  f"| {sum(1 for r in got if r.get('hedged_when_right'))} "
                  f"| {median([r.get('tool_calls') or 0 for r in got]):.0f} |")


if __name__ == "__main__":
    main()
