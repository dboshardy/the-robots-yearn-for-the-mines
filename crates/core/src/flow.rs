//! Flow fields: for one goal, the walking distance from every navigation
//! cell and the direction to walk. Thousands of units share one field, so
//! pathing costs one lookup per unit per tick.

use std::cmp::Ordering;
use std::collections::BinaryHeap;

use crate::math::V2;
use crate::terrain::Terrain;

/// Distance value for cells that cannot reach the goal.
pub const UNREACHABLE: f32 = f32::INFINITY;

pub struct FlowField {
    /// Walking distance to the goal, meters, per cell.
    pub dist: Vec<f32>,
    /// Unit direction toward the goal per cell (zero at the goal and on rock).
    pub dir: Vec<V2>,
}

#[derive(PartialEq)]
struct Item(f32, usize);
impl Eq for Item {}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Item {
    // Min-heap on distance; ties broken by cell index for determinism.
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}

const DIAG: f32 = std::f32::consts::SQRT_2;
const STEPS: [(i32, i32, f32); 8] = [
    (1, 0, 1.0),
    (-1, 0, 1.0),
    (0, 1, 1.0),
    (0, -1, 1.0),
    (1, 1, DIAG),
    (1, -1, DIAG),
    (-1, 1, DIAG),
    (-1, -1, DIAG),
];

impl FlowField {
    /// Field over open terrain only.
    pub fn build(t: &Terrain, goals: &[usize]) -> FlowField {
        FlowField::build_with(t, &[], goals)
    }

    /// Dijkstra from the goal cells over 8 neighbors. `extra` (empty, or one
    /// value per cell) adds a cost in meters for entering a cell; infinity
    /// makes it impassable. Diagonal steps are allowed only when both side
    /// cells are open and free of extra cost, so paths never cut corners of
    /// rock or structures.
    pub fn build_with(t: &Terrain, extra: &[f32], goals: &[usize]) -> FlowField {
        let ex = |c: usize| if extra.is_empty() { 0.0 } else { extra[c] };
        let closed = |c: usize| t.blocked[c] || ex(c) == f32::INFINITY;
        let corner = |c: usize| t.blocked[c] || ex(c) > 0.0;
        let n = t.n as i32;
        let mut dist = vec![UNREACHABLE; t.n * t.n];
        let mut heap = BinaryHeap::new();
        for &g in goals {
            if !closed(g) {
                dist[g] = 0.0;
                heap.push(Item(0.0, g));
            }
        }
        while let Some(Item(d, c)) = heap.pop() {
            if d > dist[c] {
                continue;
            }
            let (x, z) = ((c % t.n) as i32, (c / t.n) as i32);
            for (dx, dz, w) in STEPS {
                let (nx, nz) = (x + dx, z + dz);
                if nx < 0 || nz < 0 || nx >= n || nz >= n {
                    continue;
                }
                let nc = nz as usize * t.n + nx as usize;
                if closed(nc) {
                    continue;
                }
                if dx != 0 && dz != 0 {
                    let a = z as usize * t.n + nx as usize;
                    let b = nz as usize * t.n + x as usize;
                    if corner(a) || corner(b) {
                        continue;
                    }
                }
                let nd = d + w * t.cell + ex(nc);
                if nd < dist[nc] {
                    dist[nc] = nd;
                    heap.push(Item(nd, nc));
                }
            }
        }

        // Direction: down the distance gradient, using the same moves.
        let mut dir = vec![V2::ZERO; t.n * t.n];
        for c in 0..t.n * t.n {
            if closed(c) || dist[c] == 0.0 || dist[c] == UNREACHABLE {
                continue;
            }
            let (x, z) = ((c % t.n) as i32, (c / t.n) as i32);
            let mut best = (dist[c], V2::ZERO);
            for (dx, dz, _) in STEPS {
                let (nx, nz) = (x + dx, z + dz);
                if nx < 0 || nz < 0 || nx >= n || nz >= n {
                    continue;
                }
                let nc = nz as usize * t.n + nx as usize;
                if closed(nc) {
                    continue;
                }
                if dx != 0 && dz != 0 {
                    let a = z as usize * t.n + nx as usize;
                    let b = nz as usize * t.n + x as usize;
                    if corner(a) || corner(b) {
                        continue;
                    }
                }
                if dist[nc] < best.0 {
                    best = (dist[nc], V2::new(dx as f32, dz as f32).norm());
                }
            }
            dir[c] = best.1;
        }
        FlowField { dist, dir }
    }

    /// Field toward the open cells within `radius` of `goal` (at least the
    /// nearest open cell).
    pub fn toward(t: &Terrain, goal: V2, radius: f32) -> FlowField {
        FlowField::toward_with(t, &[], goal, radius)
    }

    /// As `toward`, with extra cell costs (see `build_with`). Goal cells
    /// must be open and free of extra cost.
    pub fn toward_with(t: &Terrain, extra: &[f32], goal: V2, radius: f32) -> FlowField {
        let free = |c: usize| !t.blocked[c] && (extra.is_empty() || extra[c] == 0.0);
        let mut goals: Vec<usize> = (0..t.n * t.n)
            .filter(|&c| free(c) && t.cell_center(c).dist(goal) <= radius)
            .collect();
        if goals.is_empty() {
            if let Some(c) = t.nearest_open(goal).and_then(|p| t.cell_of(p)) {
                goals.push(c);
            }
        }
        FlowField::build_with(t, extra, &goals)
    }

    /// Smoothed direction at `p`: the 4 nearest cell directions blended
    /// bilinearly. Zero where no cell has a direction.
    pub fn sample(&self, t: &Terrain, p: V2) -> V2 {
        let fx = (p.x + t.half) / t.cell - 0.5;
        let fz = (p.y + t.half) / t.cell - 0.5;
        let (x0, z0) = (fx.floor() as i32, fz.floor() as i32);
        let (tx, tz) = (fx - x0 as f32, fz - z0 as f32);
        let mut acc = V2::ZERO;
        for (dx, dz, w) in [
            (0, 0, (1.0 - tx) * (1.0 - tz)),
            (1, 0, tx * (1.0 - tz)),
            (0, 1, (1.0 - tx) * tz),
            (1, 1, tx * tz),
        ] {
            let (x, z) = (x0 + dx, z0 + dz);
            if x < 0 || z < 0 || x >= t.n as i32 || z >= t.n as i32 {
                continue;
            }
            acc += self.dir[z as usize * t.n + x as usize] * w;
        }
        let own = t.cell_of(p).map(|c| self.dir[c]).unwrap_or(V2::ZERO);
        // Blending can cancel out next to rock; fall back to the cell's own.
        let a = acc.norm();
        if a == V2::ZERO {
            own
        } else {
            a
        }
    }

    /// Walking distance from `p` to the goal, meters.
    pub fn dist_at(&self, t: &Terrain, p: V2) -> f32 {
        t.cell_of(p).map(|c| self.dist[c]).unwrap_or(UNREACHABLE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn path_goes_around_a_wall() {
        let mut t = Terrain::flat(20.0);
        // Wall across x = 0 from z = -20 to z = 14; the gap is at the top.
        for c in 0..t.n * t.n {
            let p = t.cell_center(c);
            if p.x.abs() < 1.5 && p.y < 14.0 {
                t.blocked[c] = true;
            }
        }
        let f = FlowField::toward(&t, V2::new(10.0, 0.0), 1.0);
        // Walk from the left side; must get there through the gap.
        let mut p = V2::new(-10.0, 0.0);
        let mut max_z = p.y;
        for _ in 0..400 {
            let d = f.sample(&t, p);
            if d == V2::ZERO {
                break;
            }
            p += d * 0.5;
            assert!(!t.is_blocked(p), "walked into rock at {p:?}");
            max_z = max_z.max(p.y);
        }
        assert!(p.dist(V2::new(10.0, 0.0)) < 3.0, "ended at {p:?}");
        assert!(max_z > 13.0, "did not use the gap, max z {max_z}");
    }
}
