#!/usr/bin/env python3
"""Put the ten requests in eval/bench/tasks/ to a model over the running parcad.

    eval/bench/run.py RUN --models opencode-go/gpt-6-luna,claude-haiku-5-5 --trials 2
    eval/bench/run.py RUN --tasks phone-stand --models claude-haiku-5-5 --trials 1

Each trial runs in its own directory outside the repository, with only parcad's
tools and no shell, so the transcript is evidence: a model cannot answer by
reading our source. Transcripts, the delivered script, wall-clock and the tool
count are kept; eval/bench/score.py measures what came out.

Two harnesses, because that is what this machine has: `claude -p` for
Anthropic's models and `opencode run` for everything the OpenCode gateway
reaches. Running one model through both is the control that says how much of a
difference is the harness rather than the model.
"""
import argparse
import concurrent.futures as cf
import json
import os
import pathlib
import re
import shutil
import subprocess
import time

HERE = pathlib.Path(__file__).resolve().parent
TOOLS = [
    "read_docs", "list_projects", "read_project", "save_project", "evaluate_part", "edit_part",
    "probe_part", "measure_wall_thickness", "list_entities", "inspect_treatment_target",
    "check_selector", "export_part", "probe_step_export", "check_fit", "get_session",
    "open_project", "set_script", "list_snapshots", "restore_snapshot",
]
# A deny list is wrong by default — every built-in the CLI gains is allowed
# until it is named here (field/README.md, "Why some tools are denied").
DENY = ("Bash,Read,Write,Edit,Grep,Glob,WebFetch,WebSearch,Task,Agent,Skill,Monitor,"
        "NotebookEdit,CronCreate,CronDelete,CronList,RemoteTrigger,TaskCreate,TaskStop,"
        "SendMessage,Artifact,EnterWorktree,ExitWorktree,ExitPlanMode,TodoWrite,KillShell,"
        "BashOutput,Workflow,ListAgents,ListMcpResourcesTool,ReadMcpResourceTool,"
        "ReadMcpResourceDirTool,DesignSync,PushNotification,ScheduleWakeup,ReportFindings")
# ListAgents was the one that mattered: its reply lists every other Claude
# session on the machine by title, and thirteen trials called it and put
# somebody's unrelated work in a transcript meant to be published. Only
# ToolSearch is left, because the CLI defers MCP tools behind it.
TIMEOUT_S = 1800
PREAMBLE = "Use the parcad MCP tools for this.\n\n"


def short(model):
    return re.sub(r"[^a-z0-9]+", "-", model.split("/")[-1].lower()).strip("-")


def prompt_for(task, slug):
    body = (HERE / "tasks" / f"{task}.md").read_text()
    return PREAMBLE + body.replace("{{SLUG}}", slug)


def claude_run(model, cwd, text, url):
    (cwd / "mcp.json").write_text(json.dumps(
        {"mcpServers": {"parcad": {"type": "http", "url": url}}}))
    # No settings at all: a trial must not inherit a CLAUDE.md, a memory
    # directory or a Stop hook. The cwd is already outside the repository, which
    # keeps the project ones out; this keeps the user's out too.
    args = ["claude", "-p", text, "--model", model, "--setting-sources", "",
            "--output-format", "stream-json", "--verbose",
            "--mcp-config", str(cwd / "mcp.json"), "--strict-mcp-config",
            "--allowed-tools", ",".join(f"mcp__parcad__{t}" for t in TOOLS),
            "--disallowed-tools", DENY]
    done = subprocess.run(args, cwd=cwd, capture_output=True, text=True,
                          timeout=TIMEOUT_S, stdin=subprocess.DEVNULL)
    return done.stdout + done.stderr


def gateway_run(model, cwd, text, url):
    """A model the OpenCode gateway reaches, driven by our own tool loop.

    `opencode run` (2.0.29) hangs as soon as any MCP server is in its config —
    a remote one, a dead port and a local stdio command all alike, with nothing
    reaching the socket — so its CLI cannot be the harness. gateway.py is.
    """
    import gateway
    from mcp_client import Parcad
    port = url.rsplit(":", 1)[1].split("/")[0]
    lines, _ = gateway.run(model, text, Parcad(int(port)))
    return "\n".join(json.dumps(line) for line in lines)


def opencode_run(model, cwd, text, url):
    (cwd / "opencode.json").write_text(json.dumps({
        "$schema": "https://opencode.ai/config.json",
        "mcp": {"parcad": {"type": "remote", "url": url, "enabled": True}},
        "permission": {"bash": "deny", "edit": "deny", "webfetch": "deny",
                       "websearch": "deny", "external_directory": "deny"},
    }))
    # OpenCode finds its project from $PWD rather than the process cwd: left as
    # the launcher's, it loads this repository's own opencode.json instead.
    # `--dir` is gone from `opencode run` as of 2.0.29, so PWD is the only pin.
    env = {**os.environ, "PWD": str(cwd)}
    out = ""
    for _ in range(3):
        # --standalone: a private server per trial, so trials do not share one
        # background service's database (and its lock) or its project config.
        done = subprocess.run(["opencode", "run", "--standalone", "--auto", "-m", model,
                               "--format", "json", text],
                              cwd=cwd, env=env, capture_output=True, text=True,
                              timeout=TIMEOUT_S, stdin=subprocess.DEVNULL)
        out = done.stdout + done.stderr
        if "database is locked" not in out or '"type":"tool' in out:
            return out
        time.sleep(5)
    return out


def tool_calls(transcript):
    n = 0
    for line in transcript.splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "assistant":
            n += sum(1 for b in event["message"].get("content", []) if b.get("type") == "tool_use")
        part = event.get("part")
        if isinstance(part, dict) and part.get("type") == "tool":
            n += 1
    return n


def trial(run_dir, model, task, i, url, scratch):
    slug = f"{task}-{short(model)}-{i}"
    out = run_dir / slug
    out.mkdir(parents=True, exist_ok=True)
    cwd = scratch / run_dir.name / slug
    if cwd.exists():
        shutil.rmtree(cwd)
    cwd.mkdir(parents=True)
    text = prompt_for(task, slug)
    (out / "prompt.md").write_text(text)
    harness = "gateway" if "/" in model else "claude"
    t0 = time.time()
    timed_out = False
    try:
        transcript = (gateway_run if harness == "gateway" else claude_run)(model, cwd, text, url)
    except subprocess.TimeoutExpired as e:
        raw = e.stdout or b""
        transcript = raw.decode(errors="replace") if isinstance(raw, bytes) else raw
        timed_out = True
    seconds = round(time.time() - t0)
    (out / "transcript.jsonl").write_text(transcript)
    shutil.rmtree(cwd, ignore_errors=True)
    meta = dict(id=slug, task=task, model=model, harness=harness, trial=i,
                part=slug, seconds=seconds, timed_out=timed_out,
                tool_calls=tool_calls(transcript), transcript_chars=len(transcript))
    (out / "trial.json").write_text(json.dumps(meta, indent=1))
    return meta


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("run")
    ap.add_argument("--models", required=True,
                    help="comma separated; a name with / goes through the gateway loop")
    ap.add_argument("--tasks", default=",".join(sorted(p.stem for p in (HERE / "tasks").glob("*.md"))))
    ap.add_argument("--trials", type=int, default=2)
    ap.add_argument("--jobs", type=int, default=4)
    ap.add_argument("--port", default=os.environ.get("PARCAD_HTTP_PORT", "4242"))
    ap.add_argument("--scratch", default=os.environ.get("TMPDIR", "/tmp") + "/parcad-bench-cwd")
    a = ap.parse_args()
    url = f"http://127.0.0.1:{a.port}/mcp"
    run_dir = HERE / "runs" / a.run
    run_dir.mkdir(parents=True, exist_ok=True)
    scratch = pathlib.Path(a.scratch)
    jobs = [(m, t, i) for t in a.tasks.split(",") for m in a.models.split(",")
            for i in range(1, a.trials + 1)]
    print(f"{len(jobs)} trials at {url}, {a.jobs} at a time -> {run_dir}", flush=True)
    with open(run_dir / "trials.jsonl", "a") as log, cf.ThreadPoolExecutor(a.jobs) as pool:
        futures = {pool.submit(trial, run_dir, m, t, i, url, scratch): (m, t, i) for m, t, i in jobs}
        for future in cf.as_completed(futures):
            try:
                meta = future.result()
            except Exception as e:       # a harness fault is a void trial, never a result
                meta = {"void": f"{type(e).__name__}: {e}", "job": futures[future]}
            log.write(json.dumps(meta) + "\n")
            log.flush()
            print(json.dumps({k: meta.get(k) for k in
                              ("id", "seconds", "tool_calls", "timed_out", "void")}), flush=True)


if __name__ == "__main__":
    main()
