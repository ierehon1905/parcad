//! A part's mesh written as a walk over its triangles, for the chat viewer.
//!
//! Each kernel face is walked from triangle to neighbour across the edges still
//! open, which form loops round what is written so far. A reader that repeats
//! the walk already knows two corners of every triangle and most of the third
//! ones, so what is written is one step per triangle and, for a vertex met for
//! the first time, how far it lies from where its neighbours put it. The idea is
//! Rossignac's Edgebreaker; `app/src/viewer/mesh.ts` and `mesh_read.rs` are the readers, and
//! `eval/viewer-mesh.json` holds them to each other. docs/ARCHITECTURE.md,
//! "The part inside a chat", has the layout and the sizes.

use parcad_occt::protocol::FaceRun;
use std::collections::HashMap;

/// Steps a coordinate is rounded to over the part's longest side: 0.005 mm on an 80 mm part.
pub(crate) const POSITION_BITS: u32 = 14;
pub(crate) const NORMAL_BITS: u32 = 10;
/// Wide enough for any second difference of two points of the grid and of an edge standing a little outside it.
const LINE_BITS: u32 = 24;

/// What the walk met across an open edge. `mesh.ts` spells the same numbers.
#[derive(Clone, Copy)]
#[repr(u8)]
pub(crate) enum Step {
    /// No triangle left there: the face ends, or the neighbour is written.
    Closed = 0,
    /// A vertex not written before.
    New = 1,
    /// The triangle also closes the open edge before this one.
    Previous = 2,
    /// The triangle also closes the open edge after this one.
    Next = 3,
    /// A vertex elsewhere on this loop, which splits it in two; its distance is a link.
    Split = 4,
    /// Any other vertex, by how many were written since it; that is a link.
    Known = 5,
}

/// An edge with a triangle written on one side: from, to, and that triangle's third vertex.
type Open = (u32, u32, u32);

struct Walk<'a> {
    positions: &'a [[i32; 3]],
    normals: &'a [[i32; 2]],
    /// The order each vertex was written in.
    written: Vec<Option<u32>>,
    count: u32,
    steps: Vec<u8>,
    links: Vec<u32>,
    position_residues: [Vec<u32>; 3],
    normal_residues: [Vec<u32>; 2],
}

impl Walk<'_> {
    fn step(&mut self, step: Step) {
        self.steps.push(step as u8);
    }

    /// Writes a vertex as its distance from where the walk expects it.
    fn vertex(&mut self, vertex: u32, position: [i32; 3], normal: [i32; 2]) {
        let at = vertex as usize;
        self.written[at] = Some(self.count);
        self.count += 1;
        self.step(Step::New);
        for axis in 0..3 {
            self.position_residues[axis].push(residue(self.positions[at][axis] - position[axis], POSITION_BITS));
        }
        for axis in 0..2 {
            self.normal_residues[axis].push(residue(self.normals[at][axis] - normal[axis], NORMAL_BITS));
        }
    }

    fn known(&mut self, written: u32) {
        self.step(Step::Known);
        self.links.push(self.count - written);
    }

    fn face(&mut self, corners: &[u32]) {
        let triangle = |at: usize| [corners[at * 3], corners[at * 3 + 1], corners[at * 3 + 2]];
        let triangles = corners.len() / 3;
        let mut across = HashMap::with_capacity(corners.len());
        for at in 0..triangles {
            let [a, b, c] = triangle(at);
            across.insert((a, b), (at, c));
            across.insert((b, c), (at, a));
            across.insert((c, a), (at, b));
        }
        let mut done = vec![false; triangles];
        for seed in 0..triangles {
            if done[seed] {
                continue;
            }
            done[seed] = true;
            let corners = triangle(seed);
            let mut before = None;
            for vertex in corners {
                match self.written[vertex as usize] {
                    Some(written) => self.known(written),
                    None => {
                        let (position, normal) = before.map_or(([0; 3], [0; 2]), |v: u32| (self.positions[v as usize], self.normals[v as usize]));
                        self.vertex(vertex, position, normal);
                    }
                }
                before = Some(vertex);
            }
            let [a, b, c] = corners;
            self.spread(vec![(a, b, c), (b, c, a), (c, a, b)], &across, &mut done);
        }
    }

    /// Every triangle reached from `open`, one loop at a time.
    fn spread(&mut self, mut open: Vec<Open>, across: &HashMap<(u32, u32), (usize, u32)>, done: &mut [bool]) {
        // Where each loop starts in `open`, and where it started before its first edges closed.
        let mut loops = vec![(0usize, 0usize)];
        while let Some(&(first, floor)) = loops.last() {
            if open.len() == first {
                loops.pop();
                open.truncate(floor);
                continue;
            }
            let (a, b, behind) = open.pop().expect("the loop has an open edge");
            let Some(&(next, w)) = across.get(&(b, a)).filter(|(next, _)| !done[*next]) else {
                self.step(Step::Closed);
                continue;
            };
            done[next] = true;
            let ends = |at: Option<&Open>, from, to| at.is_some_and(|edge| edge.0 == from && edge.1 == to);
            let Some(written) = self.written[w as usize] else {
                let [a_at, b_at, behind_at] = [a, b, behind].map(|v| self.positions[v as usize]);
                let [a_n, b_n, behind_n] = [a, b, behind].map(|v| self.normals[v as usize]);
                self.vertex(
                    w,
                    std::array::from_fn(|axis| a_at[axis] + b_at[axis] - behind_at[axis]),
                    std::array::from_fn(|axis| a_n[axis] + b_n[axis] - behind_n[axis]),
                );
                open.push((a, w, b));
                open.push((w, b, a));
                continue;
            };
            if ends(open[first..].last(), w, a) {
                self.step(Step::Previous);
                open.pop();
                if open.len() == first + 1 && ends(open.last(), b, w) {
                    open.pop();
                } else {
                    open.push((w, b, a));
                }
            } else if ends(open[first..].first(), b, w) {
                self.step(Step::Next);
                loops.last_mut().expect("the loop is open").0 += 1;
                open.push((a, w, b));
            } else if let Some(back) = open[first..].iter().rev().position(|edge| edge.0 == w) {
                self.step(Step::Split);
                self.links.push(back as u32);
                let at = open.len() - 1 - back;
                open.insert(at, (w, b, a));
                open.push((a, w, b));
                loops.push((at + 1, at + 1));
            } else {
                self.known(written);
                open.push((a, w, b));
                open.push((w, b, a));
            }
        }
    }
}

/// A difference of two `bits`-wide numbers, wrapped to that width and written with small ones small.
fn residue(difference: i32, bits: u32) -> u32 {
    let unused = 32 - bits;
    let wrapped = (difference << unused) >> unused;
    ((wrapped << 1) ^ (wrapped >> 31)) as u32
}

/// A unit normal on the octahedron, unfolded to a square of `NORMAL_BITS` a side.
fn octahedral(normal: &[f32]) -> [i32; 2] {
    let sum = normal.iter().map(|v| v.abs()).sum::<f32>().max(f32::MIN_POSITIVE);
    let (x, y) = (normal[0] / sum, normal[1] / sum);
    let (x, y) = if normal[2] < 0.0 { ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y)) } else { (x, y) };
    let half = ((1 << (NORMAL_BITS - 1)) - 1) as f32;
    [x, y].map(|v| (v * half).round() as i32 + half as i32)
}

/// The `bytes` low bytes of each value, all the lowest first: like stands beside like for zstd.
fn planes(out: &mut Vec<u8>, values: &[u32], bytes: usize) {
    for byte in 0..bytes {
        out.extend(values.iter().map(|value| (value >> (8 * byte)) as u8));
    }
}

/// The grid a part's vertices are rounded to, and the points of its edges with them, so a line stays on its corner.
pub(crate) struct Grid {
    low: [f32; 3],
    step: f32,
}

impl Grid {
    pub(crate) fn over(positions: &[f32]) -> Self {
        let mut low = [f32::INFINITY; 3];
        let mut longest = f32::MIN_POSITIVE;
        for axis in 0..3 {
            let along = || positions.iter().skip(axis).step_by(3).copied();
            low[axis] = along().fold(f32::INFINITY, f32::min);
            longest = longest.max(along().fold(f32::NEG_INFINITY, f32::max) - low[axis]);
        }
        Self { low, step: longest / ((1 << POSITION_BITS) - 1) as f32 }
    }

    fn place(&self, point: &[f32]) -> [i32; 3] {
        std::array::from_fn(|axis| ((point[axis] - self.low[axis]) / self.step).round() as i32)
    }
}

/// Every edge's points as bytes for zstd: how many edges, each one's count of
/// points, then how far each point lies from where the two before it lead. A
/// line's first point is told from the last of the edge before.
pub(crate) fn lines<'a>(grid: &Grid, edges: impl Iterator<Item = &'a [[f32; 3]]>) -> Vec<u8> {
    let mut counts = Vec::new();
    let mut residues: [Vec<u32>; 3] = Default::default();
    let mut last = [0; 3];
    for points in edges {
        counts.push(points.len() as u32);
        let mut before = None;
        for point in points {
            let at = grid.place(point);
            for axis in 0..3 {
                let expected = before.map_or(last[axis], |before: [i32; 3]| 2 * last[axis] - before[axis]);
                residues[axis].push(residue(at[axis] - expected, LINE_BITS));
            }
            before = Some(if before.is_none() { at } else { last });
            last = at;
        }
    }
    let mut out = (counts.len() as u32).to_le_bytes().to_vec();
    planes(&mut out, &counts, 3);
    for residues in &residues {
        planes(&mut out, residues, 3);
    }
    out
}

/// The mesh as bytes for zstd: counts, the grid, each face's triangle count, then the streams.
pub(crate) fn walk(grid: &Grid, positions: &[f32], normals: &[f32], indices: &[u32], face_runs: &[FaceRun]) -> Vec<u8> {
    let on_grid: Vec<[i32; 3]> = positions.chunks_exact(3).map(|p| grid.place(p)).collect();
    let unfolded: Vec<[i32; 2]> = normals.chunks_exact(3).map(octahedral).collect();
    let mut walk = Walk {
        positions: &on_grid,
        normals: &unfolded,
        written: vec![None; on_grid.len()],
        count: 0,
        steps: Vec::new(),
        links: Vec::new(),
        position_residues: Default::default(),
        normal_residues: Default::default(),
    };
    for run in face_runs {
        walk.face(&indices[run.start as usize * 3..(run.start + run.count) as usize * 3]);
    }

    let mut out = Vec::new();
    for count in [walk.count, face_runs.len() as u32, walk.steps.len() as u32, walk.links.len() as u32] {
        out.extend(count.to_le_bytes());
    }
    for value in [grid.low[0], grid.low[1], grid.low[2], grid.step] {
        out.extend(value.to_le_bytes());
    }
    for run in face_runs {
        out.extend(run.face.to_le_bytes());
        out.extend(run.count.to_le_bytes());
    }
    for residues in walk.position_residues.iter().chain(&walk.normal_residues) {
        planes(&mut out, residues, 2);
    }
    out.extend(&walk.steps);
    planes(&mut out, &walk.links, 3);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plate of `n` by `n` squares with a square hole, its triangles out of
    /// order, bent so its normals turn: loops split and close round the hole.
    fn bent_plate(n: u32, face: u32, z: f32, mesh: &mut Mesh) {
        let first = mesh.positions.len() as u32 / 3;
        for y in 0..=n {
            for x in 0..=n {
                let slope = (x as f32 * 0.7).cos() * 0.3;
                let length = (1.0 + slope * slope).sqrt();
                mesh.positions.extend([x as f32, y as f32 * 1.5, z + (x as f32 * 0.7).sin() * 0.4]);
                mesh.normals.extend([-slope / length, 0.0, 1.0 / length]);
            }
        }
        let mut triangles = Vec::new();
        for y in 0..n {
            for x in 0..n {
                if (n / 3..n / 2 + 1).contains(&x) && (n / 3..n / 2 + 1).contains(&y) {
                    continue;
                }
                let [a, b, c, d] = [(x, y), (x + 1, y), (x + 1, y + 1), (x, y + 1)].map(|(x, y)| first + y * (n + 1) + x);
                triangles.extend([[a, b, c], [a, c, d]]);
            }
        }
        // 13 is prime to the count, so this visits each once.
        let count = triangles.len();
        assert_ne!(count % 13, 0);
        let start = mesh.indices.len() as u32 / 3;
        mesh.indices.extend((0..count).flat_map(|at| triangles[at * 13 % count]));
        mesh.face_runs.push(FaceRun { face, start, count: count as u32 });
    }

    #[derive(Default, serde::Serialize, serde::Deserialize)]
    struct Mesh {
        positions: Vec<f32>,
        normals: Vec<f32>,
        indices: Vec<u32>,
        face_runs: Vec<FaceRun>,
    }

    /// What `app/src/viewer/mesh.test.ts` reads back into the same triangles.
    #[test]
    fn agrees_with_the_shared_mesh() {
        let mut mesh = Mesh::default();
        bent_plate(9, 4, 0.0, &mut mesh);
        bent_plate(4, 1, 6.0, &mut mesh);
        let packed = walk(&Grid::over(&mesh.positions), &mesh.positions, &mesh.normals, &mesh.indices, &mesh.face_runs);
        let packed = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, packed);
        let along = |from: u32, to: u32| (from..=to).map(|v| std::array::from_fn(|axis| mesh.positions[v as usize * 3 + axis])).collect::<Vec<[f32; 3]>>();
        // One along the plate, one of a single point, one off the plate and back to where it began.
        let edges = [along(0, 9), along(12, 12), vec![[-1.0, 20.0, 3.0], [4.0, -2.5, 9.0], [-1.0, 20.0, 3.0]]];
        let drawn = lines(&Grid::over(&mesh.positions), edges.iter().map(Vec::as_slice));
        let drawn = base64::Engine::encode(&base64::engine::general_purpose::STANDARD, drawn);
        let shared = serde_json::json!({ "mesh": mesh, "packed": packed, "edges": edges, "lines": drawn });
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/viewer-mesh.json");
        if std::env::var_os("PARCAD_RECORD").is_some() {
            std::fs::write(path, format!("{shared}\n")).unwrap();
        }
        let recorded: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(
            (&recorded["packed"], &recorded["lines"]),
            (&shared["packed"], &shared["lines"]),
            "the mesh is written another way: change app/src/viewer/mesh.ts and VIEWER_FORMAT with it, then record with PARCAD_RECORD=1"
        );
    }

    /// A triangle on two corners and an edge three triangles share are written, not walked into forever.
    #[test]
    fn a_mesh_no_surface_makes_is_still_written() {
        let positions = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0];
        let normals = [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, -1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let indices = [0, 1, 2, 1, 0, 3, 1, 0, 4, 0, 0, 1, 2, 2, 2];
        let runs = [FaceRun { face: 0, start: 0, count: 5 }];
        let packed = walk(&Grid::over(&positions), &positions, &normals, &indices, &runs);
        assert_eq!(u32::from_le_bytes(packed[..4].try_into().unwrap()), 5, "every vertex is written once");
    }
}
