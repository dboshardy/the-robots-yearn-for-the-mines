//! Terrain generated from the session seed: ground height, impassable rock,
//! and the navigation grid built from it.
//!
//! The map is a square of `2 * half` meters split into `n x n` navigation
//! cells of [`NAV_CELL`] meters. Heights are stored per cell corner
//! (`(n + 1)^2` values) so the front end can build a mesh straight from them.

use crate::biome::{Biome, Craters};
use crate::math::{mix64, Rng, V2};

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
/// at most `DECK_GRADE` meters per meter (35 degrees); where the ground is
/// steeper they zigzag, turning up to `ZIGZAG_WIDTH` meters off the line.
pub const DECK_STEP: f32 = 2.0;
pub const DECK_GRADE: f32 = 0.7;
pub const ZIGZAG_WIDTH: f32 = 2.5;
/// Water stays this far below clear areas and the map edge, meters.
pub const WATER_CLEARANCE: f32 = 1.5;
/// Conveyor decks over open water stand this high above it, meters.
pub const WATER_DECK: f32 = 1.0;
/// Water no deeper than this over a whole cell is walkable, meters.
pub const SHALLOW: f32 = 0.6;
/// How far glacier crevasses drop below the ice, meters (render only).
pub const CREVASSE_DEPTH: f32 = 5.0;
/// Crater radius range, meters.
pub const CRATER_MIN: f32 = 4.0;
pub const CRATER_MAX: f32 = 42.0;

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
    pub biome: Biome,
    pub craters: Craters,
    /// Share of the map's ground below the water level, 0 to 1 (capped so
    /// clear areas and the map edge stay dry).
    pub water: f32,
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
    /// Crater ejecta per corner, 0 to 1 (render only: lighter ground).
    pub tint: Vec<f32>,
    /// Cells under water or ice, `n * n`. Nothing is built on them; deep
    /// water is also `blocked`.
    pub wet: Vec<bool>,
    /// Water surface height, if the map has water.
    pub water_level: Option<f32>,
    /// The water is frozen: flat ice, walkable.
    pub frozen: bool,
    /// Cells with trees at the start, `n * n` (the world keeps the current
    /// cover: building clears trees).
    pub trees: Vec<bool>,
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

/// Ground height before rock and clear areas, by biome. The forests have
/// broad highlands and basins, ridged hills with valleys between them,
/// rolling ground and small bumps (about 90 m from lowest to highest); the
/// cratered plain and tundra are lower and gentler, the glacier smooth, and
/// the desert has long dunes across the wind.
fn relief(biome: Biome, seed: u64, p: V2) -> f32 {
    let broad = value_noise(seed, p, 200.0) * 46.0;
    // Ridged noise: peaks where the noise crosses its middle. The abs is
    // softened so ridge crests are rounded, not knife edges.
    let v = value_noise(seed ^ 1, p, 110.0) * 2.0 - 1.0;
    let r = 1.0 - ((v * v + 0.03).sqrt() - 0.17);
    let ridges = r * r * 24.0;
    let hills = value_noise(seed ^ 4, p, 55.0) * 18.0;
    let roll = value_noise(seed ^ 2, p, 18.0) * 3.0;
    let bumps = value_noise(seed ^ 3, p, 7.0) * 0.5;
    match biome {
        Biome::TemperateForest => broad + ridges + hills + roll + bumps - 48.0,
        Biome::Rainforest => broad * 0.8 + ridges * 1.3 + hills * 1.3 + roll + bumps - 52.0,
        Biome::Cratered => (broad + hills) * 0.45 + roll * 0.8 + bumps - 22.0,
        Biome::Tundra => broad * 0.3 + hills * 0.35 + roll * 1.2 + bumps - 15.0,
        Biome::Glacier => broad * 0.7 + ridges * 0.4 + hills * 0.2 - 30.0,
        Biome::Desert => {
            // Dunes: a gentle windward face up to the crest, then a steep lee
            // face; crests bend with the noise and vary in height.
            let wind = V2::from_angle(
                (mix64(seed ^ 0xd0e) >> 40) as f32 / (1u64 << 24) as f32 * std::f32::consts::TAU,
            );
            let u = p.dot(wind) / 38.0 + value_noise(seed ^ 6, p, 90.0) * 3.0;
            let f = u - u.floor();
            let dune = if f < 0.75 { f / 0.75 } else { (1.0 - f) / 0.25 };
            let amp = 3.0 + 5.0 * value_noise(seed ^ 7, p, 120.0);
            broad * 0.4 + smooth(0.0, 1.0, dune) * amp + bumps * 0.4 - 18.0
        }
    }
}

/// Water level that puts `share` of the corners in `ground` under water,
/// kept [`WATER_CLEARANCE`] below the map edge; `None` without water.
fn water_level_for(ground: &[f32], share: f32) -> Option<f32> {
    if share <= 0.0 {
        return None;
    }
    let mut hs = ground.to_vec();
    hs.sort_by(f32::total_cmp);
    let level = hs[((hs.len() - 1) as f32 * share.min(0.6)) as usize];
    Some(level.min(EDGE_HEIGHT - WATER_CLEARANCE))
}

/// Crater height profile at distance `d` from the center of a crater of
/// radius `r`: a bowl `0.3 r` deep inside a rim `0.08 r` high that falls
/// off by `2.2 r`.
fn crater_profile(d: f32, r: f32) -> f32 {
    let (deep, rim) = (0.3 * r, 0.08 * r);
    if d < r {
        -deep + (deep + rim) * (d / r) * (d / r)
    } else if d < 2.2 * r {
        let k = 1.0 - (d - r) / (1.2 * r);
        rim * k * k
    } else {
        0.0
    }
}

/// Smooth step from 0 at `e0` to 1 at `e1`.
fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A conveyor's deck: heights along the straight line from its start to its
/// end, and the stretches where it zigzags sideways to keep its grade.
#[derive(Clone, Debug, Default)]
pub struct DeckPath {
    /// Straight-line length, meters.
    pub len: f32,
    /// Deck heights every `len / (n - 1)` meters, both ends included.
    pub heights: Vec<f32>,
    pub zigzags: Vec<Zigzag>,
}

/// A stretch of conveyor that tacks from side to side: `legs` turns, each
/// `width` meters to the side of the straight line, alternating.
#[derive(Clone, Copy, Debug)]
pub struct Zigzag {
    /// Start and end, meters along the straight line.
    pub s0: f32,
    pub s1: f32,
    pub legs: u32,
    pub width: f32,
}

impl DeckPath {
    /// Height and sideways offset (along `dir.perp()`) of the deck `s`
    /// meters along the straight line.
    pub fn point(&self, s: f32) -> (f32, f32) {
        let h = &self.heights;
        let y = if h.len() < 2 || self.len <= 0.0 {
            h.first().copied().unwrap_or(0.0)
        } else {
            let f = (s / self.len).clamp(0.0, 1.0) * (h.len() - 1) as f32;
            let i = (f as usize).min(h.len() - 2);
            h[i] + (h[i + 1] - h[i]) * (f - i as f32)
        };
        let mut side = 0.0;
        for z in &self.zigzags {
            if s > z.s0 && s < z.s1 {
                // Triangle wave: 0 at both ends, +-width at each turn.
                let u = (s - z.s0) / (z.s1 - z.s0) * z.legs as f32;
                let k = u.floor();
                let f = u - k;
                let sign = if (k as u32).is_multiple_of(2) {
                    1.0
                } else {
                    -1.0
                };
                side = sign * z.width * (1.0 - (2.0 * f - 1.0).abs());
            }
        }
        (y, side)
    }

    /// Points (s, side, y) where the deck bends: every height sample and
    /// every zigzag turn, in order along the line.
    pub fn polyline(&self) -> Vec<[f32; 3]> {
        let n = self.heights.len().max(2) - 1;
        let mut ss: Vec<f32> = (0..=n).map(|i| self.len * i as f32 / n as f32).collect();
        for z in &self.zigzags {
            for j in 0..z.legs {
                ss.push(z.s0 + (z.s1 - z.s0) * (j as f32 + 0.5) / z.legs as f32);
            }
        }
        ss.sort_by(f32::total_cmp);
        ss.iter()
            .map(|&s| {
                let (y, side) = self.point(s);
                [s, side, y]
            })
            .collect()
    }

    /// Meters the zigzags add to the conveyor over its straight length.
    pub fn extra_length(&self) -> f32 {
        let p = self.polyline();
        let path: f32 = p
            .windows(2)
            .map(|w| {
                let (ds, dl, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]);
                (ds * ds + dl * dl + dy * dy).sqrt()
            })
            .sum();
        let straight: f32 = p
            .windows(2)
            .map(|w| {
                let (ds, dy) = (w[1][0] - w[0][0], w[1][2] - w[0][2]);
                (ds * ds + dy * dy).sqrt()
            })
            .sum();
        (path - straight).max(0.0)
    }
}

impl Terrain {
    /// Deck of a conveyor from `a` to `b`: it lies on the ground (or
    /// [`WATER_DECK`] above open water), sampled every [`DECK_STEP`] meters. Where the ground along the line is
    /// steeper than [`DECK_GRADE`], the deck runs straight down (or up) that
    /// stretch and zigzags sideways, with turns at most [`ZIGZAG_WIDTH`]
    /// meters off the line, so every leg keeps to the grade.
    pub fn deck_path(&self, a: V2, b: V2) -> DeckPath {
        let len = a.dist(b);
        let steps = ((len / DECK_STEP).ceil() as usize).max(1);
        let ds = len / steps as f32;
        let mut h: Vec<f32> = (0..=steps)
            .map(|i| {
                let p = a.lerp(b, i as f32 / steps as f32);
                let g = self.height_at(p);
                // Over open water the deck stands on trestles above it.
                match self.water_level {
                    Some(l) if !self.frozen && self.is_wet(p) => g.max(l + WATER_DECK),
                    _ => g,
                }
            })
            .collect();
        let steep = |h: &[f32], i: usize| (h[i + 1] - h[i]).abs() > DECK_GRADE * ds + 1e-4;
        let mut zigzags = Vec::new();
        let mut i = 0;
        while i < steps {
            if !steep(&h, i) {
                i += 1;
                continue;
            }
            // A run of steep steps in one direction.
            let up = h[i + 1] > h[i];
            let mut j = i + 1;
            while j < steps && steep(&h, j) && (h[j + 1] > h[j]) == up {
                j += 1;
            }
            let d = (j - i) as f32 * ds;
            let rise = (h[j] - h[i]).abs();
            // Horizontal path the legs need, then turns to fit it.
            let path = rise / DECK_GRADE;
            let side = (path * path - d * d).max(0.0).sqrt();
            let legs = ((side / (2.0 * ZIGZAG_WIDTH)).ceil() as u32).max(1);
            zigzags.push(Zigzag {
                s0: i as f32 * ds,
                s1: j as f32 * ds,
                legs,
                width: side / (2.0 * legs as f32),
            });
            // An even climb or fall over the run.
            for k in i + 1..j {
                h[k] = h[i] + (h[j] - h[i]) * (k - i) as f32 / (j - i) as f32;
            }
            i = j;
        }
        DeckPath {
            len,
            heights: h,
            zigzags,
        }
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
        // Smallest areas first, so a landing site's level ground is never
        // tilted by the blend of a deposit near it.
        let mut clear = plan.clear.clone();
        clear.sort_by(|a, b| a.1.total_cmp(&b.1));
        // With water, clear areas are levelled at least WATER_CLEARANCE
        // above the level it will have, so they stay dry.
        let dry = water_level_for(&self.ground, plan.water).map(|l| l + WATER_CLEARANCE);
        for &(c, r) in &clear {
            let target = dry.map_or(self.height_at(c), |d| self.height_at(c).max(d));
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
        for _ in 0..500 {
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
            tint: vec![0.0; (n + 1) * (n + 1)],
            wet: vec![false; n * n],
            water_level: None,
            frozen: false,
            trees: vec![false; n * n],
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
                biome: Biome::TemperateForest,
                craters: Craters::None,
                water: 0.0,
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
            .map(|i| relief(plan.biome, s_height, t.corner_pos(i % (n + 1), i / (n + 1))))
            .collect();
        let mut raw = raw;
        t.stamp_craters(&mut raw, mix64(seed ^ 0xc7a7), plan);

        // Rock fields: high spots of a coarse noise.
        for z in 0..n {
            for x in 0..n {
                let p = t.cell_center(z * n + x);
                let r =
                    value_noise(s_rock, p, 26.0) * 0.75 + value_noise(s_rock ^ 3, p, 9.0) * 0.25;
                t.blocked[z * n + x] = r > plan.biome.rock_threshold();
            }
        }

        // Glacier crevasses: long thin cracks where a warped noise crosses
        // its middle, in broken segments.
        let mut crevasse = vec![false; n * n];
        if plan.biome == Biome::Glacier {
            for (c, cv) in crevasse.iter_mut().enumerate() {
                let p = t.cell_center(c);
                let w = V2::new(
                    value_noise(s_rock ^ 21, p, 60.0),
                    value_noise(s_rock ^ 22, p, 60.0),
                );
                let v = value_noise(s_rock ^ 23, p + w * 40.0, 70.0) * 2.0 - 1.0;
                if v.abs() < 0.05 && value_noise(s_rock ^ 24, p, 45.0) > 0.42 {
                    *cv = true;
                    t.blocked[c] = true;
                }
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
        t.flood(plan);
        t.grow_forest(plan, mix64(seed ^ 0xf0e5));
        t.render = t.ground.clone();

        // Render height: lift corners inside rock. A corner shared with open
        // ground stays (nearly) down, so every open cell keeps a walkable,
        // un-lifted surface and the cliff face sits inside the rock cell.
        for z in 0..=n {
            for x in 0..=n {
                let mut rock = 0;
                let mut sunk = 0;
                for (dx, dz) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (cx, cz) = (x as i32 - dx, z as i32 - dz);
                    if cx >= 0
                        && cz >= 0
                        && (cx as usize) < n
                        && (cz as usize) < n
                        && t.blocked[cz as usize * n + cx as usize]
                        && !t.wet[cz as usize * n + cx as usize]
                    {
                        rock += 1;
                        if crevasse[cz as usize * n + cx as usize] {
                            sunk += 1;
                        }
                    }
                }
                if sunk >= 3 && rock == 4 {
                    // Crevasses drop below the ice instead of rising.
                    t.render[z * (n + 1) + x] -= CREVASSE_DEPTH;
                    continue;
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

    /// Stamps the plan's craters into `raw` and records their ejecta in
    /// `tint`. Sizes follow a power law (many small, few large); craters
    /// keep clear of the levelled building areas.
    fn stamp_craters(&mut self, raw: &mut [f32], seed: u64, plan: &TerrainPlan) {
        let area = (2.0 * self.half) * (2.0 * self.half) / 1.0e6;
        let count = (plan.craters.density() * area).round() as usize;
        let mut rng = Rng::new(seed);
        let lim = self.half - 20.0;
        let w = self.n + 1;
        let mut placed = 0;
        let mut tries = 0;
        while placed < count && tries < count * 20 {
            tries += 1;
            let u = rng.f();
            let r = (CRATER_MIN * (1.0 - u * 0.97).powf(-1.0 / 1.4)).min(CRATER_MAX);
            let c = V2::new(rng.range(-lim, lim), rng.range(-lim, lim));
            if plan
                .clear
                .iter()
                .any(|&(q, rq)| q.dist(c) < rq.min(BASE_CLEAR) + 2.2 * r)
            {
                continue;
            }
            placed += 1;
            let reach = 2.6 * r;
            let (cx, cz) = self.cell_xz(c);
            let rr = (reach / self.cell).ceil() as i32 + 1;
            for z in (cz - rr).max(0)..=(cz + rr).min(self.n as i32) {
                for x in (cx - rr).max(0)..=(cx + rr).min(self.n as i32) {
                    let i = z as usize * w + x as usize;
                    let d = self.corner_pos(x as usize, z as usize).dist(c);
                    raw[i] += crater_profile(d, r);
                    // Ejecta: a pale blanket strongest at the rim.
                    let e = 1.0 - ((d - 1.1 * r) / (0.8 * r)).abs();
                    self.tint[i] = self.tint[i].max(e.clamp(0.0, 1.0) * 0.8);
                }
            }
        }
    }

    /// Fills the lowest `plan.water` share of the ground with water. The
    /// level stays [`WATER_CLEARANCE`] below every clear area's height and
    /// below the map edge. Cells whose whole surface is more than
    /// [`SHALLOW`] under water are impassable; any clear area the water
    /// cuts off from the anchor gets a ford (walkable shallow water) on a
    /// straight line to it. Frozen water (glacier) is filled flat to the
    /// level and stays walkable.
    fn flood(&mut self, plan: &TerrainPlan) {
        if plan.water <= 0.0 {
            return;
        }
        let n = self.n;
        let w = n + 1;
        let Some(mut level) = water_level_for(&self.ground, plan.water) else {
            return;
        };
        for &(c, _) in &plan.clear {
            level = level.min(self.height_at(c) - WATER_CLEARANCE);
        }
        let lowest = self.ground.iter().copied().fold(f32::MAX, f32::min);
        if level <= lowest {
            return;
        }
        self.water_level = Some(level);
        self.frozen = plan.biome == Biome::Glacier;
        let corners = |t: &Terrain, c: usize| {
            let (x, z) = (c % n, c / n);
            [
                z * w + x,
                z * w + x + 1,
                (z + 1) * w + x,
                (z + 1) * w + x + 1,
            ]
            .map(|i| t.ground[i])
        };
        for c in 0..n * n {
            let h = corners(self, c);
            let lo = h.iter().copied().fold(f32::MAX, f32::min);
            let hi = h.iter().copied().fold(f32::MIN, f32::max);
            if lo < level && !self.blocked[c] {
                self.wet[c] = true;
                if !self.frozen && level - hi > SHALLOW {
                    self.blocked[c] = true;
                }
            }
        }
        if self.frozen {
            // Ice fills every hollow flat to the level.
            for g in &mut self.ground {
                *g = g.max(level);
            }
            return;
        }
        // Fords where the water cuts a clear area off.
        let reach = self.reachable_from(plan.anchor);
        let cut: Vec<V2> = plan
            .clear
            .iter()
            .filter(|(c, _)| self.cell_of(*c).is_some_and(|i| !reach[i]))
            .map(|(c, _)| *c)
            .collect();
        for c in cut {
            self.clear_line(c, plan.anchor, 3.0);
        }
        self.fill_unreachable(plan.anchor);
    }

    /// Trees on the wettest share of open ground: a moisture noise, wetter
    /// in low ground and near water, decides; steep ground, rock, water and
    /// the clear areas (with a 6 m margin) stay bare.
    fn grow_forest(&mut self, plan: &TerrainPlan, seed: u64) {
        let share = plan.biome.forest();
        if share <= 0.0 {
            return;
        }
        let n = self.n;
        let w = n + 1;
        let lo = self.ground.iter().copied().fold(f32::MAX, f32::min);
        let hi = self.ground.iter().copied().fold(f32::MIN, f32::max);
        let near_water = {
            let m: Vec<f32> = self
                .wet
                .iter()
                .map(|&v| if v { 1.0 } else { 0.0 })
                .collect();
            box_blur(&m, n, 6)
        };
        let mut wetness: Vec<(usize, f32)> = Vec::new();
        for (c, &wet_near) in near_water.iter().enumerate() {
            if self.blocked[c] || self.wet[c] {
                continue;
            }
            let p = self.cell_center(c);
            if plan
                .clear
                .iter()
                .any(|&(q, r)| q.dist(p) < r.min(BASE_CLEAR) + 6.0)
            {
                continue;
            }
            let (x, z) = (c % n, c / n);
            let h = [
                z * w + x,
                z * w + x + 1,
                (z + 1) * w + x,
                (z + 1) * w + x + 1,
            ]
            .map(|i| self.ground[i]);
            let rise = h.iter().copied().fold(f32::MIN, f32::max)
                - h.iter().copied().fold(f32::MAX, f32::min);
            if rise / self.cell > 0.5 {
                continue;
            }
            let low = 1.0 - (h[0] - lo) / (hi - lo).max(1.0);
            let m = value_noise(seed, p, 140.0) * 0.55
                + value_noise(seed ^ 1, p, 40.0) * 0.3
                + value_noise(seed ^ 2, p, 12.0) * 0.15
                + low * 0.25
                + wet_near * 0.4;
            wetness.push((c, m));
        }
        if wetness.is_empty() {
            return;
        }
        let mut ms: Vec<f32> = wetness.iter().map(|e| e.1).collect();
        ms.sort_by(f32::total_cmp);
        let cut = ms[((ms.len() - 1) as f32 * (1.0 - share)) as usize];
        for (c, m) in wetness {
            self.trees[c] = m > cut;
        }
    }

    /// Whether `p` is on water or ice.
    pub fn is_wet(&self, p: V2) -> bool {
        self.cell_of(p).is_some_and(|c| self.wet[c])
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
    fn conveyor_deck_keeps_to_35_degrees_and_zigzags_down_steep_ground() {
        // Every leg of the deck, sideways turns included, keeps to the grade,
        // and both ends sit on the ground.
        let check = |t: &Terrain, a: V2, b: V2| {
            let deck = t.deck_path(a, b);
            let p = deck.polyline();
            assert!((p[0][2] - t.height_at(a)).abs() < 1e-3);
            assert!((p[p.len() - 1][2] - t.height_at(b)).abs() < 1e-3);
            for w in p.windows(2) {
                let (ds, dl, dy) = (w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]);
                let run = (ds * ds + dl * dl).sqrt();
                assert!(dy.abs() <= DECK_GRADE * run + 1e-3, "{w:?}");
                assert!(w[1][1].abs() <= ZIGZAG_WIDTH + 1e-3);
            }
            deck
        };
        let t = Terrain::generate(3, 300.0, V2::ZERO);
        check(&t, V2::new(-200.0, 80.0), V2::new(150.0, -120.0));
        // A 20 m wall at 0.75 m per meter: the conveyor down it zigzags.
        let mut wall = Terrain::flat(100.0);
        let w = wall.n + 1;
        for z in 0..w {
            for x in 0..w {
                let px = wall.corner_pos(x, z).x;
                wall.ground[z * w + x] = -(px.clamp(0.0, 20.0)) * 0.75;
            }
        }
        let deck = check(&wall, V2::new(-20.0, 0.0), V2::new(40.0, 0.0));
        assert_eq!(deck.zigzags.len(), 1);
        assert!(deck.extra_length() > 0.0);
        // Flat ground: a straight deck on the ground.
        let flat = Terrain::flat(100.0);
        let d = check(&flat, V2::new(-50.0, 0.0), V2::new(50.0, 0.0));
        assert!(d.zigzags.is_empty());
        assert_eq!(d.point(37.0), (0.0, 0.0));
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
