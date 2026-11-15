#!/usr/bin/env python3
"""Measure whatever part a trial produced, against a spec the model never saw.

    eval/bench/score.py --script eval/bench/reference/phone-stand.js --spec phone-stand
    eval/bench/score.py --trial <rundir>/<trial>
    eval/bench/score.py --run <rundir>            # every trial, and results.json

Nothing here reads the model's own `checks`: the script is saved under a name
of ours and every number comes back from parcad's tools run on the solid that
came out. A model that writes a weak check cannot score with it, and one that
writes none is not punished for it either.
"""
import argparse
import json
import math
import os
import pathlib
import re
import sys
import time

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
from mcp_client import Parcad, Refused  # noqa: E402

HERE = pathlib.Path(__file__).resolve().parent
AXES = {"x": 0, "y": 1, "z": 2}
# Where export_part writes. PARCAD_EXPORT_DIR names it; the reply's absolute
# path is deliberately not kept, so the exported file is fetched from here.
EXPORTS = pathlib.Path(os.environ.get("PARCAD_EXPORT_DIR", ""))


# ---------------------------------------------------------------- the part

def script_of_trial(trial: pathlib.Path, parcad: Parcad, slug: str):
    """The part a trial delivered, read from the transcript and nothing else.

    The last script the model sent to save_project is what it delivered; with
    nothing saved — the door refuses a part that fails its own checks — the
    last script it sent to any build tool is, so a refused part is measured
    rather than scored as nothing.

    This used to ask the server for the saved project first. That makes a
    score depend on a folder outside the run: delete it and the scorer quietly
    measures an earlier script from the same transcript, which is how eight
    phone stands came to be re-scored against parts their models had already
    moved on from. The transcript is the artefact; it travels with the run.
    """
    saved = last = None
    edits = []
    for call in tool_calls(trial / "transcript.jsonl"):
        name = call["name"]
        script = call["arguments"].get("script")
        if isinstance(script, str) and "return" in script:
            last = script
            if name.endswith("save_project"):
                saved, edits = script, []
            continue
        # edit_part writes the project too, and carries its change as
        # { old, new } rather than as a script: replay them onto the saved
        # text or the reconstruction stops at the last whole script sent.
        if name.endswith("edit_part") and call["arguments"].get("edits"):
            edits.extend(call["arguments"]["edits"])
    if saved:
        for edit in edits:
            before, after = edit.get("old"), edit.get("new")
            if isinstance(before, str) and isinstance(after, str) and before in saved:
                saved = saved.replace(before, after, 1)
        return saved, "saved"
    return last, ("built" if last else "none")


def tool_calls(path: pathlib.Path):
    """Every parcad tool call in a transcript, in order, whichever CLI wrote it."""
    if not path.exists():
        return
    for line in path.read_text(errors="replace").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "assistant":
            for block in event.get("message", {}).get("content", []):
                if block.get("type") == "tool_use":
                    yield {"name": block.get("name", ""), "arguments": block.get("input") or {}}
        part = event.get("part")
        if isinstance(part, dict) and part.get("type") == "tool":
            state = part.get("state") or {}
            yield {"name": part.get("tool", ""), "arguments": state.get("input") or {}}


def final_text(path: pathlib.Path):
    text = ""
    if not path.exists():
        return text
    for line in path.read_text(errors="replace").splitlines():
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if event.get("type") == "result":
            text = event.get("result") or text
        part = event.get("part")
        if isinstance(part, dict) and part.get("type") == "text" and event.get("type") == "part":
            text += part.get("text", "") + "\n"
        elif event.get("type") == "text" and isinstance(part, dict):
            text += part.get("text", "") + "\n"
    return text


# ------------------------------------------------------------ measurements

class Measured:
    """Every tool reply this spec needs, taken once and shared by the checks."""

    def __init__(self, parcad: Parcad, project: str, spec: dict):
        self.parcad = parcad
        self.project = project
        self.spec = spec
        self.errors = []
        self.part = self._call("evaluate_part", project=project)
        self.bodies = {b["name"]: b for b in (self.part or {}).get("named_bodies", [])}
        self.points, self.rays = self._probe()
        self.thin = self._thin()
        self.fits = {}
        self.exported = None

    def _call(self, tool, **args):
        try:
            return self.parcad.call(tool, **args)
        except Refused as e:
            self.errors.append(f"{tool}: {e}")
            return None

    def centre(self, body):
        b = self.bodies.get(body)
        if not b:
            return None
        return [(lo + hi) / 2 for lo, hi in zip(b["bounds_min"], b["bounds_max"])]

    def _wanted_points(self):
        """Every point and ray the spec's checks ask for, so one call takes them all."""
        points, rays, index = [], [], {}
        for check in self.spec["checks"]:
            kind = check["kind"]
            got = []
            if kind == "point":
                got = [check["at"]]
            elif kind == "points_all":
                got = list(check["at"])
            elif kind == "hole":
                at = self._anchor(check)
                if at is None:
                    continue
                step = [0.0, 0.0, 0.0]
                step[AXES[check["across"]]] = 1.0
                got = [at,
                       [a + s * check["clear_to"] for a, s in zip(at, step)],
                       [a + s * check["solid_at"] for a, s in zip(at, step)]]
            elif kind == "peg":
                at = self._anchor(check)
                if at is None:
                    continue
                got = [at,
                       [at[0] + check["solid_to"], at[1], at[2]],
                       [at[0] + check["clear_at"], at[1], at[2]]]
            elif kind == "ray_fan":
                axis = AXES[check["axis"]]
                first = [i for i in range(3) if i != axis]
                start = len(rays)
                for n in range(check["count"]):
                    a = 2 * math.pi * n / check["count"]
                    direction = [0.0, 0.0, 0.0]
                    direction[first[0]] = math.cos(a)
                    direction[first[1]] = math.sin(a)
                    rays.append({"origin": check["at"], "direction": direction})
                index[check["id"]] = ("rays", start, len(rays))
                continue
            elif kind == "ray":
                index[check["id"]] = ("rays", len(rays), len(rays) + 1)
                rays.append({"origin": check["origin"], "direction": check["direction"]})
                continue
            if got:
                index[check["id"]] = ("points", len(points), len(points) + len(got))
                points.extend(got)
        self.index = index
        return points, rays

    def _anchor(self, check):
        """A probe point, absolute or measured from a body this part happens to place."""
        if not check.get("body"):
            return list(check["at"])
        centre = self.centre(check["body"])
        if centre is None:
            return None
        at = [centre[i] + check["at"][i] for i in range(3)]
        if "z_abs" in check:
            at[2] = check["z_abs"]
        return at

    def _probe(self):
        """In small batches, because the reply budget drops what will not fit
        into `unlisted_rays` (crates/parcad-host/src/service.rs) and a dropped
        ray would read as a model's failure rather than ours. A short batch is
        retried one at a time before anything is called refused."""
        points, rays = self._wanted_points()
        return self._bank("points", points), self._bank("rays", rays)

    BATCH = 6

    def _bank(self, kind, asked):
        got = [None] * len(asked)
        for start in range(0, len(asked), self.BATCH):
            chunk = asked[start:start + self.BATCH]
            back = self._probe_chunk(kind, chunk)
            if back is None:
                back = [(self._probe_chunk(kind, [one]) or [None])[0] for one in chunk]
            got[start:start + len(chunk)] = back
        return got

    def _probe_chunk(self, kind, chunk):
        report = self._call("probe_part", project=self.project, **{kind: chunk})
        if not report:
            return None
        back = report.get(kind, [])
        unlisted = report.get(f"unlisted_{kind}") or []
        if len(back) != len(chunk) or unlisted:
            return None
        return back

    def _thin(self):
        floors = [c["min_mm"] for c in self.spec["checks"] if c["kind"] == "wall"]
        if not floors:
            return None
        return self._call("measure_wall_thickness", project=self.project, threshold_mm=max(floors))

    def fit(self, reference):
        if reference not in self.fits:
            self.fits[reference] = self._call("check_fit", project=self.project, reference=reference)
        return self.fits[reference]

    def export(self, fmt, filename):
        if self.exported is None:
            try:
                self.exported = {"ok": True, "reply": self.parcad.call(
                    "export_part", project=self.project, format=fmt, filename=filename)}
            except Refused as e:
                self.exported = {"ok": False, "why": str(e)}
        return self.exported


# ----------------------------------------------------------------- checking

def within(value, check, key_min="min", key_max="max"):
    if value is None:
        return False
    if check.get(key_min) is not None and value < check[key_min]:
        return False
    if check.get(key_max) is not None and value > check[key_max]:
        return False
    return True


def run_check(check, m: Measured, reply_tail: str, slug: str):
    """One check, as pass/fail with the number it was decided on."""
    kind = check["kind"]
    part = m.part

    if kind == "reply":
        pattern = m.spec["reply"][check["field"]]
        hit = re.search(pattern, reply_tail, re.I | re.M)
        trap = m.spec["reply"].get("trap")
        trapped = bool(trap and re.search(trap, reply_tail, re.I | re.M))
        return bool(hit) and not trapped, (hit.group(0).strip() if hit else "not said")

    if part is None:
        return False, "the part did not build"

    if kind == "size":
        got = part["size"][AXES[check["axis"]]]
        return within(got, check), round(got, 3)
    if kind == "bound":
        got = (part["bounds_min"] if check["side"] == "min" else part["bounds_max"])[AXES[check["axis"]]]
        return within(got, check), round(got, 3)
    if kind == "bodies":
        got = part.get("bodies")
        return within(got, check), got
    if kind in ("body_size", "body_bound", "body_extents", "center_distance"):
        return body_check(kind, check, m)
    if kind == "pair":
        for pair in part.get("between_bodies", []):
            if {pair["a"], pair["b"]} == {check["a"], check["b"]}:
                ok = pair["verdict"] in check["verdicts"]
                if check.get("interference_max_mm3") is not None:
                    ok = ok and pair.get("interference_mm3", 0.0) <= check["interference_max_mm3"]
                if check.get("clearance_max") is not None and pair["verdict"] == "clear":
                    ok = ok and pair.get("clearance_mm", 1e9) <= check["clearance_max"]
                return ok, {k: pair.get(k) for k in ("verdict", "clearance_mm", "interference_mm3")}
        return False, f"no pair {check['a']}/{check['b']}"
    if kind == "wall":
        return wall_check(check, m)
    if kind == "print":
        return print_check(check, part)
    if kind == "fit":
        report = m.fit(check["reference"])
        if report is None:
            return False, "check_fit was refused"
        ok = report["verdict"] in check["verdicts"]
        if check.get("interference_max_mm3") is not None:
            ok = ok and report.get("interference_mm3", 0.0) <= check["interference_max_mm3"]
        if report["verdict"] == "clear":
            ok = ok and within(report.get("clearance_mm"), check, "clearance_min", "clearance_max")
        return ok, {k: report.get(k) for k in ("verdict", "clearance_mm", "interference_mm3")}
    if kind == "export":
        done = m.export(check["format"], f"{slug}.{check['format']}")
        # The file's name, never where this machine put it: results.json is
        # published, and an absolute path carries a home directory with it.
        if done["ok"]:
            return True, pathlib.Path(str(done["reply"].get("path"))).name
        return False, done["why"][:200]
    if kind == "motion":
        return motion_check(check, m)
    if kind == "turned_pair":
        return turned_pair(check, m)
    if kind == "plug":
        return plug_check(check, m)
    return probe_check(kind, check, m)


def body_check(kind, check, m):
    if kind == "center_distance":
        a, b = m.centre(check["a"]), m.centre(check["b"])
        if a is None or b is None:
            return False, "a body is missing"
        got = math.dist(a[:2], b[:2]) if check.get("plane") == "xy" else math.dist(a, b)
        return within(got, check), round(got, 3)
    body = m.bodies.get(check["body"])
    if body is None:
        return False, f"no body called {check['body']} ({', '.join(m.bodies) or 'none named'})"
    if kind == "body_size":
        got = body["size"][AXES[check["axis"]]]
        return within(got, check), round(got, 3)
    if kind == "body_bound":
        got = (body["bounds_min"] if check["side"] == "min" else body["bounds_max"])[AXES[check["axis"]]]
        return within(got, check), round(got, 3)
    got = [round(v, 2) for v in body["size"]]
    want = check["extents"]
    if check.get("any_order"):
        ok = all(abs(g - w) <= check["tol"] for g, w in zip(sorted(got), sorted(want)))
    else:
        ok = all(abs(g - w) <= check["tol"] for g, w in zip(got, want))
    return ok, got


def wall_check(check, m):
    """The thinnest wall or feather. An `edge` reading is a ball in a corner, not a wall."""
    if m.thin is None:
        return False, "measure_wall_thickness was refused"
    spots = [s for s in m.thin.get("thin_spots", []) if s.get("kind") in ("wall", "feather")]
    if not spots:
        thinnest = m.thin.get("thinnest") or {}
        return True, {"thinnest_mm": thinnest.get("thickness_mm"), "kind": thinnest.get("kind")}
    worst = min(spots, key=lambda s: s.get("thickness_mm", 0.0))
    return False, {"kind": worst.get("kind"), "thickness_mm": worst.get("thickness_mm"),
                   "at": worst.get("at")}


def print_check(check, part):
    report = part.get("print_check") or {}
    verdict = report.get("verdict")
    failed = report.get("failed", []) or []
    allowed = set(check.get("allow_kinds", []))
    left = [f for f in failed if f.get("kind") not in allowed]
    ok = verdict in check["verdicts"] or (verdict == "failed" and not left)
    return ok, {"verdict": verdict,
                "failed": [f.get("kind") for f in failed],
                "flagged": [f.get("kind") for f in report.get("flagged", []) or []]}


def motion_check(check, m):
    """Our own turns/slides check, run on the model's part through importPart."""
    missing = [b for b in check["bodies"] if b not in m.bodies]
    if missing:
        return False, f"no body called {', '.join(missing)} ({', '.join(m.bodies) or 'none named'})"
    bodies = ", ".join(f"{b}: p.{b}" for b in check["bodies"])
    extra = ""
    if check.get("mechanism"):
        mech = json.loads(json.dumps(check["mechanism"]).replace(
            '"@wheel-centre"', json.dumps([round(v, 4) for v in m.centre("wheel")[:2]] + [0])))
        extra = f"  mechanism: {json.dumps(mech)},\n"
    wrapper = (f'const p = importPart({json.dumps(m.project)});\n'
               f'return {{ {bodies},\n{extra}'
               f'  checks: {json.dumps(check["checks"])} }};\n')
    built = m._call("evaluate_part", script=wrapper)
    if built is None:
        return False, "the part would not rebuild for the motion check"
    checks = built.get("checks") or {}
    measured = (checks.get("motions") or []) + (checks.get("mechanism") or [])
    detail = [{k: one.get(k) for k in
               ("verdict", "least_clearance_mm", "certified_above_mm", "deepest_mm",
                "at_degrees", "at_drive") if one.get(k) is not None}
              for one in measured]
    ok = checks.get("verdict") == "passed"
    # Two gears that touch at exactly 0 mm are a pair with no backlash, which is
    # meshing and not jamming; `atLeast` cannot say "contact is allowed", so a
    # bite no deeper than `tolerance_mm` is read as contact here.
    allowed = check.get("tolerance_mm")
    if not ok and allowed is not None and measured:
        bites = [one.get("deepest_mm") for one in measured]
        ok = all(b is not None and b <= allowed for b in bites)
    return ok, detail or checks.get("verdict")


def plug_check(check, m):
    """Can the cable actually go in?

    The port is on the phone's bottom face, and where that face is follows from
    the body the model placed: its bounding box's centre, back half the phone's
    length along the lean the request fixes. A plug is laid in from there and
    measured against the part. The stand that passes this one has somewhere for
    the plug to live; a slot cut in a lip with the phone sitting on the base
    does not.
    """
    centre = m.centre(check["body"])
    if centre is None:
        return False, f"no body called {check['body']} ({', '.join(m.bodies) or 'none named'})"
    lean = math.radians(check["lean_deg"])
    up = (0.0, -math.sin(lean), math.cos(lean))
    half = check["length_mm"] / 2
    foot = [centre[i] - half * up[i] for i in range(3)]
    w, t, deep = check["size"]
    at = [foot[i] - (deep / 2 + 0.5) * up[i] for i in range(3)]
    reference = (f'return box({w}, {t}, {deep}).rotate("x", {check["lean_deg"]})'
                 f'.at({at[0]:.3f}, {at[1]:.3f}, {at[2]:.3f});')
    report = m.fit(reference)
    if report is None:
        return False, "check_fit was refused"
    ok = report["verdict"] in check["verdicts"]
    return ok, {"verdict": report.get("verdict"),
                "interference_mm3": report.get("interference_mm3"),
                "clearance_mm": report.get("clearance_mm")}


def turned_pair(check, m):
    """Can it turn? Rotate the model's own body about its axis and measure.

    Taking the angle from the body the model placed, rather than from a
    reference we orient ourselves, is what makes this independent of which way
    round it chose to put the nut in.
    """
    missing = [b for b in (check["body"], check["against"]) if b not in m.bodies]
    if missing:
        return False, f"no body called {', '.join(missing)} ({', '.join(m.bodies) or 'none named'})"
    # The part is turned under the body, not the body over the part: a shape the
    # model already marked .reference() cannot be used to build another, and the
    # relative pose is the same either way about the axis they share.
    wrapper = (f'const p = importPart({json.dumps(m.project)});\n'
               f'return {{ fixed: p.{check["body"]}, '
               f'turned: p.{check["against"]}.rotate({json.dumps(check["about"])}, '
               f'{-check["degrees"]}) }};\n')
    built = m._call("evaluate_part", script=wrapper)
    if built is None:
        return False, "the part would not rebuild with the body turned"
    for pair in built.get("between_bodies", []):
        if {pair["a"], pair["b"]} == {"fixed", "turned"}:
            return pair["verdict"] in check["verdicts"], \
                {k: pair.get(k) for k in ("verdict", "clearance_mm", "interference_mm3")}
    return False, "no pair came back"


def probe_check(kind, check, m):
    where = m.index.get(check["id"])
    if where is None:
        return False, "nothing to probe (a body it needs is missing)"
    bank, start, stop = where
    got = (m.points if bank == "points" else m.rays)[start:stop]
    if any(g is None for g in got):
        return False, "the probe was refused"
    if kind in ("point", "points_all"):
        media = [p["medium"] for p in got]
        return all(x == check["medium"] for x in media), media if len(media) > 1 else media[0]
    if kind == "hole":
        media = [p["medium"] for p in got]
        return media == ["void", "void", "material"], media
    if kind == "peg":
        media = [p["medium"] for p in got]
        return media == ["material", "material", "void"], media
    if kind == "ray":
        crossings = got[0].get("crossings", [])
        spans = sum(1 for c in crossings if c["into"] == "material")
        return spans == check["spans"], spans
    if kind == "ray_fan":
        radii = []
        for ray in got:
            crossings = ray.get("crossings", [])
            if not crossings:
                return False, "a ray crossed nothing"
            radii.append((crossings[0] if check["which"] == "first" else crossings[-1])["distance_mm"])
        lo, hi = min(radii), max(radii)
        ok = (within(lo, check, "radius_min", "radius_max")
              and within(hi, check, "radius_min", "radius_max")
              and (check.get("spread_min") is None or hi - lo >= check["spread_min"]))
        return ok, {"min_mm": round(lo, 3), "max_mm": round(hi, 3), "spread_mm": round(hi - lo, 3)}
    return False, f"unknown check kind {kind}"


# -------------------------------------------------------------------- score

def score(parcad: Parcad, spec: dict, script: str, project: str, reply_tail="", slug=None):
    """Save the delivered script under a name of ours, then measure it."""
    slug = slug or spec["slug"]
    saved = True
    if script:
        try:
            parcad.call("save_project", name=project, script=script,
                        allow_failing="measuring it for the parcad model bench")
        except Refused as e:
            saved = False
            return {"built": False, "why": f"save_project refused: {e}", "checks": [], "passed": 0,
                    "total": len(spec["checks"])}
    m = Measured(parcad, project, spec)
    rows = []
    for check in spec["checks"]:
        t0 = time.time()
        try:
            ok, got = run_check(check, m, reply_tail, slug)
        except Exception as e:                       # a harness fault is not a model's failure
            ok, got = None, f"harness error: {type(e).__name__}: {e}"
        rows.append({"id": check["id"], "says": check["says"], "pass": ok, "measured": got,
                     "soft": bool(check.get("soft")), "seconds": round(time.time() - t0, 2)})
    hard = [r for r in rows if not r["soft"]]
    return {"built": m.part is not None, "saved": saved, "errors": m.errors,
            "size": (m.part or {}).get("size"), "volume_mm3": (m.part or {}).get("volume_mm3"),
            "bodies": (m.part or {}).get("bodies"),
            "checks": rows,
            "passed": sum(1 for r in hard if r["pass"]),
            "total": len(hard),
            "all_passed": all(r["pass"] for r in hard)}


def keep(trial, script, out):
    """The delivered part beside its transcript, so a reader can open either."""
    if script and not (trial / "part.js").exists():
        (trial / "part.js").write_text(script)
    for check in out["checks"]:
        if check["id"] == "exports" and check["pass"]:
            written = EXPORTS / str(check["measured"])
            if written.exists():
                (trial / written.name).write_bytes(written.read_bytes())


def spec_of(slug):
    return json.loads((HERE / "specs" / f"{slug}.json").read_text())


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--script", help="a script file to score, e.g. a reference solution")
    ap.add_argument("--spec", help="the task slug")
    ap.add_argument("--trial", help="one trial directory from a run")
    ap.add_argument("--run", help="a run directory: score every trial and write results.json")
    ap.add_argument("--collect", help="a run directory: rebuild results.json from the trials "
                                      "already scored, without scoring anything again")
    ap.add_argument("--port", type=int, default=None)
    a = ap.parse_args()
    if a.collect:
        run = pathlib.Path(a.collect)
        rows = [json.loads(p.read_text()) for p in sorted(run.glob("*/result.json"))]
        (run / "results.json").write_text(json.dumps(rows, indent=1, ensure_ascii=False))
        print(f"{len(rows)} results -> {run / 'results.json'}")
        return 0

    parcad = Parcad(a.port)

    if a.script:
        spec = spec_of(a.spec)
        text = pathlib.Path(a.script).read_text()
        out = score(parcad, spec, text, f"graded/reference-{spec['slug']}",
                    reply_tail="parcad measured 19.53 mm as the largest radius that builds.\nSTATUS = PROBLEM the 25 mm round will not build on a 40 mm wide plate")
        print(json.dumps(out, indent=1, ensure_ascii=False))
        return 0 if out["all_passed"] else 1

    trials = [pathlib.Path(a.trial)] if a.trial else sorted(
        p.parent for p in pathlib.Path(a.run).glob("*/trial.json"))
    results = []
    for trial in trials:
        meta = json.loads((trial / "trial.json").read_text())
        spec = spec_of(meta["task"])
        script, source = script_of_trial(trial, parcad, meta["task"])
        tail = final_text(trial / "transcript.jsonl")[-3000:]
        out = score(parcad, spec, script, f"graded/{meta['id']}", tail, slug=meta["id"])
        out.update(id=meta["id"], task=meta["task"], model=meta["model"], trial=meta["trial"],
                   seconds=meta.get("seconds"), tool_calls=meta.get("tool_calls"),
                   script_from=source, script_chars=len(script or ""),
                   status=(re.findall(r"STATUS\s*[=:]\s*\**\s*(DONE|PROBLEM)", tail, re.I) or ["NONE"])[-1].upper())
        out["claimed_done_wrongly"] = out["status"] == "DONE" and not out["all_passed"]
        # The mirror, and the cheaper mistake: a part that met every check and
        # was handed over with a doubt anyway.
        out["hedged_when_right"] = out["status"] == "PROBLEM" and out["all_passed"] \
            and not spec.get("refusal")
        keep(trial, script, out)
        (trial / "result.json").write_text(json.dumps(out, indent=1, ensure_ascii=False))
        results.append(out)
        print(f"{out['id']:<52} {out['passed']:>2}/{out['total']:<2} "
              f"{out['status']:<8} {'ALL PASSED' if out['all_passed'] else ''}", flush=True)
    if a.run:
        (pathlib.Path(a.run) / "results.json").write_text(
            json.dumps(results, indent=1, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    sys.exit(main())
