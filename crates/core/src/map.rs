//! The mission map: landing sites around major ore deposits, smaller ore and
//! crystal deposits, and the area the Hive comes from. All from the seed.
//!
//! Each landing site has its own terrain around it (a rock ring with a few
//! passes, a ridge on the Hive side, scattered outcrops, or open ground), so
//! the choice of site is a choice of how the defense will have to be built.

use crate::biome::{Biome, Craters};
use crate::flow::FlowField;
use crate::math::{mix64, Rng, V2};
use crate::structures::StructKind;
use crate::terrain::{RockArc, Terrain, TerrainPlan, BASE_CLEAR};

/// What a deposit holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Resource {
    Ore = 0,
    Crystal = 1,
}

#[derive(Clone, Debug)]
pub struct Deposit {
    pub kind: Resource,
    pub pos: V2,
    /// Drills must stand within this distance of the center.
    pub radius: f32,
    /// Units left to mine.
    pub amount: f32,
    /// Drill output multiplier.
    pub richness: f32,
}

/// The terrain style around a landing site.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SiteStyle {
    /// A ring of rock with two narrow passes: natural chokepoints.
    Canyon = 0,
    /// No rock nearby, the richest ore: open on every side.
    Plain = 1,
    /// A ridge on the Hive side with one pass, open behind; crystals close.
    Ridge = 2,
    /// Scattered outcrops and extra small deposits.
    Broken = 3,
}

impl SiteStyle {
    pub fn name(self) -> &'static str {
        match self {
            SiteStyle::Canyon => "Canyon",
            SiteStyle::Plain => "Open plain",
            SiteStyle::Ridge => "Ridge",
            SiteStyle::Broken => "Broken ground",
        }
    }

    /// The generator that can be built here: wind funnels through canyons
    /// and over ridges, open plains get the most sun, and broken ground
    /// holds reactor fuel.
    pub fn generator(self) -> StructKind {
        match self {
            SiteStyle::Canyon | SiteStyle::Ridge => StructKind::WindTurbine,
            SiteStyle::Plain => StructKind::SolarArray,
            SiteStyle::Broken => StructKind::Reactor,
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            SiteStyle::Canyon => "rock ring with two passes",
            SiteStyle::Plain => "rich ore, open on all sides",
            SiteStyle::Ridge => "ridge toward the enemy, crystals near",
            SiteStyle::Broken => "outcrops, extra small deposits",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Site {
    pub style: SiteStyle,
    /// Where the Core lands.
    pub pos: V2,
    /// Index of the site's major ore deposit in `MapInfo::deposits`.
    pub deposit: usize,
    /// Open directions through the ring 56 to 84 m out.
    pub approaches: u32,
    /// Share of that ring that is open ground, 0 to 1.
    pub open: f32,
    /// Walking distance from the Hive area, meters.
    pub hive_path: f32,
    /// Distance to the nearest crystal deposit, meters.
    pub crystal_dist: f32,
    /// Ore deposits other than its own within 130 m.
    pub ore_near: u32,
}

#[derive(Clone, Debug)]
pub struct MapInfo {
    pub sites: Vec<Site>,
    pub deposits: Vec<Deposit>,
    /// Center and radius of the area Hive spawn nodes stand in.
    pub hive_center: V2,
    pub hive_radius: f32,
    pub biome: Biome,
    pub craters: Craters,
    /// Ore in each landing site's vein when the map was made. A large drill
    /// at richness 1 is paced to empty this much (`economy::drill_rate`).
    pub vein: f32,
    /// Ore in all deposits together (see [`MapInfo::share_ore`]); 0: what
    /// the deposits say (test maps).
    pub ore: f32,
}

/// Map size, as a mission file names it. Each has its `[map.*]` section in
/// the tuning file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum MapSize {
    #[default]
    Small = 0,
    Medium = 1,
    Large = 2,
}

/// What a map size sets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SizeStats {
    /// Length of a side, meters.
    pub width: f32,
    /// Landing sites.
    pub sites: usize,
    /// Ore the landlord takes, unless the mission file says.
    pub quota: f32,
    /// Fewest and most other miners on it; the seed picks.
    pub miners: (u32, u32),
}

/// Limits on a map's width, meters, and on its landing sites (one number
/// key each).
pub const WIDTH_RANGE: (f32, f32) = (400.0, 1536.0);
pub const SITES_MAX: usize = 9;

impl SizeStats {
    /// Half the width, on whole navigation, fog and flow cells.
    pub fn half(&self) -> f32 {
        (self.width / 16.0).round() * 8.0
    }
}

impl MapSize {
    pub const ALL: [MapSize; 3] = [MapSize::Small, MapSize::Medium, MapSize::Large];

    pub fn key(self) -> &'static str {
        match self {
            MapSize::Small => "small",
            MapSize::Medium => "medium",
            MapSize::Large => "large",
        }
    }

    pub fn from_key(key: &str) -> Option<MapSize> {
        Self::ALL.into_iter().find(|s| s.key() == key)
    }

    pub const fn default_stats(self) -> SizeStats {
        let (width, sites, quota, miners) = match self {
            MapSize::Small => (512.0, 4, 10_000.0, (0, 1)),
            MapSize::Medium => (768.0, 5, 15_000.0, (0, 2)),
            MapSize::Large => (1024.0, 6, 20_000.0, (1, 2)),
        };
        SizeStats {
            width,
            sites,
            quota,
            miners,
        }
    }
}

/// Ore in the vein of each landing site a miner takes, as a share of the
/// quota: the rest has to come from the other deposits.
pub const SITE_VEIN: f32 = 0.6;
/// Ore in all deposits of a map together, in quotas per miner on it (the
/// player counts as one).
pub const ORE_PER_MINER: f32 = 3.0;
/// Most minutes one large drill at full power may need to empty a deposit:
/// a map gets more deposits rather than larger ones.
pub const DEPOSIT_MINUTES: f32 = 30.0;
/// Drill output factor on deposits between the bases.
pub const FIELD_RICHNESS: f32 = 0.8;
/// Ore, crystal deposits and ridges on a map of `MapSize::Small`'s area;
/// larger maps get more in proportion.
const FIELDS: f32 = 7.0;
const CRYSTALS: f32 = 3.0;
const RIDGES: f32 = 6.0;

/// Ore one large drill takes out of a deposit between the bases in
/// `deposit_minutes` (tuning file), on a map with these site veins.
pub fn field_max(vein: f32) -> f32 {
    let rate = crate::economy::drill_rate(StructKind::DrillLarge, vein);
    rate * FIELD_RICHNESS * crate::tuning::get().deposit_minutes * 60.0
}

/// What a map is generated from, besides its seed.
#[derive(Clone, Debug)]
pub struct MapPlan {
    pub half: f32,
    pub sites: usize,
    /// Ore in each landing site's vein.
    pub vein: f32,
    /// Ore in all deposits together.
    pub ore: f32,
    /// Miners that will land, the player included.
    pub miners: usize,
    /// Most ore in a deposit no miner lands at.
    pub field_max: f32,
    /// `None`: from the seed.
    pub biome: Option<Biome>,
    /// `None`: the biome's default.
    pub craters: Option<Craters>,
    pub water: Option<f32>,
}

/// Distance from a site to its major ore deposit.
pub const DEPOSIT_OFFSET: f32 = 24.0;

impl MapInfo {
    /// Generates the map plan and the terrain that goes with it; the biome
    /// and crater intensity come from the seed.
    pub fn generate(seed: u64, half: f32) -> (MapInfo, Terrain) {
        MapInfo::generate_with(seed, half, None, None, None)
    }

    /// As [`MapInfo::generate`], with the biome, crater intensity and water
    /// share given (`None`: from the seed, and the biome's defaults).
    pub fn generate_with(
        seed: u64,
        half: f32,
        biome: Option<Biome>,
        craters: Option<Craters>,
        water: Option<f32>,
    ) -> (MapInfo, Terrain) {
        let small = MapSize::Small.default_stats();
        MapInfo::generate_plan(
            seed,
            &MapPlan {
                half,
                sites: small.sites,
                vein: small.quota * SITE_VEIN,
                ore: small.quota * ORE_PER_MINER,
                miners: 1,
                field_max: field_max(small.quota * SITE_VEIN),
                biome,
                craters,
                water,
            },
        )
    }

    pub fn generate_plan(seed: u64, p: &MapPlan) -> (MapInfo, Terrain) {
        let &MapPlan {
            half,
            sites: site_count,
            vein,
            ore,
            miners,
            field_max,
            biome,
            craters,
            water,
        } = p;
        let area = (half / (MapSize::Small.default_stats().width / 2.0)).powi(2);
        let per_area = |n: f32| (n * area).round() as u32;
        let biome = biome.unwrap_or_else(|| Biome::from_seed(seed));
        let craters = craters.unwrap_or_else(|| biome.default_craters());
        let water = water.unwrap_or_else(|| biome.default_water());
        let mut rng = Rng::new(mix64(seed ^ 0x3a9b));
        let tau = std::f32::consts::TAU;
        // The Hive comes from one side of the map.
        let hive_angle = rng.range(0.0, tau);
        let hd = V2::from_angle(hive_angle);
        let hive_center = hd * ((half - 40.0) / hd.x.abs().max(hd.y.abs()));
        let hive_radius = 36.0;

        // Site positions: far from the Hive and from each other.
        let margin = 80.0;
        let mut pos: Vec<V2> = Vec::new();
        let (mut min_hive, mut min_gap) = (half * 0.95, half * 0.6);
        let mut tries = 0;
        while pos.len() < site_count {
            tries += 1;
            if tries % 400 == 0 {
                // Relax the rules a little if the map is crowded.
                min_hive *= 0.92;
                min_gap *= 0.92;
            }
            let p = V2::new(
                rng.range(-half + margin, half - margin),
                rng.range(-half + margin, half - margin),
            );
            if p.dist(hive_center) < min_hive || pos.iter().any(|q| q.dist(p) < min_gap) {
                continue;
            }
            pos.push(p);
        }
        let mut styles = [
            SiteStyle::Canyon,
            SiteStyle::Plain,
            SiteStyle::Ridge,
            SiteStyle::Broken,
        ];
        for i in (1..styles.len()).rev() {
            let j = rng.below(i as u32 + 1) as usize;
            styles.swap(i, j);
        }

        let mut plan = TerrainPlan {
            anchor: hive_center,
            ridges: per_area(RIDGES) as _,
            biome,
            craters,
            water,
            ..TerrainPlan::default()
        };
        plan.clear.push((hive_center, hive_radius + 8.0));
        let mut deposits: Vec<Deposit> = Vec::new();
        let mut sites: Vec<Site> = Vec::new();
        for (i, &p) in pos.iter().enumerate() {
            let style = styles[i % styles.len()];
            let to_hive = (hive_center - p).norm();
            // The deposit sits to one side of the Core, across the Hive's line.
            let side = if rng.f() < 0.5 {
                to_hive.perp()
            } else {
                -to_hive.perp()
            };
            let dp = p + side * DEPOSIT_OFFSET;
            let (radius, amount, richness) = match style {
                SiteStyle::Plain => (10.0, vein, 1.5),
                SiteStyle::Ridge => (8.0, vein, 0.9),
                _ => (9.0, vein, 1.0),
            };
            let deposit = deposits.len();
            deposits.push(Deposit {
                kind: Resource::Ore,
                pos: dp,
                radius,
                amount,
                richness,
            });
            plan.clear.push((p, BASE_CLEAR));
            plan.clear.push((dp, radius + 6.0));
            match style {
                SiteStyle::Canyon => {
                    let a0 = rng.range(0.0, tau);
                    let a1 = a0 + rng.range(2.2, 4.0);
                    plan.arcs.push(RockArc {
                        center: p,
                        radius: 68.0,
                        width: 6.0,
                        start: 0.0,
                        span: tau,
                        passes: vec![a0, a1],
                        pass_width: 12.0,
                    });
                }
                SiteStyle::Plain => plan.clear.push((p, 100.0)),
                SiteStyle::Ridge => {
                    let face = to_hive.angle();
                    let span = 3.6;
                    plan.arcs.push(RockArc {
                        center: p,
                        radius: 64.0,
                        width: 6.0,
                        start: face - span * 0.5,
                        span,
                        passes: vec![face + rng.range(-0.9, 0.9)],
                        pass_width: 12.0,
                    });
                    // Crystals behind the ridge.
                    let back = -to_hive;
                    let cp = p + V2::from_angle(back.angle() + rng.range(-0.6, 0.6)) * 82.0;
                    let lim = half - 24.0;
                    let cp = V2::new(cp.x.clamp(-lim, lim), cp.y.clamp(-lim, lim));
                    deposits.push(Deposit {
                        kind: Resource::Crystal,
                        pos: cp,
                        radius: 6.0,
                        amount: 8_000.0,
                        richness: 1.0,
                    });
                    plan.clear.push((cp, 12.0));
                }
                SiteStyle::Broken => {
                    for _ in 0..16 {
                        let a = rng.range(0.0, tau);
                        let r = rng.range(60.0, 105.0);
                        plan.outcrops
                            .push((p + V2::from_angle(a) * r, rng.range(3.0, 6.5)));
                    }
                    for _ in 0..2 {
                        let a = rng.range(0.0, tau);
                        let q = p + V2::from_angle(a) * rng.range(70.0, 95.0);
                        let lim = half - 24.0;
                        let q = V2::new(q.x.clamp(-lim, lim), q.y.clamp(-lim, lim));
                        deposits.push(Deposit {
                            kind: Resource::Ore,
                            pos: q,
                            radius: 6.0,
                            // Set by `share_ore`.
                            amount: 0.0,
                            richness: FIELD_RICHNESS,
                        });
                        plan.clear.push((q, 12.0));
                    }
                }
            }
            sites.push(Site {
                style,
                pos: p,
                deposit,
                approaches: 0,
                open: 0.0,
                hive_path: 0.0,
                crystal_dist: 0.0,
                ore_near: 0,
            });
        }

        // Small ore deposits and crystals spread over the map, away from the
        // sites and the Hive.
        let lim = half - 30.0;
        let place_free = |rng: &mut Rng, keep: f32, deposits: &[Deposit]| -> Option<V2> {
            for _ in 0..200 {
                let q = V2::new(rng.range(-lim, lim), rng.range(-lim, lim));
                if pos.iter().all(|p| p.dist(q) > keep)
                    && q.dist(hive_center) > hive_radius + 40.0
                    && deposits.iter().all(|d| d.pos.dist(q) > 40.0)
                {
                    return Some(q);
                }
            }
            None
        };
        // Enough of them that none holds more than `field_max`.
        let rest = (ore - miners as f32 * vein).max(0.0);
        let free = deposits.iter().filter(|d| d.kind == Resource::Ore).count();
        let need = (rest / field_max.max(1.0)).ceil() as usize;
        let extra = need.saturating_sub(free.saturating_sub(miners)) as u32;
        for _ in 0..per_area(FIELDS).max(extra) {
            if let Some(q) = place_free(&mut rng, 75.0, &deposits) {
                deposits.push(Deposit {
                    kind: Resource::Ore,
                    pos: q,
                    radius: 6.0,
                    amount: 0.0,
                    richness: FIELD_RICHNESS,
                });
                plan.clear.push((q, 12.0));
            }
        }
        for _ in 0..per_area(CRYSTALS) {
            if let Some(q) = place_free(&mut rng, 110.0, &deposits) {
                deposits.push(Deposit {
                    kind: Resource::Crystal,
                    pos: q,
                    radius: 6.0,
                    amount: 8_000.0,
                    richness: 1.0,
                });
                plan.clear.push((q, 12.0));
            }
        }

        let terrain = Terrain::generate_plan(seed, half, &plan);

        // Traits, measured on the finished terrain.
        let hive_field = FlowField::toward(&terrain, hive_center, hive_radius);
        for s in &mut sites {
            let samples = 120;
            let mut open = vec![false; samples];
            for (k, o) in open.iter_mut().enumerate() {
                let d = V2::from_angle(tau * k as f32 / samples as f32);
                *o = (0..8).all(|j| {
                    let r = 56.0 + j as f32 * 4.0;
                    !terrain.is_blocked(s.pos + d * r)
                });
            }
            let open_n = open.iter().filter(|o| **o).count();
            s.open = open_n as f32 / samples as f32;
            s.approaches = if open_n == samples {
                1
            } else {
                (0..samples)
                    .filter(|&k| open[k] && !open[(k + samples - 1) % samples])
                    .count() as u32
            };
            s.hive_path = hive_field.dist_at(&terrain, s.pos);
            s.crystal_dist = deposits
                .iter()
                .filter(|d| d.kind == Resource::Crystal)
                .map(|d| d.pos.dist(s.pos))
                .fold(f32::INFINITY, f32::min);
            let own = s.deposit;
            s.ore_near = deposits
                .iter()
                .enumerate()
                .filter(|(i, d)| *i != own && d.kind == Resource::Ore && d.pos.dist(s.pos) < 130.0)
                .count() as u32;
        }
        let mut map = MapInfo {
            sites,
            deposits,
            hive_center,
            hive_radius,
            biome,
            craters,
            vein,
            ore,
        };
        // Until someone lands, as if the first sites were taken.
        let taken: Vec<usize> = (0..miners.min(map.sites.len())).collect();
        map.deposits = map.share_ore(&taken);
        (map, terrain)
    }

    /// The deposits once miners hold the sites in `taken`: the vein at each
    /// of those, and every other ore deposit an equal share of what is left
    /// of the map's ore.
    pub fn share_ore(&self, taken: &[usize]) -> Vec<Deposit> {
        let mut out = self.deposits.clone();
        if self.ore <= 0.0 {
            return out;
        }
        let veins: Vec<usize> = taken
            .iter()
            .filter_map(|&s| self.sites.get(s))
            .map(|s| s.deposit)
            .collect();
        let others = out.iter().filter(|d| d.kind == Resource::Ore).count() - veins.len();
        let left = (self.ore - veins.len() as f32 * self.vein).max(0.0);
        let share = (left / others.max(1) as f32).floor();
        for (i, d) in out.iter_mut().enumerate() {
            if d.kind == Resource::Ore {
                d.amount = if veins.contains(&i) { self.vein } else { share };
            }
        }
        out
    }

    /// One site at `core` on open ground, its deposit 24 m east, and the
    /// Hive at the east edge (tests).
    pub fn flat(half: f32, core: V2) -> MapInfo {
        MapInfo {
            sites: vec![Site {
                style: SiteStyle::Plain,
                pos: core,
                deposit: 0,
                approaches: 1,
                open: 1.0,
                hive_path: half,
                crystal_dist: f32::INFINITY,
                ore_near: 0,
            }],
            deposits: vec![Deposit {
                kind: Resource::Ore,
                pos: core + V2::new(0.0, DEPOSIT_OFFSET),
                radius: 9.0,
                amount: 30_000.0,
                richness: 1.0,
            }],
            hive_center: V2::new(half - 40.0, 0.0),
            hive_radius: 36.0,
            biome: Biome::Cratered,
            craters: Craters::None,
            vein: MapSize::Small.default_stats().quota * SITE_VEIN,
            ore: 0.0,
        }
    }

    /// The deposit whose area holds `p`.
    pub fn deposit_at(&self, p: V2) -> Option<usize> {
        self.deposits.iter().position(|d| d.pos.dist(p) <= d.radius)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_biome_keeps_its_hills_level_sites_and_walkable_slopes() {
        // Levelled building sites must not flatten the whole map; each site
        // stays level, open and reachable; no slope is too steep to walk.
        for biome in crate::biome::BIOMES {
            let min_relief = match biome {
                Biome::TemperateForest | Biome::Rainforest => 30.0,
                Biome::Tundra => 6.0,
                _ => 10.0,
            };
            for seed in [1u64, 2, 42] {
                let (m, t) = MapInfo::generate_with(seed, 256.0, Some(biome), None, None);
                assert_eq!(m.biome, biome);
                let lo = t.ground.iter().copied().fold(f32::MAX, f32::min);
                let hi = t.ground.iter().copied().fold(f32::MIN, f32::max);
                let w = t.n + 1;
                let mut sloped = 0;
                for z in 0..t.n {
                    for x in 0..t.n {
                        let d = (t.ground[z * w + x + 1] - t.ground[z * w + x]).abs() / t.cell;
                        assert!(d < 0.76, "{biome:?} seed {seed}: slope {d}");
                        if d > 0.04 {
                            sloped += 1;
                        }
                    }
                }
                let share = sloped as f32 / (t.n * t.n) as f32;
                println!("{biome:?} seed {seed}: relief {} sloped {share}", hi - lo);
                assert!(
                    hi - lo > min_relief,
                    "{biome:?} seed {seed}: relief {}",
                    hi - lo
                );
                assert!(share > 0.25, "{biome:?} seed {seed}: sloped share {share}");
                let reach = t.reachable_from(m.hive_center);
                for s in &m.sites {
                    let c = t.height_at(s.pos);
                    for a in 0..16 {
                        let p = s.pos + V2::from_angle(a as f32 * 0.4) * (BASE_CLEAR - 4.0);
                        assert!(!t.is_blocked(p), "{biome:?} seed {seed}: site blocked");
                        assert!(
                            (t.height_at(p) - c).abs() < 0.5,
                            "{biome:?} seed {seed}: site not level"
                        );
                    }
                    assert!(
                        reach[t.cell_of(s.pos).unwrap()],
                        "{biome:?} seed {seed}: unreachable"
                    );
                }
            }
        }
    }

    #[test]
    fn lakes_fill_low_ground_but_never_sites_and_glacier_lakes_freeze() {
        for biome in [
            Biome::TemperateForest,
            Biome::Rainforest,
            Biome::Tundra,
            Biome::Glacier,
        ] {
            for seed in [1u64, 2, 42] {
                let (m, t) = MapInfo::generate_with(seed, 256.0, Some(biome), None, None);
                let level = t.water_level.expect("water");
                let wet = t.wet.iter().filter(|&&v| v).count() as f32 / t.wet.len() as f32;
                println!("{biome:?} seed {seed}: level {level} wet {wet}");
                assert!(wet > 0.01 && wet < 0.3, "{biome:?} seed {seed}: wet {wet}");
                for s in &m.sites {
                    assert!(!t.is_wet(s.pos) && t.height_at(s.pos) > level);
                }
                for d in &m.deposits {
                    assert!(
                        !t.is_wet(d.pos),
                        "{biome:?} seed {seed}: deposit under water"
                    );
                }
                let deep = (0..t.wet.len())
                    .filter(|&c| t.wet[c] && t.blocked[c])
                    .count();
                if biome == Biome::Glacier {
                    assert!(t.frozen && deep == 0, "ice is walkable");
                } else {
                    assert!(deep > 0, "{biome:?} seed {seed}: no deep water");
                }
            }
        }
        let (_, dry) = MapInfo::generate_with(1, 256.0, Some(Biome::Desert), None, None);
        assert!(dry.water_level.is_none() && !dry.wet.iter().any(|&v| v));
    }

    #[test]
    fn forests_grow_by_biome_and_leave_sites_rock_and_water_bare() {
        let cover = |b: Biome| {
            let (m, t) = MapInfo::generate_with(2, 256.0, Some(b), None, None);
            for c in 0..t.trees.len() {
                if t.trees[c] {
                    assert!(!t.blocked[c] && !t.wet[c], "{b:?}: tree on rock or water");
                    let p = t.cell_center(c);
                    assert!(
                        m.sites.iter().all(|s| s.pos.dist(p) > BASE_CLEAR),
                        "{b:?}: tree on a site"
                    );
                }
            }
            t.trees.iter().filter(|&&v| v).count() as f32 / t.trees.len() as f32
        };
        let (rain, temp, tundra) = (
            cover(Biome::Rainforest),
            cover(Biome::TemperateForest),
            cover(Biome::Tundra),
        );
        println!("forest cover: rainforest {rain} temperate {temp} tundra {tundra}");
        assert!(rain > temp && temp > tundra && tundra > 0.0);
        for b in [Biome::Cratered, Biome::Desert, Biome::Glacier] {
            assert_eq!(cover(b), 0.0);
        }
    }

    #[test]
    fn crater_intensity_sets_how_much_ground_is_cratered() {
        // Share of corners under crater ejecta grows with the intensity;
        // none leaves no craters.
        let share = |c: Craters| {
            let (_, t) = MapInfo::generate_with(5, 256.0, Some(Biome::Cratered), Some(c), None);
            t.tint.iter().filter(|&&v| v > 0.1).count() as f32 / t.tint.len() as f32
        };
        let s: Vec<f32> = crate::biome::CRATERS.iter().map(|&c| share(c)).collect();
        println!("crater shares {s:?}");
        assert_eq!(s[0], 0.0);
        assert!(s[1] > 0.0 && s[1] < s[2] && s[2] < s[3], "{s:?}");
    }

    #[test]
    fn sites_are_clear_reachable_and_far_from_the_hive() {
        for seed in [1u64, 2, 3, 42, 777] {
            let (m, t) = MapInfo::generate(seed, 256.0);
            assert_eq!(m.sites.len(), 4);
            let reach = t.reachable_from(m.hive_center);
            for s in &m.sites {
                for a in 0..16 {
                    let p = s.pos + V2::from_angle(a as f32 * 0.4) * (BASE_CLEAR - 4.0);
                    assert!(!t.is_blocked(p), "seed {seed}: site area blocked at {p:?}");
                }
                let c = t.cell_of(s.pos).unwrap();
                assert!(reach[c], "seed {seed}: site cannot be reached");
                assert!(
                    s.hive_path.is_finite() && s.hive_path > 150.0,
                    "seed {seed}: {s:?}"
                );
                let d = &m.deposits[s.deposit];
                assert_eq!(d.kind, Resource::Ore);
                assert!((d.pos.dist(s.pos) - DEPOSIT_OFFSET).abs() < 0.01);
                assert!(s.approaches >= 1);
            }
            for d in &m.deposits {
                assert!(
                    !t.is_blocked(d.pos),
                    "seed {seed}: deposit on rock {d:?} {:?}",
                    m.sites
                );
            }
            let canyon = m
                .sites
                .iter()
                .find(|s| s.style == SiteStyle::Canyon)
                .unwrap();
            let plain = m
                .sites
                .iter()
                .find(|s| s.style == SiteStyle::Plain)
                .unwrap();
            assert!(
                canyon.open < plain.open,
                "seed {seed}: {canyon:?} {plain:?}"
            );
        }
    }
}
