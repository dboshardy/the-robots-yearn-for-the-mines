//! Terrain generated from the session seed: ground height, impassable rock,
//! and the navigation grid built from it.
//!
//! The map is a square of `2 * half` meters split into `n x n` navigation
//! cells of [`NAV_CELL`] meters. Heights are stored per cell corner
//! (`(n + 1)^2` values) so the front end can build a mesh straight from them.

use crate::math::{mix64, V2};

/// Navigation cell size, meters.
pub const NAV_CELL: f32 = 2.0;
/// No rock within this radius of the Core: room for the starting base.
pub const BASE_CLEAR: f32 = 52.0;
/// How much rock cells are raised above the ground, meters (render only).
pub const ROCK_LIFT: f32 = 4.0;

pub struct Terrain {
    pub half: f32,
    pub cell: f32,
    /// Cells per side.
    pub n: usize,
    /// Walkable ground height per cell corner, `(n + 1)^2`, row-major by z.
    pub ground: Vec<f32>,
    /// Height to draw per corner: ground plus [`ROCK_LIFT`] at rock.
    pub render: Vec<f32>,
    /// Impassable cells, `n * n`, row-major by z.
    pub blocked: Vec<bool>,
}

/// Value noise in [0, 1] on a lattice of `scale` meters.
fn value_noise(seed: u64, p: V2, scale: f32) -> f32 {
    let x = p.x / scale;
    let y = p.y / scale;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let h = |ix: f32, iy: f32| -> f32 {
        let k = mix64(seed ^ ((ix as i64 as u64) << 32) ^ (iy as i64 as u64 & 0xffff_ffff));
        (k >> 40) as f32 / (1u64 << 24) as f32
    };
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (s(fx), s(fy));
    let a = h(x0, y0) + (h(x0 + 1.0, y0) - h(x0, y0)) * sx;
    let b = h(x0, y0 + 1.0) + (h(x0 + 1.0, y0 + 1.0) - h(x0, y0 + 1.0)) * sx;
    a + (b - a) * sy
}

impl Terrain {
    /// Flat, open ground; used by tests that do not care about terrain.
    pub fn flat(half: f32) -> Terrain {
        let n = (2.0 * half / NAV_CELL).round() as usize;
        Terrain {
            half,
            cell: NAV_CELL,
            n,
            ground: vec![0.0; (n + 1) * (n + 1)],
            render: vec![0.0; (n + 1) * (n + 1)],
            blocked: vec![false; n * n],
        }
    }

    /// Rolling ground, rock fields and ridges with passes, all from `seed`.
    /// The area around `core` stays clear, and every open cell can reach the
    /// Core (closed pockets are filled in).
    pub fn generate(seed: u64, half: f32, core: V2) -> Terrain {
        let mut t = Terrain::flat(half);
        let n = t.n;
        let s_height = mix64(seed ^ 0x7e11);
        let s_rock = mix64(seed ^ 0x40c4);
        let s_ridge = mix64(seed ^ 0x51d9);

        // Ground: two octaves, a few meters of relief, flattened near the base.
        for z in 0..=n {
            for x in 0..=n {
                let p = t.corner_pos(x, z);
                let h =
                    value_noise(s_height, p, 70.0) * 3.5 + value_noise(s_height ^ 1, p, 22.0) * 1.0;
                let near = (p.dist(core) / (BASE_CLEAR * 1.3)).min(1.0);
                t.ground[z * (n + 1) + x] = (h - 2.2) * near;
            }
        }

        // Rock fields: high spots of a coarse noise.
        for z in 0..n {
            for x in 0..n {
                let p = t.cell_center(z * n + x);
                let r =
                    value_noise(s_rock, p, 26.0) * 0.75 + value_noise(s_rock ^ 3, p, 9.0) * 0.25;
                t.blocked[z * n + x] = r > 0.7;
            }
        }

        // Ridges: 3 long walls of rock, each with one or two passes.
        let mut k = s_ridge;
        let mut rnd = || {
            k = mix64(k);
            (k >> 40) as f32 / (1u64 << 24) as f32
        };
        for _ in 0..3 {
            let a = rnd() * std::f32::consts::TAU;
            let r0 = 70.0 + rnd() * 50.0;
            let center = V2::from_angle(a) * r0;
            // Roughly tangent to the base, so it crosses enemy approaches.
            let dir = V2::from_angle(a + std::f32::consts::FRAC_PI_2 + (rnd() - 0.5) * 0.8);
            let len = 60.0 + rnd() * 60.0;
            let passes = [rnd() * 0.8 - 0.4, rnd() * 0.8 - 0.4];
            let width = 3.0 + rnd() * 2.0;
            let steps = (len / (NAV_CELL * 0.5)) as i32;
            for i in -steps / 2..=steps / 2 {
                let f = i as f32 / steps as f32; // -0.5 .. 0.5
                if passes.iter().any(|p| (f - p).abs() * len < 7.0) {
                    continue;
                }
                let c = center + dir * (f * len);
                let w = width * (0.7 + 0.3 * value_noise(s_ridge, c, 8.0));
                t.mark_disc(c, w);
            }
        }

        // Keep the base, and a margin at the map edge, clear.
        for c in 0..n * n {
            let p = t.cell_center(c);
            if p.dist(core) < BASE_CLEAR || p.x.abs() > half - 6.0 || p.y.abs() > half - 6.0 {
                t.blocked[c] = false;
            }
        }

        t.fill_unreachable(core);
        t.render = t.ground.clone();

        // Render height: lift corners inside rock. A corner shared with open
        // ground stays (nearly) down, so every open cell keeps a walkable,
        // un-lifted surface and the cliff face sits inside the rock cell.
        for z in 0..=n {
            for x in 0..=n {
                let mut rock = 0;
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (cx, cz) = (x as i32 - dx, z as i32 - dz);
                    if cx >= 0
                        && cz >= 0
                        && (cx as usize) < n
                        && (cz as usize) < n
                        && t.blocked[cz as usize * n + cx as usize]
                    {
                        rock += 1;
                    }
                }
                let lift = match rock {
                    4 => 1.0,
                    3 => 0.15,
                    _ => 0.0,
                };
                if lift > 0.0 {
                    let p = t.corner_pos(x, z);
                    let jag = 0.6 + 0.4 * value_noise(s_rock ^ 7, p, 3.0);
                    t.render[z * (n + 1) + x] += ROCK_LIFT * jag * lift;
                }
            }
        }
        t
    }

    fn mark_disc(&mut self, c: V2, r: f32) {
        let n = self.n as i32;
        let (cx, cz) = self.cell_xz(c);
        let rr = (r / self.cell).ceil() as i32 + 1;
        for z in cz - rr..=cz + rr {
            for x in cx - rr..=cx + rr {
                if x < 0 || z < 0 || x >= n || z >= n {
                    continue;
                }
                let i = z as usize * self.n + x as usize;
                if self.cell_center(i).dist(c) <= r {
                    self.blocked[i] = true;
                }
            }
        }
    }

    /// Blocks every open cell that cannot reach `goal`.
    fn fill_unreachable(&mut self, goal: V2) {
        let n = self.n;
        let mut seen = vec![false; n * n];
        let Some(start) = self.cell_of(goal) else {
            return;
        };
        let mut stack = vec![start];
        seen[start] = true;
        while let Some(c) = stack.pop() {
            for nb in self.neighbors4(c) {
                if !seen[nb] && !self.blocked[nb] {
                    seen[nb] = true;
                    stack.push(nb);
                }
            }
        }
        for (b, s) in self.blocked.iter_mut().zip(&seen) {
            *b |= !s;
        }
    }

    pub fn neighbors4(&self, c: usize) -> impl Iterator<Item = usize> {
        let n = self.n;
        let (x, z) = (c % n, c / n);
        let mut out = [usize::MAX; 4];
        if x > 0 {
            out[0] = c - 1;
        }
        if x + 1 < n {
            out[1] = c + 1;
        }
        if z > 0 {
            out[2] = c - n;
        }
        if z + 1 < n {
            out[3] = c + n;
        }
        out.into_iter().filter(|&v| v != usize::MAX)
    }

    pub fn corner_pos(&self, x: usize, z: usize) -> V2 {
        V2::new(
            -self.half + x as f32 * self.cell,
            -self.half + z as f32 * self.cell,
        )
    }

    /// Cell coordinates of a point, unclamped.
    pub fn cell_xz(&self, p: V2) -> (i32, i32) {
        (
            ((p.x + self.half) / self.cell).floor() as i32,
            ((p.y + self.half) / self.cell).floor() as i32,
        )
    }

    pub fn cell_of(&self, p: V2) -> Option<usize> {
        let (x, z) = self.cell_xz(p);
        if x < 0 || z < 0 || x >= self.n as i32 || z >= self.n as i32 {
            None
        } else {
            Some(z as usize * self.n + x as usize)
        }
    }

    pub fn cell_center(&self, c: usize) -> V2 {
        let (x, z) = (c % self.n, c / self.n);
        V2::new(
            -self.half + (x as f32 + 0.5) * self.cell,
            -self.half + (z as f32 + 0.5) * self.cell,
        )
    }

    /// True for rock and for points off the map.
    pub fn is_blocked(&self, p: V2) -> bool {
        self.cell_of(p).is_none_or(|c| self.blocked[c])
    }

    /// Walkable ground height at a point, bilinear between corners.
    pub fn height_at(&self, p: V2) -> f32 {
        let n = self.n;
        let fx = ((p.x + self.half) / self.cell).clamp(0.0, n as f32 - 1e-3);
        let fz = ((p.y + self.half) / self.cell).clamp(0.0, n as f32 - 1e-3);
        let (x, z) = (fx as usize, fz as usize);
        let (tx, tz) = (fx - x as f32, fz - z as f32);
        let w = n + 1;
        let h00 = self.ground[z * w + x];
        let h10 = self.ground[z * w + x + 1];
        let h01 = self.ground[(z + 1) * w + x];
        let h11 = self.ground[(z + 1) * w + x + 1];
        let a = h00 + (h10 - h00) * tx;
        let b = h01 + (h11 - h01) * tx;
        a + (b - a) * tz
    }

    /// Nearest open cell center to `p`, searching outward ring by ring.
    pub fn nearest_open(&self, p: V2) -> Option<V2> {
        let (cx, cz) = self.cell_xz(p);
        let n = self.n as i32;
        for r in 0..n {
            let mut best: Option<(f32, usize)> = None;
            for z in cz - r..=cz + r {
                for x in cx - r..=cx + r {
                    if (z - cz).abs() != r && (x - cx).abs() != r {
                        continue;
                    }
                    if x < 0 || z < 0 || x >= n || z >= n {
                        continue;
                    }
                    let c = z as usize * self.n + x as usize;
                    if !self.blocked[c] {
                        let d = self.cell_center(c).dist2(p);
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, c));
                        }
                    }
                }
            }
            if let Some((_, c)) = best {
                return Some(self.cell_center(c));
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_terrain_is_connected_and_clear_at_the_base() {
        for seed in [1u64, 7, 99, 1234] {
            let t = Terrain::generate(seed, 160.0, V2::ZERO);
            assert!(!t.is_blocked(V2::ZERO));
            for a in 0..16 {
                let p = V2::from_angle(a as f32 * 0.4) * (BASE_CLEAR - 2.0);
                assert!(!t.is_blocked(p), "seed {seed}: base area blocked at {p:?}");
            }
            let rock = t.blocked.iter().filter(|b| **b).count() as f32 / t.blocked.len() as f32;
            assert!(rock > 0.03 && rock < 0.4, "seed {seed}: rock share {rock}");
        }
    }

    #[test]
    fn same_seed_same_terrain() {
        let a = Terrain::generate(5, 160.0, V2::ZERO);
        let b = Terrain::generate(5, 160.0, V2::ZERO);
        let c = Terrain::generate(6, 160.0, V2::ZERO);
        assert_eq!(a.blocked, b.blocked);
        assert_eq!(a.ground, b.ground);
        assert_ne!(a.blocked, c.blocked);
    }
}
