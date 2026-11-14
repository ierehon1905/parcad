#!/usr/bin/env python3
"""One picture per model per part, and the grid they make.

    eval/bench/render.py --run runs/<name>

Every picture is the same MCP call the landing page uses for its renders —
`evaluate_part`, `views: ["iso"]`, `image_size: 768` — on the part as it was
graded, so what the reader sees and what the table counts are the same solid.
A cell's edge is green when the part passed every hidden check and red when it
did not; a part that never built has no picture, and the cell says so.
"""
import argparse
import json
import pathlib
import sys

from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from mcp_client import Parcad, Refused  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
BG = (22, 24, 28)
INK = (238, 241, 245)
DIM = (154, 162, 175)
PASS = (90, 190, 120)
FAIL = (214, 93, 93)
CELL = 240
PAD = 10
LEFT = 180
TOP = 64
FOOT = 30


def font(size, bold=False):
    for name in (("/System/Library/Fonts/SFNSDisplay.ttf" if bold else "/System/Library/Fonts/SFNSText.ttf"),
                 "/System/Library/Fonts/Helvetica.ttc", "/Library/Fonts/Arial.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            continue
    return ImageFont.load_default(size)


def render_one(parcad, project, out, pose=None, section=None):
    """One iso view. A part whose point is hidden inside it, or only visible
    once something moves, says so in its spec and every cell in that row is
    drawn the same way."""
    look = {"views": ["iso"], "image_size": 768}
    if section:
        look["section"] = section
    try:
        if pose:
            built = parcad.call("evaluate_part", script=posed(project, pose), **look)
        else:
            built = parcad.call("evaluate_part", project=project, **look)
    except Refused:
        try:
            built = parcad.call("evaluate_part", project=project, views=["iso"], image_size=768)
        except Refused:
            return None
    views = built.get("views") or []
    if not views or not views[0].get("path"):
        return None
    source = pathlib.Path(views[0]["path"])
    if not source.exists():
        return None
    Image.open(source).convert("RGB").save(out)
    return out


def posed(project, pose):
    """The part with one body moved, for the picture only: a drawer shut inside
    its frame is a featureless box."""
    others = ", ".join(f"{b}: p.{b}" for b in pose["keep"])
    by = ", ".join(str(v) for v in pose["translate"])
    return (f'const p = importPart({json.dumps(project)});\n'
            f'return {{ {others}, {pose["body"]}: p.{pose["body"]}.at({by}) }};\n')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--run", required=True)
    ap.add_argument("--port", type=int, default=None)
    ap.add_argument("--out", default=None)
    a = ap.parse_args()
    run = pathlib.Path(a.run)
    results = json.loads((run / "results.json").read_text())
    shots = run / "renders"
    shots.mkdir(exist_ok=True)
    parcad = Parcad(a.port)
    for spec in (HERE / "specs").glob("*.json"):
        d = json.loads(spec.read_text())
        TITLES[spec.stem] = d["title"]
        if d.get("grid_pose"):
            POSE[spec.stem] = d["grid_pose"]
        if d.get("grid_section"):
            SECTION[spec.stem] = d["grid_section"]

    tasks = sorted({r["task"] for r in results}, key=lambda t: TASK_ORDER.index(t) if t in TASK_ORDER else 99)
    models = sorted({r["model"] for r in results})
    best = {}
    for row in results:                      # one picture per model per part: trial 1
        key = (row["task"], row["model"])
        if key not in best or row["trial"] < best[key]["trial"]:
            best[key] = row
    for (task, model), row in best.items():
        out = shots / f"{row['id']}.png"
        if not out.exists():
            render_one(parcad, f"graded/{row['id']}", out, POSE.get(task), SECTION.get(task))

    for task in tasks:                       # and parcad's own answer, as the first column
        out = shots / f"reference-{task}.png"
        if not out.exists():
            render_one(parcad, f"graded/reference-{task}", out, POSE.get(task), SECTION.get(task))

    columns = ["ParCAD's own"] + models
    footer = ("ParCAD model bench — the first of two trials per model per part, drawn by the same "
              "evaluate_part call; the number is hidden checks passed, a green edge is all of them, "
              "grey means the trial never ran")
    small = font(13)
    width = max(LEFT + len(columns) * (CELL + PAD) + PAD,
                PAD * 2 + int(small.getlength(footer)))
    height = TOP + len(tasks) * (CELL + PAD) + PAD + FOOT
    sheet = Image.new("RGB", (width, height), BG)
    draw = ImageDraw.Draw(sheet)
    head = font(15, bold=True)
    side = font(15, bold=True)
    for i, name in enumerate(columns):
        x = LEFT + i * (CELL + PAD)
        label = name.split("/")[-1]
        draw.text((x + CELL / 2, TOP - 34), label[:26], font=head, fill=INK, anchor="mm")
    for j, task in enumerate(tasks):
        y = TOP + j * (CELL + PAD)
        draw.text((PAD, y + CELL / 2), wrapped(TITLES.get(task, task), side, LEFT - 2 * PAD),
                  font=side, fill=INK, anchor="lm")
        for i, name in enumerate(columns):
            x = LEFT + i * (CELL + PAD)
            if i == 0:
                shot = shots / f"reference-{task}.png"
                edge = PASS
                note = ""
            else:
                row = best.get((task, name))
                shot = shots / f"{row['id']}.png" if row else None
                # A cell with no trial never ran — a rate limit, an outage — and
                # must not read as a part that failed.
                edge = DIM if row is None else (PASS if row["all_passed"] else FAIL)
                note = f"{row['passed']}/{row['total']}" if row else ""
            if shot and shot.exists():
                sheet.paste(Image.open(shot).resize((CELL, CELL), Image.LANCZOS), (x, y))
            else:
                missing = "not run" if (i and best.get((task, name)) is None) else "did not build"
                draw.text((x + CELL / 2, y + CELL / 2), missing, font=small, fill=DIM, anchor="mm")
            draw.rectangle([x, y, x + CELL - 1, y + CELL - 1], outline=edge, width=2)
            if note:
                draw.text((x + CELL - 6, y + CELL - 6), note, font=small, fill=edge, anchor="rs")
    draw.text((PAD, height - 10), footer, font=small, fill=DIM, anchor="ls")
    out = pathlib.Path(a.out) if a.out else run / "grid.png"
    sheet.save(out)
    print(out)


def wrapped(text, f, room):
    """Break on spaces only, so a part's name never splits mid-word."""
    lines, line = [], ""
    for word in text.split():
        trial = f"{line} {word}".strip()
        if line and f.getlength(trial) > room:
            lines.append(line)
            line = word
        else:
            line = trial
    return "\n".join(lines + [line])


TITLES = {}
POSE = {}
SECTION = {}

TASK_ORDER = ["phone-stand", "wall-bracket", "cable-clip", "d-shaft-knob", "drawer-insert",
              "pi-mount", "spool-holder", "nut-pocket", "sliding-drawer", "hinged-box",
              "gear-pair", "coat-hook"]

if __name__ == "__main__":
    main()
