//! A bounding volume hierarchy over a photo's triangles, binned by surface area, for the GPU to walk.

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

const BINS: usize = 16;
const LEAF: usize = 3;

/// `count` triangles from `first`, or with no triangles its two children at `first` and `first + 1`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable, Default)]
pub struct Node {
    pub lo: [f32; 3],
    pub first: u32,
    pub hi: [f32; 3],
    pub count: u32,
}

#[derive(Clone, Copy)]
struct Span {
    lo: Vec3,
    hi: Vec3,
    count: usize,
}

impl Span {
    const EMPTY: Span = Span { lo: Vec3::MAX, hi: Vec3::MIN, count: 0 };

    fn with(self, other: Span) -> Span {
        Span { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi), count: self.count + other.count }
    }

    fn cost(self) -> f32 {
        if self.count == 0 {
            return f32::INFINITY;
        }
        let d = self.hi - self.lo;
        (d.x * d.y + d.y * d.z + d.z * d.x) * self.count as f32
    }
}

/// The nodes, root first, and the triangles in the order the leaves count them.
pub fn build(boxes: &[(Vec3, Vec3)]) -> (Vec<Node>, Vec<u32>) {
    let mut order: Vec<u32> = (0..boxes.len() as u32).collect();
    let middle: Vec<Vec3> = boxes.iter().map(|(lo, hi)| (*lo + *hi) * 0.5).collect();
    let mut nodes = vec![Node::default()];
    let mut todo = vec![(0, 0, boxes.len())];
    while let Some((at, start, end)) = todo.pop() {
        let mut span = Span::EMPTY;
        let mut middles = Span::EMPTY;
        for &i in &order[start..end] {
            let (lo, hi) = boxes[i as usize];
            let m = middle[i as usize];
            span = span.with(Span { lo, hi, count: 1 });
            middles = middles.with(Span { lo: m, hi: m, count: 1 });
        }
        nodes[at] = Node { lo: span.lo.into(), hi: span.hi.into(), first: start as u32, count: (end - start) as u32 };
        if end - start <= LEAF {
            continue;
        }
        let bin_of = |i: u32, axis: usize| {
            let across = (middle[i as usize][axis] - middles.lo[axis]) / (middles.hi[axis] - middles.lo[axis]);
            ((across * BINS as f32) as usize).min(BINS - 1)
        };
        let mut best = (f32::INFINITY, 0, 0);
        for axis in (0..3).filter(|&a| middles.hi[a] > middles.lo[a]) {
            let mut bins = [Span::EMPTY; BINS];
            for &i in &order[start..end] {
                let (lo, hi) = boxes[i as usize];
                let bin = &mut bins[bin_of(i, axis)];
                *bin = bin.with(Span { lo, hi, count: 1 });
            }
            let mut above = [f32::INFINITY; BINS];
            let mut right = Span::EMPTY;
            for k in (1..BINS).rev() {
                right = right.with(bins[k]);
                above[k] = right.cost();
            }
            let mut left = Span::EMPTY;
            for k in 1..BINS {
                left = left.with(bins[k - 1]);
                let cost = left.cost() + above[k];
                if cost < best.0 {
                    best = (cost, axis, k);
                }
            }
        }
        let (cost, axis, k) = best;
        let split = if cost.is_finite() {
            order[start..end].sort_unstable_by_key(|&i| bin_of(i, axis) >= k);
            start + order[start..end].partition_point(|&i| bin_of(i, axis) < k)
        } else {
            (start + end) / 2
        };
        let left = nodes.len();
        nodes.extend([Node::default(), Node::default()]);
        nodes[at].first = left as u32;
        nodes[at].count = 0;
        todo.extend([(left, start, split), (left + 1, split, end)]);
    }
    (nodes, order)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_triangle_is_in_one_leaf_inside_its_box() {
        let boxes: Vec<(Vec3, Vec3)> = (0..500)
            .map(|i| {
                let at = Vec3::new((i * 37 % 101) as f32, (i * 53 % 89) as f32, if i < 40 { 0.0 } else { (i % 7) as f32 });
                (at, at + Vec3::ONE)
            })
            .collect();
        let (nodes, order) = build(&boxes);
        let mut seen = vec![0; boxes.len()];
        for n in nodes.iter().filter(|n| n.count > 0) {
            for &i in &order[n.first as usize..(n.first + n.count) as usize] {
                seen[i as usize] += 1;
                let (lo, hi) = boxes[i as usize];
                assert!(lo.cmpge(n.lo.into()).all() && hi.cmple(n.hi.into()).all());
            }
        }
        assert!(seen.iter().all(|&n| n == 1));
    }

    #[test]
    fn triangles_all_in_one_place_still_end_in_leaves() {
        let (nodes, _) = build(&vec![(Vec3::ZERO, Vec3::ONE); 50]);
        assert!(nodes.iter().all(|n| n.count as usize <= LEAF));
    }
}
