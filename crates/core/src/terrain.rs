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
/// How much rock cells are raised above the ground, meters (render only);
/// scaled by noise between about 0.35 and 1.5 times.
pub const ROCK_LIFT: f32 = 7.0;
/// Extra width over which a levelled clear area blends into the hills,
/// meters; keeps the slope around it walkable.
pub const CLEAR_BLEND: f32 = 45.0;
/// Ground height at the map edge, meters.
pub const EDGE_HEIGHT: f32 = -2.0;
/// Rocky ground rises toward rock: talus height at the rock's foot, meters.
pub const TALUS: f32 = 4.0;
/// Steepest ground slope, rise per meter (about 37 degrees).
pub const MAX_SLOPE: f32 = 0.75;
/// Conveyor decks are sampled every `DECK_STEP` meters and climb or fall
/// at most `DECK_GRADE` meters per meter; where the ground drops faster,
/// the deck stays up on scaffolding.
pub const DECK_STEP: f32 = 2.0;
pub const DECK_GRADE: f32 = 0.22;

/// A ring segment of rock around a point, with passes cut through it.
#[derive(Clone, Debug)]
pub struct RockArc {
    pub center: V2,
    pub radius: f32,
    /// Half thickness, meters.
    pub width: f32,
    /// First angle and angular length, radians.
    pub start: f32,
    pub span: f32,
    /// Pass directions, radians.
    pub passes: Vec<f32>,
    /// Pass width, meters.
    pub pass_width: f32,
}

/// What the map generator asks of the terrain.
#[derive(Clone, Debug, Default)]
pub struct TerrainPlan {
    /// Flattened areas with no rock: (center, radius).
    pub clear: Vec<(V2, f32)>,
    pub arcs: Vec<RockArc>,
    /// Single rock discs: (center, radius).
    pub outcrops: Vec<(V2, f32)>,
    /// Every open cell can reach this point.
    pub anchor: V2,
    /// Random long ridges with passes.
    pub ridges: u32,
}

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

/// Box blur of an `n x n` grid with radius `r` cells, rows then columns.
fn box_blur(src: &[f32], n: usize, r: usize) -> Vec<f32> {
    let pass = |src: &[f32], horizontal: bool| -> Vec<f32> {
        let mut out = vec![0.0; n * n];
        for a in 0..n {
            for b in 0..n {
                let lo = b.saturating_sub(r);
                let hi = (b + r).min(n - 1);
                let mut s = 0.0;
                for k in lo..=hi {
                    s += if horizontal {
                        src[a * n + k]
                    } else {
                        src[k * n + a]
                    };
                }
                let v = s / (hi - lo + 1) as f32;
                if horizontal {
                    out[a * n + b] = v;
                } else {
                    out[b * n + a] = v;
                }
            }
        }
        out
    };
    pass(&pass(src, true), false)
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

/// Ground height before rock and clear areas: broad highlands and basins,
/// ridged hills with valleys between them, rolling ground and small bumps.
/// About 90 m from lowest to highest.
fn relief(seed: u64, p: V2) -> f32 {
    let broad = value_noise(seed, p, 200.0) * 46.0;
    // Ridged noise: peaks where the noise crosses its middle. The abs is
    // softened so ridge crests are rounded, not knife edges.
    let v = value_noise(seed ^ 1, p, 110.0) * 2.0 - 1.0;
    let r = 1.0 - ((v * v + 0.03).sqrt() - 0.17);
    let ridges = r * r * 24.0;
    let hills = value_noise(seed ^ 4, p, 55.0) * 18.0;
    let roll = value_noise(seed ^ 2, p, 18.0) * 3.0;
    let bumps = value_noise(seed ^ 3, p, 7.0) * 0.5;
    broad + ridges + hills + roll + bumps - 48.0
}

/// Smooth step from 0 at `e0` to 1 at `e1`.
fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Deck height `d` meters along a conveyor of length `len` with deck
/// profile `deck` (from [`Terrain::deck_profile`]).
pub fn deck_at(deck: &[f32], len: f32, d: f32) -> f32 {
    if deck.len() < 2 || len <= 0.0 {
        return deck.first().copied().unwrap_or(0.0);
    }
    let f = (d / len).clamp(0.0, 1.0) * (deck.len() - 1) as f32;
    let i = (f as usize).min(deck.len() - 2);
    let t = f - i as f32;
    deck[i] + (deck[i + 1] - deck[i]) * t
}

impl Terrain {
    /// Deck heights of a conveyor from `a` to `b`, sampled every
    /// [`DECK_STEP`] meters (both ends included): the lowest profile that
    /// never dips below the ground and never climbs or falls faster than
    /// [`DECK_GRADE`]. Where it sits above the ground the conveyor stands
    /// on scaffolding.
    pub fn deck_profile(&self, a: V2, b: V2) -> Vec<f32> {
        let len = a.dist(b);
        let steps = ((len / DECK_STEP).ceil() as usize).max(1);
        let ds = len / steps as f32;
        let mut h: Vec<f32> = (0..=steps)
            .map(|i| self.height_at(a.lerp(b, i as f32 / steps as f32)))
            .collect();
        let g = DECK_GRADE * ds;
        for i in 1..h.len() {
            h[i] = h[i].max(h[i - 1] - g);
        }
        for i in (0..h.len() - 1).rev() {
            h[i] = h[i].max(h[i + 1] - g);
        }
        h
    }

    /// Meters of scaffolding under a conveyor from `a` to `b`: the summed
    /// height of the deck above the ground at each sample, times the
    /// sample spacing (square meters of trestle side).
    pub fn scaffold(&self, a: V2, b: V2) -> f32 {
        let deck = self.deck_profile(a, b);
        let steps = deck.len() - 1;
        let ds = a.dist(b) / steps.max(1) as f32;
        deck.iter()
            .enumerate()
            .map(|(i, &y)| (y - self.height_at(a.lerp(b, i as f32 / steps.max(1) as f32))).max(0.0))
            .sum::<f32>()
            * ds
    }

    /// Final ground from the raw relief: rises toward rock (talus), then
    /// each clear area is levelled to the height at its center, blending
    /// back into the hills over the next 80% of its radius plus
    /// [`CLEAR_BLEND`] meters.
    fn shape_ground(&mut self, raw: &[f32], plan: &TerrainPlan) {
        let n = self.n;
        // Rock mask blurred over about 8 m: 1 inside wide rock, falling off
        // outside it.
        let mut m: Vec<f32> = self
            .blocked
            .iter()
            .map(|&b| if b { 1.0 } else { 0.0 })
            .collect();
        for _ in 0..2 {
            m = box_blur(&m, n, 4);
        }
        let w = n + 1;
        for z in 0..=n {
            for x in 0..=n {
                let mut acc = 0.0;
                let mut cnt = 0.0;
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (cx, cz) = (x as i32 - dx, z as i32 - dz);
                    if cx >= 0 && cz >= 0 && (cx as usize) < n && (cz as usize) < n {
                        acc += m[cz as usize * n + cx as usize];
                        cnt += 1.0;
                    }
                }
                let talus = if cnt > 0.0 { acc / cnt } else { 0.0 };
                let h = raw[z * w + x] + TALUS * smooth(0.0, 0.8, talus);
                // Toward the map edge the ground settles to EDGE_HEIGHT, so
                // it meets the backdrop the front end draws past the edge.
                let p = self.corner_pos(x, z);
                let e = smooth(self.half - 80.0, self.half - 4.0, p.x.abs().max(p.y.abs()));
                self.ground[z * w + x] = h + (EDGE_HEIGHT - h) * e;
            }
        }
        for &(c, r) in &plan.clear {
            let target = self.height_at(c);
            // Only the building area is levelled; a wide clear area (an open
            // plain) keeps its hills past it.
            let flat = r.min(BASE_CLEAR);
            for z in 0..=n {
                for x in 0..=n {
                    let d = self.corner_pos(x, z).dist(c);
                    let outer = flat + CLEAR_BLEND;
                    if d > outer {
                        continue;
                    }
                    let k = smooth(flat, outer, d);
                    let g = &mut self.ground[z * w + x];
                    *g = target + (*g - target) * k;
                }
            }
        }
        // Slump: where neighbouring corners differ by more than MAX_SLOPE
        // per cell, both move toward each other, so no slope is steeper than
        // units can climb. Level areas are untouched.
        let lim = MAX_SLOPE * self.cell;
        for _ in 0..200 {
            let mut moved = false;
            for z in 0..=n {
                for x in 0..=n {
                    let i = z * w + x;
                    for j in [i + 1, i + w] {
                        if (j == i + 1 && x == n) || j >= w * w {
                            continue;
                        }
                        let d = self.ground[j] - self.ground[i];
                        if d.abs() > lim {
                            let e = (d.abs() - lim) * 0.5 * d.signum();
                            self.ground[i] += e;
                            self.ground[j] -= e;
                            moved = true;
                        }
                    }
                }
            }
            if !moved {
                break;
            }
        }
    }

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
        Terrain::generate_plan(
            seed,
            half,
            &TerrainPlan {
                clear: vec![(core, BASE_CLEAR)],
                arcs: Vec::new(),
                outcrops: Vec::new(),
                anchor: core,
                ridges: 3,
            },
        )
    }

    /// Terrain from a plan: noise rock and random ridges, then the plan's
    /// rock arcs and outcrops, then its clear areas. Every open cell can
    /// reach `plan.anchor`, and so can every clear area.
    pub fn generate_plan(seed: u64, half: f32, plan: &TerrainPlan) -> Terrain {
        let mut t = Terrain::flat(half);
        let n = t.n;
        let s_height = mix64(seed ^ 0x7e11);
        let s_rock = mix64(seed ^ 0x40c4);
        let s_ridge = mix64(seed ^ 0x51d9);

        // Ground: raw relief now; rock talus and flattened clear areas are
        // applied once the rock is final (below).
        let raw: Vec<f32> = (0..(n + 1) * (n + 1))
            .map(|i| relief(s_height, t.corner_pos(i % (n + 1), i / (n + 1))))
            .collect();

        // Rock fields: high spots of a coarse noise.
        for z in 0..n {
            for x in 0..n {
                let p = t.cell_center(z * n + x);
                let r =
                    value_noise(s_rock, p, 26.0) * 0.75 + value_noise(s_rock ^ 3, p, 9.0) * 0.25;
                t.blocked[z * n + x] = r > 0.7;
            }
        }

        // Ridges: long walls of rock, each with one or two passes.
        let mut k = s_ridge;
        let mut rnd = || {
            k = mix64(k);
            (k >> 40) as f32 / (1u64 << 24) as f32
        };
        for _ in 0..plan.ridges {
            let center = V2::new(
                (rnd() * 2.0 - 1.0) * half * 0.8,
                (rnd() * 2.0 - 1.0) * half * 0.8,
            );
            let dir = V2::from_angle(rnd() * std::f32::consts::TAU);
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

        // Rock arcs around sites, with passes cut through.
        for arc in &plan.arcs {
            let steps = (arc.radius * arc.span / (NAV_CELL * 0.5)).ceil() as i32;
            for i in 0..=steps {
                let a = arc.start + arc.span * i as f32 / steps as f32;
                let on_pass = arc.passes.iter().any(|&p| {
                    crate::math::angle_diff(a, p).abs() * arc.radius < arc.pass_width * 0.5
                });
                if on_pass {
                    continue;
                }
                let c = arc.center + V2::from_angle(a) * arc.radius;
                let w = arc.width * (0.75 + 0.25 * value_noise(s_ridge ^ 9, c, 7.0));
                t.mark_disc(c, w);
            }
        }
        for &(c, r) in &plan.outcrops {
            t.mark_disc(c, r);
        }

        // Clear areas, pass corridors, and a margin at the map edge.
        for arc in &plan.arcs {
            for &p in &arc.passes {
                let d = V2::from_angle(p);
                let mut r = arc.radius - arc.width - 14.0;
                while r < arc.radius + arc.width + 24.0 {
                    t.clear_disc(arc.center + d * r, arc.pass_width * 0.5);
                    r += NAV_CELL * 0.5;
                }
            }
        }
        for &(c, r) in &plan.clear {
            t.clear_disc(c, r);
        }
        for c in 0..n * n {
            let p = t.cell_center(c);
            if p.x.abs() > half - 6.0 || p.y.abs() > half - 6.0 {
                t.blocked[c] = false;
            }
        }

        // Every clear area must reach the anchor: cut a straight corridor
        // for any that cannot.
        for _ in 0..3 {
            let reach = t.reachable_from(plan.anchor);
            let mut cut = false;
            for &(c, _) in &plan.clear {
                if let Some(i) = t.cell_of(c) {
                    if !reach[i] {
                        t.clear_line(c, plan.anchor, 3.0);
                        cut = true;
                    }
                }
            }
            if !cut {
                break;
            }
        }
        t.fill_unreachable(plan.anchor);
        t.shape_ground(&raw, plan);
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
                    let jag = 0.55 + 0.45 * value_noise(s_rock ^ 7, p, 3.0);
                    let mass = 0.6 + 0.9 * value_noise(s_rock ^ 11, p, 18.0);
                    t.render[z * (n + 1) + x] += ROCK_LIFT * jag * mass * lift;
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

    fn clear_disc(&mut self, c: V2, r: f32) {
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
                    self.blocked[i] = false;
                }
            }
        }
    }

    fn clear_line(&mut self, a: V2, b: V2, r: f32) {
        let steps = (a.dist(b) / (self.cell * 0.5)).ceil().max(1.0) as usize;
        for s in 0..=steps {
            self.clear_disc(a.lerp(b, s as f32 / steps as f32), r);
        }
    }

    /// Open cells 4-connected to `goal`.
    pub fn reachable_from(&self, goal: V2) -> Vec<bool> {
        let n = self.n;
        let mut seen = vec![false; n * n];
        let Some(start) = self.cell_of(goal) else {
            return seen;
        };
        if self.blocked[start] {
            return seen;
        }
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
        seen
    }

    /// Blocks every open cell that cannot reach `goal`.
    fn fill_unreachable(&mut self, goal: V2) {
        let seen = self.reachable_from(goal);
        if !seen.iter().any(|s| *s) {
            return;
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
    fn ground_has_hills_and_the_base_is_level() {
        for seed in [3, 7, 11, 19, 23] {
            check_hills(&Terrain::generate(seed, 300.0, V2::ZERO));
        }
    }

    fn check_hills(t: &Terrain) {
        let lo = t.ground.iter().copied().fold(f32::MAX, f32::min);
        let hi = t.ground.iter().copied().fold(f32::MIN, f32::max);
        assert!(hi - lo > 12.0, "relief {}", hi - lo);
        // The Core's clear area is level within half a meter.
        let c = t.height_at(V2::ZERO);
        for k in 0..16 {
            let p = V2::from_angle(k as f32 * 0.4) * (BASE_CLEAR * 0.9);
            assert!((t.height_at(p) - c).abs() < 0.5);
        }
        // Slopes stay walkable: no corner-to-corner rise above 40 degrees.
        let w = t.n + 1;
        for z in 0..t.n {
            for x in 0..t.n {
                let d = (t.ground[z * w + x + 1] - t.ground[z * w + x]).abs();
                assert!(
                    d / t.cell < 0.84,
                    "slope {} at {:?}",
                    d / t.cell,
                    t.corner_pos(x, z)
                );
            }
        }
    }

    #[test]
    fn conveyor_deck_never_dips_below_ground_and_keeps_its_grade() {
        let t = Terrain::generate(3, 300.0, V2::ZERO);
        let (a, b) = (V2::new(-200.0, 80.0), V2::new(150.0, -120.0));
        let deck = t.deck_profile(a, b);
        let steps = deck.len() - 1;
        let ds = a.dist(b) / steps as f32;
        for (i, &y) in deck.iter().enumerate() {
            let g = t.height_at(a.lerp(b, i as f32 / steps as f32));
            assert!(y >= g - 1e-4);
        }
        for w in deck.windows(2) {
            assert!((w[1] - w[0]).abs() <= DECK_GRADE * ds + 1e-4);
        }
        assert!(t.scaffold(a, b) >= 0.0);
        let flat = Terrain::flat(100.0);
        assert_eq!(flat.scaffold(V2::new(-50.0, 0.0), V2::new(50.0, 0.0)), 0.0);
        let d = flat.deck_profile(V2::new(-50.0, 0.0), V2::new(50.0, 0.0));
        assert_eq!(deck_at(&d, 100.0, 37.0), 0.0);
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
