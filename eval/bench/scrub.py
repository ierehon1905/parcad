#!/usr/bin/env python3
"""Make a run publishable: the evidence, without the machine it ran on.

    eval/bench/scrub.py --run eval/bench/runs/main --out eval/bench/runs/main-public

A transcript is the artefact a benchmark stands on, so this copies rather than
edits, changes nothing a reader would check a part against, and says in place
where it removed something.

Two things in a Claude Code transcript are not about the benchmark:

  * the machine — the home directory, the temp folder's name, socket paths, and
    the init event's inventory of every tool, skill and plugin installed;
  * what the trial could see of its neighbours. Thirteen trials called
    `ListAgents`, whose reply lists every other Claude session running on the
    machine, by title. That is somebody's other work and it has no business in
    a benchmark's transcripts. The call stays visible; its reply does not.

The deny list in run.py now blocks those tools, so a fresh run has nothing to
scrub. This exists for the runs made before it did.
"""
import argparse
import json
import pathlib
import re
import shutil
import tempfile

# Tool replies that are about the machine rather than the part.
WITHHELD = {"ListAgents", "ListMcpResourcesTool", "ReadMcpResourceTool", "ReadMcpResourceDirTool"}
NOTE = ("[removed before publishing: this reply listed other Claude sessions running on "
        "the machine at the time, which is unrelated work. The call is left in place.]")

# init carries an inventory of the machine. Keep what describes the trial.
INIT_KEEP = {"type", "subtype", "session_id", "cwd", "model", "mcp_servers", "permissionMode",
             "apiKeySource", "claude_code_version", "output_style", "fast_mode_state"}


def replacements():
    home = str(pathlib.Path.home())
    tmp = str(pathlib.Path(tempfile.gettempdir()).resolve())
    token = re.search(r"folders/\w+/(\w+)/T", tmp)
    out = [(re.escape(home), "/Users/u"),
           (re.escape(tmp.rstrip("/")), "/tmp"),
           (r"/tmp/cc-socks/\d+\.sock", "/tmp/cc-socks/<pid>.sock"),
           (r"/private/tmp/claude-\d+", "/tmp/claude")]
    if token:                      # the same folder, flattened into a directory name
        out.append((re.escape(token.group(1)), "tmpdir"))
    out.append((re.escape(home.replace("/", "-")), "-Users-u"))
    return [(re.compile(a), b) for a, b in out]


def scrub_text(text, rules):
    for pattern, with_ in rules:
        text = pattern.sub(with_, text)
    return text


def scrub_event(event, withheld_ids):
    if event.get("type") == "system" and event.get("subtype") == "init":
        kept = {k: v for k, v in event.items() if k in INIT_KEEP}
        kept["removed_for_publishing"] = sorted(set(event) - INIT_KEEP)
        return kept
    if event.get("type") == "assistant":
        for block in event.get("message", {}).get("content", []):
            if block.get("type") == "tool_use" and block.get("name") in WITHHELD:
                withheld_ids.add(block.get("id"))
    if event.get("type") == "user":
        hit = False
        for block in event.get("message", {}).get("content", []) or []:
            if block.get("type") == "tool_result" and block.get("tool_use_id") in withheld_ids:
                block["content"] = NOTE
                hit = True
        # The same event repeats the raw reply outside the message, in
        # `tool_use_result`; replacing only the block leaves the text in place.
        if hit:
            event["tool_use_result"] = NOTE
            event.pop("tool_result_meta", None)
    return event


def scrub_transcript(source, target, rules):
    withheld, lines = set(), []
    for line in source.read_text(errors="replace").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            lines.append(scrub_text(line, rules))
            continue
        lines.append(scrub_text(json.dumps(scrub_event(event, withheld), ensure_ascii=False), rules))
    target.write_text("\n".join(lines) + "\n")
    return len(withheld)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--run", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    run, out = pathlib.Path(a.run), pathlib.Path(a.out)
    if out.exists():
        shutil.rmtree(out)
    rules = replacements()
    trials = withheld = 0
    for trial in sorted(p.parent for p in run.glob("*/trial.json")):
        here = out / trial.name
        here.mkdir(parents=True)
        for file in sorted(trial.iterdir()):
            if file.name == "transcript.jsonl":
                withheld += scrub_transcript(file, here / file.name, rules)
            elif file.suffix in (".json", ".js", ".md"):
                (here / file.name).write_text(scrub_text(file.read_text(errors="replace"), rules))
            else:
                shutil.copy(file, here / file.name)
        trials += 1
    for extra in ("results.json", "grid.png"):
        if (run / extra).exists():
            if extra.endswith(".json"):
                (out / extra).write_text(scrub_text((run / extra).read_text(errors="replace"), rules))
            else:
                shutil.copy(run / extra, out / extra)
    print(f"{trials} trials -> {out}; {withheld} tool replies withheld")


if __name__ == "__main__":
    main()
