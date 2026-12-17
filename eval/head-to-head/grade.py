"""Neutral grader: measures a STEP file on stock OpenCASCADE (OCP 7.9) and
judges it against a brief's analytic expectations. Frozen before any trial.

Revision 2 (2026-10-13, before any result was reported): the plate's hole and
round checks counted cylindrical faces, which failed a correct plate whose
holes were written as non-cylindrical surfaces (volume exact to 0.001 mm³).
They are now point-membership probes relative to the bounding box. Every
trial was re-graded with this revision.

usage: python grade.py BRIEF FILE.step
"""
import json
import math
import sys

from OCP.BRepCheck import BRepCheck_Analyzer
from OCP.BRepExtrema import BRepExtrema_DistShapeShape
from OCP.BRepGProp import BRepGProp
from OCP.Bnd import Bnd_Box
from OCP.BRepBndLib import BRepBndLib
from OCP.GProp import GProp_GProps
from OCP.IFSelect import IFSelect_RetDone
from OCP.STEPControl import STEPControl_Reader
from OCP.TopAbs import TopAbs_SOLID, TopAbs_FACE
from OCP.TopExp import TopExp_Explorer
from OCP.TopoDS import TopoDS
from OCP.BRepAdaptor import BRepAdaptor_Surface
from OCP.GeomAbs import GeomAbs_Cylinder
from OCP.BRepClass3d import BRepClass3d_SolidClassifier
from OCP.TopAbs import TopAbs_IN, TopAbs_OUT
from OCP.gp import gp_Pnt


def cap(r, h):
    return math.pi * h * h * (3 * r - h) / 3


def lens_area(r1, r2, d):
    a = r1 * r1 * math.acos((d * d + r1 * r1 - r2 * r2) / (2 * d * r1))
    b = r2 * r2 * math.acos((d * d + r2 * r2 - r1 * r1) / (2 * d * r2))
    c = 0.5 * math.sqrt((-d + r1 + r2) * (d + r1 - r2) * (d - r1 + r2) * (d + r1 + r2))
    return a + b - c


def plate_volume(length, width, thick, hole_d, corner_r):
    area = length * width - 4 * (corner_r ** 2 - math.pi * corner_r ** 2 / 4)
    area -= 4 * math.pi * (hole_d / 2) ** 2
    return area * thick


def beads_volume():
    R, r, d = 8.0, 1.0, 7.4
    a = (d * d - r * r + R * R) / (2 * d)
    per_bead = cap(r, r - (a - d)) - cap(R, R - a)
    return 4 / 3 * math.pi * R ** 3 + 16 * per_bead


BRIEFS = {
    "plate": dict(volume=plate_volume(80, 50, 6, 6, 4), size=(80, 50, 6), solids=1, plate=True),
    "plate-edited": dict(volume=plate_volume(100, 50, 6, 6, 4), size=(100, 50, 6), solids=1,
                         plate=True),
    "beads": dict(volume=beads_volume(), size=(2 * 8.4, 2 * 8.4, 16.0), solids=1),
    "boss": dict(volume=(math.pi * 3.5 ** 2 - lens_area(3.5, 1.5, 2 * math.sqrt(2))) * 10,
                 solids=1),
    "lidded-box": dict(solids=2, min_gap=0.3),
    # Revision 3 (2026-10-13): two harder briefs, added before any of their trials.
    "rounded-plate": dict(volume=(80 * 50 - 4 * (16 - 4 * math.pi)) * 6, size=(80, 50, 6), solids=1,
                          corners=True),
    "notch": dict(volume=(80 * 50 - 4 * (16 - 4 * math.pi) - 10 * 8) * 6, size=(80, 50, 6), solids=1,
                  corners=True, notch=True),
    # Tangent-pinch blend (ParCAD patch 0001). No closed form: the reference is ParCAD's
    # export (valid on stock BRepCheck, 73.3 mm³ above the unblended union's
    # 177170.251, against ~80 mm³ for a full-length r2 concave round), so a missing
    # or truncated blend fails and a right one passes.
    # Revision 4 (2026-10-13): a realistic part, graded by its requirements rather
    # than an exact volume, before any of its trials.
    "plate-stand": dict(stand=True, solids=1),
    "retainer": dict(volume=177243.592, size=(148.126, 59.49, 36.664), solids=1, tol=1e-4),
}


def read(path):
    reader = STEPControl_Reader()
    if reader.ReadFile(path) != IFSelect_RetDone:
        raise SystemExit(f"cannot read {path}")
    reader.TransferRoots()
    return reader.OneShape()


def solids(shape):
    out = []
    exp = TopExp_Explorer(shape, TopAbs_SOLID)
    while exp.More():
        out.append(TopoDS.Solid_s(exp.Current()))
        exp.Next()
    return out


def volume(shape):
    props = GProp_GProps()
    BRepGProp.VolumeProperties_s(shape, props)
    return props.Mass()


def size(shape):
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    x0, y0, z0, x1, y1, z1 = box.Get()
    return sorted([x1 - x0, y1 - y0, z1 - z0], reverse=True)


def cylinder_radii(shape):
    counts = {}
    exp = TopExp_Explorer(shape, TopAbs_FACE)
    while exp.More():
        surf = BRepAdaptor_Surface(TopoDS.Face_s(exp.Current()))
        if surf.GetType() == GeomAbs_Cylinder:
            r = round(surf.Cylinder().Radius(), 3)
            counts[r] = counts.get(r, 0) + 1
        exp.Next()
    return counts


def plate_probes(shape):
    """Where the holes and rounds are, independent of how the surfaces are written:
    points relative to the bounding box, classified against the solid."""
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    x0, y0, z0, x1, y1, z1 = box.Get()
    zm = (z0 + z1) / 2
    probes = []
    for cx in (x0 + 10, x1 - 10):
        for cy in (y0 + 10, y1 - 10):
            probes.append(("hole centre", cx, cy, TopAbs_OUT))
            probes.append(("hole edge +2.9", cx + 2.9, cy, TopAbs_OUT))
            probes.append(("beside hole +3.3", cx + 3.3, cy, TopAbs_IN))
    for px, py, sx, sy in ((x0, y0, 1, 1), (x0, y1, 1, -1), (x1, y0, -1, 1), (x1, y1, -1, -1)):
        probes.append(("rounded corner", px + sx * 0.5, py + sy * 0.5, TopAbs_OUT))
        probes.append(("inside the round", px + sx * 1.5, py + sy * 1.5, TopAbs_IN))
    fails = []
    for name, x, y, want in probes:
        c = BRepClass3d_SolidClassifier(shape, gp_Pnt(x, y, zm), 1e-6)
        if c.State() != want:
            fails.append(f"{name} at ({x - x0:.1f}, {y - y0:.1f}) from the corner")
    return fails


def corner_probes(shape, notch):
    """Outer vertical corners rounded r4; with a notch (10 wide, 8 deep, centred on a
    long edge), the notch's four corners stay sharp."""
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    x0, y0, z0, x1, y1, z1 = box.Get()
    zm = (z0 + z1) / 2

    def state(x, y):
        return BRepClass3d_SolidClassifier(shape, gp_Pnt(x, y, zm), 1e-6).State()

    fails = []
    for px, py, sx, sy in ((x0, y0, 1, 1), (x0, y1, 1, -1), (x1, y0, -1, 1), (x1, y1, -1, -1)):
        if state(px + sx * 0.5, py + sy * 0.5) != TopAbs_OUT:
            fails.append("an outer corner is not rounded")
        if state(px + sx * 1.5, py + sy * 1.5) != TopAbs_IN:
            fails.append("an outer corner is cut deeper than r4")
    if not notch:
        return fails
    xm = (x0 + x1) / 2
    edge = [(y, s) for y, s in ((y0, 1), (y1, -1)) if state(xm, y + s * 1.0) == TopAbs_OUT]
    if len(edge) != 1:
        return fails + ["no notch found centred on a long edge"]
    ye, s = edge[0]
    checks = [
        ("notch floor", xm, ye + s * 7.5, TopAbs_OUT),
        ("beyond the notch floor", xm, ye + s * 8.5, TopAbs_IN),
        ("notch side", xm + 4.5, ye + s * 4, TopAbs_OUT),
        ("beside the notch", xm + 5.5, ye + s * 4, TopAbs_IN),
        ("inner notch corner sharp", xm + 4.8, ye + s * 7.8, TopAbs_OUT),
        ("inner notch corner sharp", xm - 4.8, ye + s * 7.8, TopAbs_OUT),
        ("mouth corner sharp", xm + 5.2, ye + s * 0.2, TopAbs_IN),
        ("mouth corner sharp", xm - 5.2, ye + s * 0.2, TopAbs_IN),
    ]
    for name, x, y, want in checks:
        if state(x, y) != want:
            fails.append(name)
    return fails


def slab_pieces(shape, z0, z1, box):
    """The separate solids where `shape` crosses the horizontal slab z0..z1:
    (centroid, area) for each, area being volume / slab height."""
    from OCP.BRepAlgoAPI import BRepAlgoAPI_Common
    from OCP.BRepPrimAPI import BRepPrimAPI_MakeBox
    x0, y0, _, x1, y1, _ = box
    slab = BRepPrimAPI_MakeBox(gp_Pnt(x0 - 1, y0 - 1, z0), gp_Pnt(x1 + 1, y1 + 1, z1)).Shape()
    common = BRepAlgoAPI_Common(shape, slab)
    common.Build()
    out = []
    for solid in solids(common.Shape()):
        props = GProp_GProps()
        BRepGProp.VolumeProperties_s(solid, props)
        c = props.CentreOfMass()
        out.append(((c.X(), c.Y()), props.Mass() / (z1 - z0)))
    return out


def stand_probes(shape):
    """The plate stand's requirements: bed face at z = 0 with nothing below, fits a
    256 bed, 18 pegs in two rows of 9 at 28 mm, rows 100 mm apart at the base and
    leaning 10° outward, roots blended, 8 through slots between the pegs."""
    from OCP.BRepAdaptor import BRepAdaptor_Surface
    from OCP.GeomAbs import GeomAbs_Plane
    box = Bnd_Box()
    BRepBndLib.AddOptimal_s(shape, box, False, False)
    x0, y0, z0, x1, y1, z1 = box.Get()
    fails = []
    if abs(z0) > 0.01:
        fails.append(f"lowest point at z = {z0:.2f}, not on the bed at 0")
    if max(x1 - x0, y1 - y0) > 256:
        fails.append(f"footprint {x1 - x0:.0f} x {y1 - y0:.0f} does not fit a 256 bed")
    if not 44.5 <= z1 <= 46.5:
        fails.append(f"top at z = {z1:.2f}; 40 mm pegs leaning 10° on a 6 mm base top out near 45.5")
    bed = 0.0
    exp = TopExp_Explorer(shape, TopAbs_FACE)
    while exp.More():
        face = TopoDS.Face_s(exp.Current())
        surf = BRepAdaptor_Surface(face)
        if surf.GetType() == GeomAbs_Plane:
            fb = Bnd_Box()
            BRepBndLib.AddOptimal_s(face, fb, False, False)
            if fb.Get()[5] < 0.01:
                props = GProp_GProps()
                BRepGProp.SurfaceProperties_s(face, props)
                bed += props.Mass()
        exp.Next()
    if bed < 0.5 * (x1 - x0) * (y1 - y0):
        fails.append(f"flat bed face {bed:.0f} mm² is under half the footprint")
    box6 = (x0, y0, z0, x1, y1, z1)
    for z, want_sep in ((26.0, 100 + 2 * 20 * math.tan(math.radians(10))),
                        (40.0, 100 + 2 * 34 * math.tan(math.radians(10)))):
        pieces = slab_pieces(shape, z - 0.5, z + 0.5, box6)
        if len(pieces) != 18:
            fails.append(f"{len(pieces)} pegs cross z = {z:.0f}, not 18")
            continue
        ys = sorted(c[1] for c, _ in pieces)
        front = [p for p in pieces if p[0][1] > (ys[0] + ys[-1]) / 2]
        back = [p for p in pieces if p[0][1] <= (ys[0] + ys[-1]) / 2]
        if len(front) != 9 or len(back) != 9:
            fails.append(f"rows of {len(front)} and {len(back)} pegs, not 9 and 9")
            continue
        sep = sum(c[1] for c, _ in front) / 9 - sum(c[1] for c, _ in back) / 9
        if abs(sep - want_sep) > 1.5:
            fails.append(f"rows {sep:.1f} mm apart at z = {z:.0f}; leaning 10° outward from 100 gives {want_sep:.1f}")
        xs = sorted(c[0] for c, _ in front)
        gaps = [b - a for a, b in zip(xs, xs[1:])]
        if any(abs(g - 28) > 0.5 for g in gaps):
            fails.append(f"pegs {min(gaps):.1f}-{max(gaps):.1f} mm apart along a row, not 28")
    low = slab_pieces(shape, 6.3, 6.7, box6)
    mid = slab_pieces(shape, 10.0, 10.4, box6)
    if len(low) == 18 and len(mid) == 18:
        ratio = sum(a for _, a in low) / sum(a for _, a in mid)
        if ratio < 1.3:
            fails.append(f"peg roots not blended: section just above the base is {ratio:.2f}x the one 4 mm up")
    elif len(low) != 18:
        fails.append(f"{len(low)} separate peg roots just above the base, not 18")
    through = 0
    pegs = slab_pieces(shape, 25.5, 26.5, box6)
    if len(pegs) == 18:
        xs = sorted({round(c[0], 1) for c, _ in pegs})
        ym = (y0 + y1) / 2
        for a, b in zip(xs, xs[1:]):
            xm = (a + b) / 2
            if BRepClass3d_SolidClassifier(shape, gp_Pnt(xm, ym, 3.0), 1e-6).State() == TopAbs_OUT:
                through += 1
        if through != 8:
            fails.append(f"{through} through slots between the pegs, not 8")
    return fails


def grade(brief, path):
    want = BRIEFS[brief]
    shape = read(path)
    bodies = solids(shape)
    got = {
        "valid": BRepCheck_Analyzer(shape).IsValid(),
        "solids": len(bodies),
        "volume": round(sum(volume(s) for s in bodies), 3),
        "size": [round(v, 3) for v in size(shape)],
        "cylinders": cylinder_radii(shape),
    }
    fails = []
    if not got["valid"]:
        fails.append("BRepCheck invalid")
    if got["solids"] != want["solids"]:
        fails.append(f"solids {got['solids']} != {want['solids']}")
    if "volume" in want:
        rel = abs(got["volume"] - want["volume"]) / want["volume"]
        got["volume_expected"] = round(want["volume"], 3)
        got["volume_error_pct"] = round(rel * 100, 4)
        if rel > want.get("tol", 1e-3):
            fails.append(f"volume {got['volume']} vs {want['volume']:.3f} ({rel:.2%})")
    if "size" in want:
        for g, w in zip(got["size"], sorted(want["size"], reverse=True)):
            if abs(g - w) > 0.01:
                fails.append(f"size {got['size']} vs {sorted(want['size'], reverse=True)}")
                break
    if want.get("plate") and bodies:
        fails += plate_probes(bodies[0])
    if want.get("stand") and bodies:
        fails += stand_probes(bodies[0])
    if want.get("corners") and bodies:
        fails += corner_probes(bodies[0], want.get("notch", False))
    if "min_gap" in want and len(bodies) == 2:
        dist = BRepExtrema_DistShapeShape(bodies[0], bodies[1])
        got["min_gap"] = round(dist.Value(), 4)
        if abs(dist.Value() - want["min_gap"]) > 0.01:
            fails.append(f"gap {got['min_gap']} != {want['min_gap']}")
    got["pass"] = not fails
    got["fails"] = fails
    return got


if __name__ == "__main__":
    print(json.dumps(grade(sys.argv[1], sys.argv[2]), indent=1, default=str))
