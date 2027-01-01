//! Reads back what `mesh_walk.rs` writes, for whoever has a packed part and no
//! kernel: the check of shared parts draws its pictures from the mesh a page
//! shows. `app/src/viewer/mesh.ts` is the same reader for the page, and
//! `eval/viewer-mesh.json` holds all three to each other.

use crate::mesh_walk::{Step, NORMAL_BITS, POSITION_BITS};
use parcad_occt::protocol::FaceRun;

/// The triangles of a packed part, by face in the order they were written.
#[derive(Debug, Default)]
pub(crate) struct Read {
    pub(crate) positions: Vec<f32>,
    pub(crate) normals: Vec<f32>,
    pub(crate) indices: Vec<u32>,
    pub(crate) face_runs: Vec<FaceRun>,
}

const TORN: &str = "the packed mesh ends early or contradicts itself";

/// The bytes not read yet.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], String> {
        let (taken, rest) = self.0.split_at_checked(count).ok_or(TORN)?;
        self.0 = rest;
        Ok(taken)
    }

    fn word(&mut self) -> Result<[u8; 4], String> {
        self.take(4)?.try_into().map_err(|_| TORN.to_string())
    }

    fn count(&mut self) -> Result<usize, String> {
        Ok(u32::from_le_bytes(self.word()?) as usize)
    }

    /// `count` numbers written as all their lowest bytes, then all the next.
    fn planes(&mut self, count: usize, bytes: usize) -> Result<Vec<u32>, String> {
        let written = self.take(count.checked_mul(bytes).ok_or(TORN)?)?;
        Ok((0..count).map(|at| (0..bytes).fold(0, |value, byte| value | u32::from(written[byte * count + at]) << (8 * byte))).collect())
    }
}

/// The streams of a walk, and how far each has been read.
struct Walked<'a> {
    residues: Vec<Vec<u32>>,
    steps: std::slice::Iter<'a, u8>,
    links: std::vec::IntoIter<u32>,
    /// Three grid coordinates and two of the unfolded normal of each vertex so far.
    placed: Vec<[i32; 5]>,
    indices: Vec<u32>,
}

impl Walked<'_> {
    fn step(&mut self) -> Result<u8, String> {
        self.steps.next().copied().ok_or_else(|| TORN.to_string())
    }

    fn link(&mut self) -> Result<usize, String> {
        self.links.next().map(|link| link as usize).ok_or_else(|| TORN.to_string())
    }

    /// The next vertex, `expected` off by its residues.
    fn new_vertex(&mut self, expected: [i32; 5]) -> Result<u32, String> {
        const BITS: [u32; 5] = [POSITION_BITS, POSITION_BITS, POSITION_BITS, NORMAL_BITS, NORMAL_BITS];
        let vertex = self.placed.len();
        let mut placed = [0; 5];
        for axis in 0..5 {
            let residue = *self.residues[axis].get(vertex).ok_or(TORN)?;
            let difference = (residue >> 1) as i32 ^ -((residue & 1) as i32);
            placed[axis] = expected[axis].wrapping_add(difference) & ((1 << BITS[axis]) - 1);
        }
        self.placed.push(placed);
        Ok(vertex as u32)
    }

    fn known_vertex(&mut self) -> Result<u32, String> {
        let back = self.link()?;
        self.placed.len().checked_sub(back).filter(|at| *at < self.placed.len()).map(|at| at as u32).ok_or_else(|| TORN.to_string())
    }

    /// A triangle met on no open edge, and the edges it opens.
    fn seed(&mut self) -> Result<Vec<Open>, String> {
        let mut corners = [0u32; 3];
        for at in 0..3 {
            let before = if at == 0 { [0; 5] } else { self.placed[corners[at - 1] as usize] };
            corners[at] = if self.step()? == Step::New as u8 { self.new_vertex(before)? } else { self.known_vertex()? };
        }
        self.indices.extend(corners);
        let [a, b, c] = corners;
        Ok(vec![(a, b, c), (b, c, a), (c, a, b)])
    }

    /// `Walk::spread`, read: every triangle reached from `open`, one loop at a time.
    fn spread(&mut self, mut open: Vec<Open>) -> Result<(), String> {
        let mut loops = vec![(0usize, 0usize)];
        while let Some(&(first, floor)) = loops.last() {
            if open.len() <= first {
                loops.pop();
                open.truncate(floor);
                continue;
            }
            let (a, b, behind) = open.pop().ok_or(TORN)?;
            let step = self.step()?;
            if step == Step::Closed as u8 {
                continue;
            }
            let w;
            if step == Step::Previous as u8 {
                w = open.pop().ok_or(TORN)?.0;
                let closes = open.len() == first + 1 && open.last().is_some_and(|edge| edge.0 == b && edge.1 == w);
                if closes {
                    open.pop();
                } else {
                    open.push((w, b, a));
                }
            } else if step == Step::Next as u8 {
                w = open.get(first).ok_or(TORN)?.1;
                loops.last_mut().ok_or(TORN)?.0 += 1;
                open.push((a, w, b));
            } else if step == Step::Split as u8 {
                let split = open.len().checked_sub(1 + self.link()?).ok_or(TORN)?;
                w = open[split].0;
                open.insert(split, (w, b, a));
                open.push((a, w, b));
                loops.push((split + 1, split + 1));
            } else {
                w = if step == Step::New as u8 {
                    let [a_at, b_at, behind_at] = [a, b, behind].map(|vertex| self.placed[vertex as usize]);
                    self.new_vertex(std::array::from_fn(|axis| a_at[axis] + b_at[axis] - behind_at[axis]))?
                } else {
                    self.known_vertex()?
                };
                open.push((a, w, b));
                open.push((w, b, a));
            }
            self.indices.extend([b, a, w]);
        }
        Ok(())
    }
}

/// An edge with a triangle read on one side: from, to, and that triangle's third vertex.
type Open = (u32, u32, u32);

pub(crate) fn read(bytes: &[u8]) -> Result<Read, String> {
    let mut bytes = Bytes(bytes);
    let vertices = bytes.count()?;
    let faces = bytes.count()?;
    let steps = bytes.count()?;
    let links = bytes.count()?;
    let mut grid = [0.0f32; 4];
    for value in &mut grid {
        *value = f32::from_le_bytes(bytes.word()?);
    }
    let [low_x, low_y, low_z, step] = grid;
    let low = [low_x, low_y, low_z];

    let mut face_runs = Vec::new();
    let mut start = 0u32;
    for _ in 0..faces {
        let face = bytes.count()? as u32;
        let count = bytes.count()? as u32;
        face_runs.push(FaceRun { face, start, count });
        start = start.checked_add(count).ok_or(TORN)?;
    }
    let residues = (0..5).map(|_| bytes.planes(vertices, 2)).collect::<Result<Vec<_>, _>>()?;
    let steps = bytes.take(steps)?.iter();
    let links = bytes.planes(links, 3)?.into_iter();
    let mut walked = Walked { residues, steps, links, placed: Vec::new(), indices: Vec::new() };
    for run in &face_runs {
        let end = (run.start + run.count) as usize * 3;
        while walked.indices.len() < end {
            let open = walked.seed()?;
            walked.spread(open)?;
        }
        if walked.indices.len() != end {
            return Err(TORN.to_string());
        }
    }

    let positions = walked.placed.iter().flat_map(|at| std::array::from_fn::<f32, 3, _>(|axis| low[axis] + at[axis] as f32 * step)).collect();
    let normals = walked.placed.iter().flat_map(|at| unfolded(at[3], at[4])).collect();
    Ok(Read { positions, normals, indices: walked.indices, face_runs })
}

/// A unit normal back from the square `mesh_walk::octahedral` unfolds it to.
fn unfolded(x: i32, y: i32) -> [f32; 3] {
    let half = ((1 << (NORMAL_BITS - 1)) - 1) as f32;
    let (x, y) = (x as f32 / half - 1.0, y as f32 / half - 1.0);
    let z = 1.0 - x.abs() - y.abs();
    let (x, y) = if z < 0.0 { ((1.0 - y.abs()).copysign(x), (1.0 - x.abs()).copysign(y)) } else { (x, y) };
    let length = (x * x + y * y + z * z).sqrt().max(f32::MIN_POSITIVE);
    [x / length, y / length, z / length]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared() -> (serde_json::Value, Vec<u8>) {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../eval/viewer-mesh.json");
        let shared: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let packed = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, shared["packed"].as_str().unwrap()).unwrap();
        (shared, packed)
    }

    /// The corners of each face's triangles, in an order and a rotation that do not depend on the walk.
    fn triangles(positions: &[f32], normals: &[f32], indices: &[u32], runs: &[FaceRun]) -> Vec<(u32, Vec<[i32; 6]>)> {
        let corner = |vertex: u32| {
            let at = vertex as usize * 3;
            std::array::from_fn(|axis| if axis < 3 { (positions[at + axis] * 100.0).round() as i32 } else { (normals[at + axis - 3] * 50.0).round() as i32 })
        };
        let mut found: Vec<(u32, Vec<[i32; 6]>)> = runs
            .iter()
            .flat_map(|run| (run.start..run.start + run.count).map(|t| (run.face, t as usize * 3)))
            .map(|(face, at)| {
                let mut corners: Vec<[i32; 6]> = indices[at..at + 3].iter().map(|vertex| corner(*vertex)).collect();
                let first = (0..3).min_by_key(|at| corners[*at]).unwrap();
                corners.rotate_left(first);
                (face, corners)
            })
            .collect();
        found.sort();
        found
    }

    #[test]
    fn the_shared_mesh_is_read_back_into_the_triangles_it_was_written_from() {
        let (shared, packed) = shared();
        let floats = |name: &str| -> Vec<f32> { serde_json::from_value(shared["mesh"][name].clone()).unwrap() };
        let indices: Vec<u32> = serde_json::from_value(shared["mesh"]["indices"].clone()).unwrap();
        let runs: Vec<FaceRun> = serde_json::from_value(shared["mesh"]["face_runs"].clone()).unwrap();
        let read = read(&packed).unwrap();
        assert_eq!(
            triangles(&read.positions, &read.normals, &read.indices, &read.face_runs),
            triangles(&floats("positions"), &floats("normals"), &indices, &runs)
        );
    }

    #[test]
    fn a_torn_mesh_is_refused_wherever_it_ends() {
        let (_, packed) = shared();
        for length in 0..packed.len() {
            assert!(read(&packed[..length]).is_err(), "{length} bytes of {} were read as a mesh", packed.len());
        }
        for at in 0..packed.len() {
            let mut spoiled = packed.clone();
            spoiled[at] ^= 0xff;
            let _ = read(&spoiled);
        }
    }
}
