//! What stands behind meshing: the refusals a body gets when its triangles are not its solid, whatever OpenCASCADE
//! reported. Each says what was measured, and a hosted server's totals tell them apart by [`Backstop::named_in`].

/// One check on a finished body's mesh, by the word the totals keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backstop {
    /// A solid's mesh has edges that border one face.
    Open,
    /// A solid's mesh is open, and OpenCASCADE's own checker finds the solid broken.
    Broken,
    /// A solid's mesh is closed but for lines where it meets itself.
    Touching,
    /// A surface's mesh is open along more, or less, than its free edges.
    Cracked,
    /// A closed shell of the mesh faces the wrong way.
    InsideOut,
    /// The mesher left a face without triangles.
    FacesMissing,
    /// The mesh closes round another volume than the solid's.
    VolumeOff,
}

impl Backstop {
    pub const ALL: [Backstop; 7] =
        [Backstop::Open, Backstop::Broken, Backstop::Touching, Backstop::Cracked, Backstop::InsideOut, Backstop::FacesMissing, Backstop::VolumeOff];

    pub fn word(self) -> &'static str {
        match self {
            Backstop::Open => "mesh_open",
            Backstop::Broken => "solid_broken",
            Backstop::Touching => "mesh_touching",
            Backstop::Cracked => "mesh_cracked",
            Backstop::InsideOut => "mesh_inside_out",
            Backstop::FacesMissing => "mesh_faces_missing",
            Backstop::VolumeOff => "mesh_volume_off",
        }
    }

    /// The words of this refusal no other one has: every message below is written round its own.
    fn says(self) -> &'static str {
        match self {
            Backstop::Open => "built a shape whose surface does not close",
            Backstop::Broken => "built a broken solid",
            Backstop::Touching => "built a solid that meets itself along a line",
            Backstop::Cracked => "built a surface whose free edges run",
            Backstop::InsideOut => "built a solid that is inside out",
            Backstop::FacesMissing => "but the mesher could triangulate only",
            Backstop::VolumeOff => "but its mesh encloses",
        }
    }

    /// Which backstop wrote `refusal`, if one did.
    pub fn named_in(refusal: &str) -> Option<Backstop> {
        let (_, body) = without_body(refusal);
        Self::ALL.into_iter().find(|backstop| body.contains(backstop.says()))
    }
}

/// `refusal` split into any leading `body \`name\`: ` prefix (author-chosen) and the refusal after it.
fn without_body(refusal: &str) -> (&str, &str) {
    refusal
        .strip_prefix("body `")
        .and_then(|rest| rest.split_once("`: "))
        .map_or(("", refusal), |(_, rest)| refusal.split_at(refusal.len() - rest.len()))
}

/// `who` names the body in each of these and is empty for a one-solid part.
pub fn open(who: &str, open_edges: usize, edges: usize) -> String {
    let says = Backstop::Open.says();
    format!(
        "{who}the kernel {says}: {open_edges} of its \
         {edges} mesh edges border one face instead of two. OpenCASCADE reported \
         every operation done and its checker passes the solid, and the mesh was \
         made again at two finer settings and closed at neither. A solid that will not close cannot be printed, \
         exported or measured, so it is refused here rather than handed on. \
         The one known cause is two operands sharing a curved surface, \
         a rotated or mirrored copy landing on the original: overlap them by \
         0.01 mm instead of letting them coincide. Otherwise something new \
         produced this; please report the script: see docs/GOTCHAS.md"
    )
}

/// `fault` is the first line of the checker's report: the face or wire, what is wrong, and the box it is in, mm.
pub fn broken(who: &str, fault: &str, open_edges: usize) -> String {
    let says = Backstop::Broken.says();
    format!(
        "{who}the kernel {says}: its own checker refuses {fault}, and {open_edges} edges of the mesh border one face \
         instead of two. The defect is in what an operation returned, so nothing measured off it would be the part. \
         It is seen where two surfaces only just meet inside that box: a bore's flat floor tangent to another bore, \
         or two round pieces of one radius laid along each other. Move or size one so that it goes 0.1 mm past the \
         other or stops 0.1 mm short of it, even where the call named here works on another edge of the same face; if \
         nothing there meets like that, please report the script"
    )
}

/// `refusal` naming the node whose operation made what it refuses.
pub fn made_at(refusal: &str, node: usize, label: &str) -> String {
    let (who, rest) = without_body(refusal);
    Backstop::named_in(rest)
        .map_or_else(|| refusal.to_owned(), |b| format!("{who}{}", rest.replacen(b.says(), &format!("{} at node {node} ({label})", b.says()), 1)))
}

/// `lines` are the ends of each mesh edge where the solid meets itself, the longest first; there is at least one.
pub fn touching(who: &str, lines: &[[[f32; 3]; 2]]) -> String {
    let says = Backstop::Touching.says();
    let at = |p: [f32; 3]| p.map(|c| format!("{}", (c as f64 * 1e3).round() / 1e3 + 0.0)).join(", ");
    let [from, to] = lines[0];
    let more = if lines.len() > 1 { format!(", and at {} more", lines.len() - 1) } else { String::new() };
    format!(
        "{who}the kernel {says}, from [{}] to [{}]{more}: two pieces, or two walls of one, touch there with no \
         material between them, so four faces share one edge. That has no thickness to print, and a slicer may read \
         it as joined or as apart. Make them overlap by a wall's thickness if they are one piece, or leave a gap \
         between them if they are two",
        at(from),
        at(to)
    )
}

pub fn cracked(who: &str, free_edges_mm: f64, open_mm: f64) -> String {
    let says = Backstop::Cracked.says();
    format!(
        "{who}the kernel {says} {free_edges_mm:.3} mm, but its mesh \
         is open along {open_mm:.3} mm, so the preview and every measurement would show \
         cracks the surface does not have. Refused rather than shown; please report \
         the script"
    )
}

/// `inward` of the mesh's `shells` closed surfaces face the wrong way, the first enclosing `first_mm3` as a cavity or a body.
pub fn inside_out(who: &str, inward: usize, shells: usize, first_mm3: f64, cavity: bool) -> String {
    let says = Backstop::InsideOut.says();
    let (kind, sign) = if cavity { ("cavity", "negative") } else { ("body", "positive") };
    format!(
        "{who}the kernel {says}: {inward} of its {shells} closed surface(s) \
         face the wrong way, the first enclosing {first_mm3:.1} mm³ where a {kind} encloses a {sign} volume. \
         OpenCASCADE's validity check passes such a solid, but a point outside it reads as \
         material and its volume, preview and export describe everything but the part, so it \
         is refused. No operation is known to leave a solid this way unchecked; please report \
         the script"
    )
}

pub fn faces_missing(who: &str, faces: usize, meshed: usize) -> String {
    let says = Backstop::FacesMissing.says();
    format!(
        "{who}the kernel built a solid with {faces} faces, {says} {meshed} of them, so the preview, the STL and every measurement would be \
         missing a surface; refused rather than shown. Seen when two operands \
         share a curved surface — a torus or sphere unioned with a rotated or \
         mirrored copy of itself. Overlap them by 0.01 mm instead of letting them \
         coincide, or leave out the copy that adds nothing"
    )
}

/// The solid's integral against its mesh's volume, more than `allowed_mm3` apart at `deflection` mm.
pub fn volume_off(who: &str, solid_mm3: f64, mesh_mm3: f64, allowed_mm3: f64, deflection: f64) -> String {
    let says = Backstop::VolumeOff.says();
    format!(
        "{who}the kernel built a solid of {solid_mm3:.1} mm³ {says} \
         {mesh_mm3:.1} mm³ — more than {allowed_mm3:.1} mm³ apart, the most a \
         {deflection} mm tessellation can differ. The mesh is closed, \
         so it is a surface missing from the preview, the STL and every \
         measurement, and it is refused rather than shown. Seen when two operands \
         share a curved surface — a sphere unioned with a rotated or mirrored copy \
         of itself, pieces of one radius meeting along it. Overlap them instead of \
         letting them coincide: move or grow one by 0.01 mm, or leave out the copy \
         that adds nothing. Also seen on a wall swept from a wavy spline of many \
         poles, where it is the solid's volume integral that is wrong, not the mesh \
         (docs/GOTCHAS.md, \"The volume integral misreads a wavy B-spline wall\"): \
         smooth the curve, or fit it at a looser tolerance"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_backstop_is_read_back_from_its_own_refusal_alone() {
        let refusals = [
            (Backstop::Open, open("body `lid`: ", 4, 96)),
            (Backstop::Broken, broken("", "face 18: BRepCheck_UnorientableShape", 42)),
            (Backstop::Touching, touching("", &[[[10.0, 0.0, -15.0], [10.0, 0.0, 15.0]]])),
            (Backstop::Cracked, cracked("", 20.0, 25.0)),
            (Backstop::InsideOut, inside_out("", 1, 2, -1000.0, false)),
            (Backstop::FacesMissing, faces_missing("", 6, 5)),
            (Backstop::VolumeOff, volume_off("", 4188.8, 727.7, 25.1, 0.01)),
        ];
        assert_eq!(refusals.iter().map(|(backstop, _)| *backstop).collect::<Vec<_>>(), Backstop::ALL);
        for (backstop, refusal) in &refusals {
            let named: Vec<Backstop> = Backstop::ALL.into_iter().filter(|other| refusal.contains(other.says())).collect();
            assert_eq!(named, [*backstop], "{refusal}");
        }
        for (backstop, refusal) in &refusals[..3] {
            let placed = made_at(refusal, 16, "lead_ins");
            assert!(placed.contains(" at node 16 (lead_ins)") && Backstop::named_in(&placed) == Some(*backstop), "{placed}");
        }
        assert_eq!(Backstop::named_in("BRepMesh reported the mesh not done"), None);
        assert_eq!(Backstop::named_in("body `built a broken solid`: BRepMesh reported the mesh not done"), None);
        let named = made_at(&broken("body `built a broken solid`: ", "face 1: BRepCheck_UnorientableShape", 4), 7, "chamfer");
        assert!(named.starts_with("body `built a broken solid`: the kernel built a broken solid at node 7 (chamfer)"), "{named}");
    }
}
