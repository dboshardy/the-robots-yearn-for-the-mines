//! Other miners: share miners with their own base on the same map.
//!
//! Everything that fights has a side: 0 the player, 1 and up the other
//! miners, [`ALIENS`] the Hive and the Ascendant. Sides shoot each other.
//! Each miner's base has its own Core, store, power and research. The
//! player's stand in the `World` fields; the others' wait in `World::bases`,
//! and [`World::with_side`] swaps one in while its base is stepped, so every
//! base runs on the same economy code.
//!
//! A miner lands when the player does, at a site the player did not take,
//! with a base as far along as its level (see [`World::land_miners`]). Its
//! drills, plants, depots, crew and guns work like the player's. What it
//! builds, mines and attacks from there on is in `foreman`. When its Core
//! falls, what is left of the base, its units and its deposits are the
//! player's.

use std::f32::consts::{PI, TAU};

use crate::economy::{Bank, Item, Prod};
use crate::kinds::UnitKind;
use crate::math::{point_segment, Rng, V2};
use crate::power::{Power, Tier};
use crate::structures::{StructKind, Structure};
use crate::units::{Order, UnitId};
use crate::upgrades::{Addon, Research, ResearchState};
use crate::weapons::{DamageClass, Projectile};
use crate::world::{Event, World};

/// The player's side, and the Hive's and the Ascendant's.
pub const PLAYER: u8 = 0;
pub const ALIENS: u8 = u8::MAX;
/// Most other miners on a map, and the highest base level.
pub const MINERS_MAX: u32 = 2;
pub const LEVEL_MAX: u8 = 5;
/// Lowest and highest base level by `Difficulty` (off, easiest to hardest).
pub const LEVELS: [(u8, u8); 6] = [(1, 2), (0, 0), (0, 1), (1, 2), (2, 3), (3, 4)];
/// Share of a light, heavy and energy round's damage that structures take
/// from another miner's guns and units: plate and concrete stop bullets.
pub const SIEGE: [f32; 3] = [0.25, 1.0, 0.6];
/// The garrison goes no farther than this from its post, meters.
pub(crate) const POST_LEASH: f32 = 14.0;
/// Radius of a base's wall, and of the second one at level 5, meters.
const WALL_R: f32 = 37.0;
const OUTER_R: f32 = 50.0;
const WALL_SIDES: usize = 12;
/// Opening in a closed wall, away from the nests, meters.
const GATE: f32 = 7.0;
/// Power a base lands with on top of what it uses: for its first drills.
const SPARE_MW: f32 = 12.0;
/// Turn (radians) and step out (meters) from a spot in a ring, in the order
/// they are tried.
const RING_TRIES: [(f32, f32); 21] = {
    let turns = [0.0, 0.12, -0.12, 0.24, -0.24, 0.36, -0.36];
    let mut out = [(0.0, 0.0); 21];
    let mut i = 0;
    while i < 21 {
        out[i] = (turns[i / 3], -3.0 * (i % 3) as f32);
        i += 1;
    }
    out
};

/// Marks a target number (`Structure::target`, `FireOrder::Focus`) as a
/// structure's id; without it the number is a unit's.
const STRUCTURE_BIT: u64 = 1 << 63;

/// The target number of structure `id`.
pub fn structure_target(id: u32) -> u64 {
    STRUCTURE_BIT | id as u64
}

/// The structure a target number names, if it names one.
pub fn foe_structure(bits: u64) -> Option<u32> {
    // The Ascendant mark "something in range" with every bit set.
    (bits & STRUCTURE_BIT != 0 && bits != u64::MAX).then_some(bits as u32)
}

/// Another miner's base: what the `World` fields of the same names hold for
/// the player.
#[derive(Clone, Debug)]
pub struct Base {
    pub core_id: Option<u32>,
    pub core_pos: V2,
    pub bank: Bank,
    pub power: Power,
    pub research: ResearchState,
    pub prod: Prod,
    pub landed: Option<usize>,
    debug: bool,
    pub level: u8,
    /// The player has seen some of it.
    pub found: bool,
    /// Its Core was destroyed.
    pub fallen: bool,
    /// What it builds, mines and attacks (see `foreman`).
    pub(crate) foreman: crate::foreman::Foreman,
}

/// Another miner as the front end sees it.
#[derive(Clone, Copy, Debug)]
pub struct MinerView {
    /// Where its Core stands (or stood).
    pub at: [f32; 3],
    pub level: u8,
    pub found: bool,
    pub fallen: bool,
    /// Core HP fraction; 0 once destroyed.
    pub core_hp: f32,
}

/// A structure that other miners' guns can shoot.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Mark {
    id: u32,
    side: u8,
    gun: bool,
}

/// Guns aim at these: everything but conveyors and what lies on the ground.
pub(crate) fn can_be_shot(s: &Structure) -> bool {
    s.kind != StructKind::Conveyor && !s.kind.on_ground()
}

/// The point of a structure nearest to `p`.
pub(crate) fn nearest_point(s: &Structure, p: V2) -> V2 {
    if s.kind == StructKind::Wall {
        return s.a.lerp(s.b, point_segment(p, s.a, s.b).1);
    }
    let h = s.kind.footprint() as f32 * crate::terrain::NAV_CELL * 0.5;
    V2::new(
        p.x.clamp(s.pos.x - h, s.pos.x + h),
        p.y.clamp(s.pos.y - h, s.pos.y + h),
    )
}

/// Guns of a base of `level`, strongest outside: kind, number, distance from
/// the Core, and the angle of the first from the side the nests are on.
pub(crate) fn guns(level: u8) -> Vec<(StructKind, usize, f32, f32)> {
    use StructKind::*;
    let step = TAU / 12.0;
    let mut out = match level {
        0 => vec![(MachineGun, 2, 17.0, 0.0)],
        1 | 2 => vec![(MachineGun, 6, 28.0, 0.0)],
        _ => vec![
            (MachineGun, 3, 28.0, 0.0),
            (Gatling, 3, 28.0, PI / 3.0),
            (Flamethrower, 4, 28.0, step * 0.5),
        ],
    };
    if level >= 2 {
        out.push((Autocannon, 4, 27.0, step * 1.5));
        out.push((Mortar, 2, 21.0, PI * 0.25));
    }
    if level >= 4 {
        out.push((HeavyCannon, 2, 26.0, step * 2.2));
        out.push((Lancer, 4, 24.0, step * 0.8));
        out.push((ArcProjector, 4, 31.0, step * 2.5));
    }
    if level >= 5 {
        out.push((Lancer, 6, 44.0, step * 0.5));
    }
    out
}

/// Corners of the mine fields of a base from level 3.
pub(crate) fn mine_spots(c: V2, facing: f32) -> [(V2, V2); 4] {
    let h = V2::new(5.0, 5.0);
    [0.25, 0.75, 1.25, 1.75].map(|k| {
        let p = c + V2::from_angle(facing + PI * k) * 44.0;
        (p - h, p + h)
    })
}

/// Walls of a base of `level`: none, two arcs, a ring, two rings. There is a
/// gate on the side away from the nests.
pub(crate) fn walls(c: V2, facing: f32, level: u8) -> Vec<(V2, V2)> {
    let rings: &[f32] = match level {
        0 => &[],
        5.. => &[WALL_R, OUTER_R],
        _ => &[WALL_R],
    };
    let step = TAU / WALL_SIDES as f32;
    let mut out = Vec::new();
    for &r in rings {
        for k in 0..WALL_SIDES {
            let a = facing + step * k as f32;
            let off = crate::math::angle_diff(a, facing).abs();
            if level == 1 && off.min(PI - off) > 0.6 {
                continue;
            }
            let end = |s: f32| c + V2::from_angle(a + step * 0.5 * s) * r;
            let (p, q) = (end(-1.0), end(1.0));
            if k == WALL_SIDES / 2 {
                let half = (q - p).norm() * (GATE * 0.5);
                let mid = p.lerp(q, 0.5);
                out.extend([(p, mid - half), (mid + half, q)]);
            } else {
                out.push((p, q));
            }
        }
    }
    out
}

impl World {
    /// Runs `f` with the fields of `World` that belong to one base standing
    /// for side `k`'s.
    pub(crate) fn with_side<R>(&mut self, k: u8, f: impl FnOnce(&mut World) -> R) -> R {
        if k == self.side {
            return f(self);
        }
        debug_assert!(self.side == PLAYER, "sides do not nest");
        self.swap_base(k);
        self.side = k;
        let out = f(self);
        self.side = PLAYER;
        self.swap_base(k);
        out
    }

    fn swap_base(&mut self, k: u8) {
        use std::mem::swap;
        let b = &mut self.bases[k as usize - 1];
        swap(&mut self.core_id, &mut b.core_id);
        swap(&mut self.core_pos, &mut b.core_pos);
        swap(&mut self.bank, &mut b.bank);
        swap(&mut self.power, &mut b.power);
        swap(&mut self.research, &mut b.research);
        swap(&mut self.prod, &mut b.prod);
        swap(&mut self.landed, &mut b.landed);
        swap(&mut self.debug, &mut b.debug);
    }

    /// Runs `f` for the player's base, then for each other one still
    /// standing.
    pub(crate) fn each_side(&mut self, mut f: impl FnMut(&mut World)) {
        f(self);
        for k in 0..self.bases.len() {
            if !self.bases[k].fallen {
                self.with_side(k as u8 + 1, &mut f);
            }
        }
    }

    /// Where side `k`'s state is now: `None` in the `World` fields, else its
    /// place in `bases` (the player's waits in the slot of the side swapped
    /// in).
    pub(crate) fn slot(&self, k: u8) -> Option<usize> {
        match k {
            k if k == self.side => None,
            PLAYER => Some(self.side as usize - 1),
            k => Some(k as usize - 1),
        }
    }

    pub(crate) fn bank_mut(&mut self, k: u8) -> &mut Bank {
        match self.slot(k) {
            None => &mut self.bank,
            Some(i) => &mut self.bases[i].bank,
        }
    }

    /// Every Core standing.
    pub(crate) fn core_ids(&self) -> Vec<u32> {
        let others = self.bases.iter().filter_map(|b| b.core_id);
        self.core_id.into_iter().chain(others).collect()
    }

    /// Core position by side.
    pub(crate) fn core_spots(&self) -> Vec<V2> {
        (0..=self.bases.len() as u8)
            .map(|k| match self.slot(k) {
                None => self.core_pos,
                Some(i) => self.bases[i].core_pos,
            })
            .collect()
    }

    /// Share of their power that guns get, by side.
    pub(crate) fn defense_shares(&self) -> Vec<f32> {
        (0..=self.bases.len() as u8)
            .map(|k| match self.slot(k) {
                None => &self.power,
                Some(i) => &self.bases[i].power,
            })
            .map(|p| p.share(Tier::Defense))
            .collect()
    }

    /// Index of a unit the player commands.
    pub(crate) fn own_unit(&self, id: UnitId) -> Option<usize> {
        self.units
            .index_of(id)
            .filter(|&i| self.units.side[i] == PLAYER)
    }

    // --- Shooting at structures ------------------------------------------

    /// Lists what miners' guns can shoot at this tick.
    pub(crate) fn mark_structures(&mut self) {
        self.marks.clear();
        if self.bases.is_empty() {
            return;
        }
        let marks = self.structures.iter().flatten().filter(|s| can_be_shot(s));
        self.marks.extend(marks.map(|s| Mark {
            id: s.id,
            side: s.side,
            gun: s.kind.weapon().is_some(),
        }));
    }

    /// The point of structure `id` nearest `p`, if `side` can shoot it.
    pub(crate) fn mark_point(&self, side: u8, id: u32, p: V2) -> Option<V2> {
        let s = self.structure(id)?;
        (s.side != side && can_be_shot(s)).then(|| nearest_point(s, p))
    }

    /// Where the unit or structure behind a target number is, seen from
    /// `p`.
    pub(crate) fn target_point(&self, side: u8, bits: u64, p: V2) -> Option<V2> {
        match foe_structure(bits) {
            Some(id) => self.mark_point(side, id, p),
            None => self
                .units
                .index_of(UnitId::from_bits(bits))
                .map(|j| self.units.pos[j]),
        }
    }

    /// The structure a gun of `side` at `p` shoots: the one it is on while
    /// `covers` holds, else the nearest gun, else the nearest of the rest.
    pub(crate) fn mark_in_range(
        &self,
        side: u8,
        p: V2,
        keep: Option<u32>,
        covers: impl Fn(V2) -> bool,
    ) -> Option<(u32, V2)> {
        if self.marks.is_empty() || side == ALIENS {
            return None;
        }
        if let Some(id) = keep {
            if let Some(q) = self.mark_point(side, id, p).filter(|q| covers(*q)) {
                return Some((id, q));
            }
        }
        self.marks
            .iter()
            .filter(|m| m.side != side)
            .filter_map(|m| Some((m, self.mark_point(side, m.id, p)?)))
            .filter(|(_, q)| covers(*q))
            .min_by(|(m, q), (n, r)| {
                n.gun
                    .cmp(&m.gun)
                    .then(q.dist2(p).total_cmp(&r.dist2(p)))
                    .then(m.id.cmp(&n.id))
            })
            .map(|(m, q)| (m.id, q))
    }

    /// Another miner's structure the player has seen, nearest `at` within
    /// `r` meters.
    pub(crate) fn foe_structure_near(&self, at: V2, r: f32) -> Option<u32> {
        self.structures
            .iter()
            .flatten()
            .filter(|s| self.shows(s) && can_be_shot(s))
            .map(|s| (nearest_point(s, at).dist(at), s.id))
            .filter(|(d, _)| *d <= r)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id)| id)
    }

    /// A round lands on the structure it was fired at.
    pub(crate) fn strike_structure(&mut self, p: &Projectile) {
        let tick = self.tick;
        let Some(Some(st)) = self.structures.get_mut(p.structure as usize - 1) else {
            return;
        };
        if st.side == p.side {
            // It changed hands while the round was in the air.
            return;
        }
        if p.side == ALIENS {
            st.hp -= p.damage / st.mods.armor;
            return;
        }
        let class = match p.weapon.class() {
            DamageClass::Light => 0,
            DamageClass::Heavy => 1,
            DamageClass::Energy => 2,
        };
        st.hp -= p.damage * crate::tuning::get().siege[class] / st.mods.armor;
        let gap = (crate::threats::ATTACK_ALERT_GAP_S * crate::TICK_HZ as f32) as u64;
        let fresh = st.eco.last_hit == 0 || tick.saturating_sub(st.eco.last_hit) > gap;
        st.eco.last_hit = tick.max(1);
        if fresh && st.side == PLAYER {
            let (id, kind, at) = (st.id, st.kind, st.pos);
            let y = self.terrain.height_at(at);
            self.events.push(Event::UnderAttack {
                id,
                kind,
                at: [at.x, y, at.y],
            });
        }
    }

    // --- What the player knows --------------------------------------------

    /// Whether the player's map shows another miner's structure.
    pub(crate) fn shows(&self, s: &Structure) -> bool {
        s.side != PLAYER && (s.seen || self.fog.off)
    }

    /// Notes the structures of other miners that came into sight.
    pub(crate) fn find_miners(&mut self) {
        if self.bases.is_empty() || self.fog.off {
            return;
        }
        let mut found = Vec::new();
        for s in self.structures.iter_mut().flatten() {
            if s.side == PLAYER || s.seen {
                continue;
            }
            if [s.pos, s.a, s.b].iter().any(|p| self.fog.visible(*p)) {
                s.seen = true;
                let b = &mut self.bases[s.side as usize - 1];
                if !b.found {
                    b.found = true;
                    found.push(s.pos);
                }
            }
        }
        for p in found {
            let y = self.terrain.height_at(p);
            self.events.push(Event::MinerFound { at: [p.x, y, p.y] });
        }
    }

    pub fn miner_views(&self) -> Vec<MinerView> {
        self.bases
            .iter()
            .map(|b| MinerView {
                at: [
                    b.core_pos.x,
                    self.terrain.height_at(b.core_pos),
                    b.core_pos.y,
                ],
                level: b.level,
                found: b.found || b.fallen || self.fog.off,
                fallen: b.fallen,
                core_hp: b
                    .core_id
                    .and_then(|id| self.structure(id))
                    .map_or(0.0, |c| (c.hp / c.max_hp()).max(0.0)),
            })
            .collect()
    }

    /// Side `k`'s Core at `at` was destroyed: everything it has left is the
    /// player's.
    pub(crate) fn miner_falls(&mut self, k: u8, at: V2) {
        let b = &mut self.bases[k as usize - 1];
        b.core_id = None;
        b.fallen = true;
        let mut n = 0;
        for s in self.structures.iter_mut().flatten().filter(|s| s.side == k) {
            s.side = PLAYER;
            s.target = 0;
            s.fire = Default::default();
            n += 1;
        }
        for i in 0..self.units.len() {
            if self.units.side[i] == k {
                self.units.side[i] = PLAYER;
                self.units.target[i] = 0;
            }
        }
        self.links_dirty = true;
        self.mods_dirty = true;
        self.traps_dirty = true;
        self.fields_dirty = true;
        self.turn_from(k);
        let y = self.terrain.height_at(at);
        self.events.push(Event::MinerFallen {
            at: [at.x, y, at.y],
            structures: n,
        });
    }

    // --- Landing ----------------------------------------------------------

    /// The player's landing site, then the sites other miners take.
    pub(crate) fn pick_miner_sites(&self, site: usize) -> Vec<usize> {
        let mut free: Vec<usize> = (0..self.map.sites.len()).filter(|&s| s != site).collect();
        let n = (self.mission.other_miners() as usize).min(free.len());
        let mut rng = Rng::new(self.seed ^ 0x51de);
        let mut out = vec![site];
        for _ in 0..n {
            out.push(free.remove(rng.below(free.len() as u32) as usize));
        }
        out
    }

    /// Lands a miner at each of `sites`, its level from the mission file or
    /// else the seed within the difficulty's range.
    pub(crate) fn land_miners(&mut self, sites: &[usize]) {
        let mut rng = Rng::new(self.seed ^ 0x1e7e);
        for &site in sites {
            let (lo, hi) = crate::tuning::get().miner_level[self.sentry.difficulty as usize];
            let drawn = lo + rng.below((hi.max(lo) - lo + 1) as u32) as u8;
            let level = self.mission.miner_level.unwrap_or(drawn).min(LEVEL_MAX);
            self.bases.push(Base {
                core_id: None,
                core_pos: self.map.sites[site].pos,
                bank: Bank {
                    ore: 500.0 * (1.0 + level as f32),
                    crystals: 100.0 * level as f32,
                },
                power: Default::default(),
                research: Default::default(),
                prod: Default::default(),
                landed: Some(site),
                debug: false,
                level,
                found: false,
                fallen: false,
                foreman: Default::default(),
            });
            self.with_side(self.bases.len() as u8, |w| w.build_miner(site, level));
        }
        self.recompute_links();
    }

    /// Spots of `n` evenly around the Core `r` meters out, the first at
    /// `from` radians, and their angles: the even ones first, then others
    /// beside and inside them for what does not fit.
    pub(crate) fn ring_spots(&self, n: usize, r: f32, from: f32) -> Vec<(V2, f32)> {
        let mut out = Vec::new();
        for (da, dr) in RING_TRIES {
            for k in 0..n {
                let a = from + TAU * k as f32 / n as f32 + da;
                out.push((self.core_pos + V2::from_angle(a) * (r + dr), a));
            }
        }
        out
    }

    /// `n` of a kind in a ring; one that does not fit moves in or along.
    fn ring(&mut self, kind: StructKind, n: usize, r: f32, from: f32) -> Vec<u32> {
        let c = self.core_pos;
        let mut out = Vec::new();
        for k in 0..n {
            let a = from + TAU * k as f32 / n as f32;
            let spot = RING_TRIES.iter().find_map(|(da, dr)| {
                let p = c + V2::from_angle(a + da) * (r + dr);
                self.place_built(kind, p, p, a + da)
            });
            out.extend(spot);
        }
        out
    }

    /// A miner's base as it stands `level` stages in.
    fn build_miner(&mut self, site: usize, level: u8) {
        use StructKind::*;
        let st = self.map.sites[site].clone();
        let c = st.pos;
        let dep = self.map.deposits[st.deposit].pos;
        let fwd = (self.map.hive_center - c).norm();
        let side = (dep - c).norm();
        let (f, s) = (fwd.angle(), side.angle());
        let core = self.place_built(Core, c, c, 0.0);
        let drill = if level == 0 { DrillSmall } else { DrillLarge };
        let drill = self.place_built(drill, dep, dep, s);
        if let (Some(core), Some(drill)) = (core, drill) {
            self.belt_built(drill, core);
        }
        if level > 0 {
            // The plant behind the Core, depots on both sides of it: from
            // there crates reach every gun inside the wall.
            let at = c - side * 17.0;
            let plant = self.place_built(MunitionsPlant, at, at, s);
            if let (Some(core), Some(plant)) = (core, plant) {
                self.belt_built(core, plant);
                for d in [fwd, -fwd] {
                    let p = c + d * 16.0;
                    if let Some(depot) = self.place_built(Depot, p, p, s) {
                        self.belt_built(plant, depot);
                        if let Some(Some(s)) = self.structures.get_mut(depot as usize) {
                            s.eco.target[Item::Ore as usize] = 0;
                            s.eco.store[Item::Ammo as usize] = crate::economy::DEPOT_AMMO;
                        }
                    }
                }
            }
        }
        for (kind, n, r, from) in guns(level) {
            for id in self.ring(kind, n, r, f + from) {
                if level < 5 {
                    continue;
                }
                if let Some(Some(s)) = self.structures.get_mut(id as usize) {
                    s.level = 3;
                }
            }
        }
        // Mines, then walls.
        if level >= 3 {
            for (lo, hi) in mine_spots(c, f) {
                self.place_built(MineField, lo, hi, 0.0);
            }
        }
        for (a, b) in walls(c, f, level) {
            let id = self.place_built(Wall, a, b, 0.0);
            if let Some(Some(s)) = id.map(|id| &mut self.structures[id as usize]) {
                if level >= 4 {
                    s.addon = Addon::Electric;
                }
            }
        }
        // Factories behind the Core: for workers, and for the units it has
        // the robotics to build.
        self.research.level[Research::Robotics as usize] = crate::foreman::robotics(level);
        for (kind, from) in [(Factory, 0), (FactoryMedium, 3), (FactoryLarge, 5)] {
            if level >= from {
                self.near_core(kind, f + PI);
            }
        }
        // Reactors last, in what room is left, until they carry it all.
        self.count_power();
        while self.power.supply < self.power.used + SPARE_MW {
            if !self.near_core(Reactor, f + PI) {
                break;
            }
            self.count_power();
        }
        self.power.metered = true;
        self.refresh_mods();
        self.mods_dirty = true;
        for s in self.structures.iter_mut().flatten() {
            if s.side == self.side {
                s.hp = s.max_hp();
            }
        }
        // The crew, and a garrison that holds its post.
        let crew = [1, 2, 3, 4, 4, 5][level as usize];
        self.garrison(UnitKind::Crew, crew, c - fwd * 9.0, false);
        let (scouts, walkers, heavy) = [
            (0, 0, 0),
            (0, 0, 0),
            (2, 0, 0),
            (2, 3, 0),
            (2, 5, 0),
            (2, 4, 2),
        ][level as usize];
        let post = c + fwd * 22.0;
        self.garrison(UnitKind::Scout, scouts, c - side * 24.0, true);
        self.garrison(UnitKind::Walker, walkers, post, true);
        self.garrison(UnitKind::HeavyWalker, heavy, post, true);
        self.hire_foreman(crew, post, f);
    }

    /// Puts up a building in the first free place out from the Core, the
    /// side toward `from` radians first.
    fn near_core(&mut self, kind: StructKind, from: f32) -> bool {
        self.core_spots_out(from)
            .into_iter()
            .any(|(p, a)| self.place_built(kind, p, p, a).is_some())
    }

    /// Places for buildings around the Core, nearest first.
    pub(crate) fn core_spots_out(&self, from: f32) -> Vec<(V2, f32)> {
        let mut out = Vec::new();
        for r in [18.0, 22.0, 30.0, 26.0, 43.0, 50.0, 57.0] {
            for k in 0..18 {
                let turn = 0.35 * ((k + 1) / 2) as f32;
                let a = from + if k % 2 == 0 { turn } else { -turn };
                out.push((self.core_pos + V2::from_angle(a) * r, a));
            }
        }
        out
    }

    fn garrison(&mut self, kind: UnitKind, n: u32, at: V2, hold: bool) {
        for k in 0..n as usize {
            let p = at + crate::world::formation_slot(k, 4.0);
            let p = self.open_point(p);
            let heading = (p - self.core_pos).angle();
            let id = self.units.spawn(kind, p, heading);
            if let Some(i) = self.units.index_of(id) {
                self.units.side[i] = self.side;
                if hold {
                    self.units.order[i] = Order::Hold {
                        anchor: p,
                        leash: POST_LEASH,
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::economy::Status;
    use crate::map::{MapSize, Resource};
    use crate::mission::Mission;
    use crate::tick::step;
    use crate::TICK_HZ;

    fn mission(seed: u64, size: MapSize, miners: u32, level: u8) -> Mission {
        let mut m = Mission::seeded(seed);
        m.size = size;
        m.miners = Some(miners);
        m.miner_level = Some(level);
        m
    }

    fn landed(seed: u64, level: u8) -> World {
        let mut w = World::from_mission(&mission(seed, MapSize::Small, 1, level));
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        w
    }

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * TICK_HZ as f32) as usize {
            step(w);
        }
    }

    fn count(w: &World, side: u8, pick: impl Fn(&Structure) -> bool) -> usize {
        let all = w.structures.iter().flatten();
        all.filter(|s| s.side == side && pick(s)).count()
    }

    #[test]
    fn bases_grow_with_their_level_and_run_on_their_own() {
        for seed in [1u64, 2, 3, 7] {
            let mut guns = 0;
            for level in 0..=LEVEL_MAX {
                let mut w = landed(seed, level);
                let n = count(&w, 1, |s| s.kind.weapon().is_some());
                assert!(n > guns || level == 2 && n >= guns, "level {level}: {n}");
                guns = n;
                run(&mut w, 40.0);
                let b = &w.bases[0];
                assert!(b.core_id.is_some() && b.core_pos != w.core_pos);
                let (p, used) = (&b.power, b.power.used);
                assert!(p.supply >= used, "seed {seed} level {level}: {p:?}");
                assert!(b.prod.total[0] > 0.0, "seed {seed} level {level}: no ore");
                let dry = count(&w, 1, |s| {
                    s.kind.weapon().is_some()
                        && matches!(s.eco.status, Status::NoAmmo | Status::NoSupply)
                });
                if level > 0 {
                    assert_eq!(dry, 0, "seed {seed} level {level}: guns without supply");
                }
                // It is out of the player's sight, and adds nothing to
                // the player's base.
                assert!(!b.found && !w.miner_views()[0].found);
                assert_eq!(w.own_views().len(), count(&w, PLAYER, |_| true));
            }
        }
    }

    #[test]
    fn another_base_leaves_the_players_economy_alone() {
        let ore = |miners: u32| {
            let mut w = World::from_mission(&mission(7, MapSize::Small, miners, 3));
            w.apply(&Command::Land(0));
            w.apply(&Command::SetSpawning(false));
            run(&mut w, 60.0);
            (w.bank.ore, w.bank.crystals, w.power.used, w.prod.total)
        };
        assert_eq!(ore(0), ore(1));
    }

    #[test]
    fn all_ore_is_three_quotas_a_miner_and_no_deposit_takes_over_30_minutes() {
        for size in MapSize::ALL {
            let quota = size.default_stats().quota;
            for miners in 0..=2 {
                for seed in [1u64, 2, 7] {
                    let mut w = World::from_mission(&mission(seed, size, miners, 1));
                    w.apply(&Command::Land(1));
                    let ore = w.deposits.iter().filter(|d| d.kind == Resource::Ore);
                    let total: f32 = ore.clone().map(|d| d.amount).sum();
                    let want = (miners + 1) as f32 * quota * 3.0;
                    assert!((total - want).abs() < 60.0, "{size:?}: {total} of {want}");
                    let rate =
                        crate::economy::drill_rate(StructKind::DrillLarge, w.map.vein) * 60.0;
                    let longest = ore
                        .clone()
                        .map(|d| d.amount / (rate * d.richness))
                        .fold(0.0, f32::max);
                    let fields = ore.map(|d| d.amount).fold(f32::MAX, f32::min);
                    println!(
                        "{size:?} {miners} others, seed {seed}: {} deposits, least {fields}, longest {longest:.1} min",
                        w.deposits.len()
                    );
                    assert!(longest <= 30.0, "{size:?}: {longest} minutes");
                }
            }
        }
    }

    /// Sends `n` of a kind next to the other miner's base at a structure.
    fn attack(w: &mut World, kind: UnitKind, n: u32, target: StructKind) -> Vec<UnitId> {
        let c = w.bases[0].core_pos;
        let at = c + (w.core_pos - c).norm() * 48.0;
        let from = w.units.len();
        w.spawn_group(kind, at, n, 5.0);
        let ids = w.units.id[from..].to_vec();
        let all = w.structures.iter().flatten();
        let t = all
            .filter(|s| s.side == 1 && s.kind == target)
            .map(|s| s.id)
            .next()
            .unwrap();
        w.apply(&Command::Order {
            units: ids.clone(),
            order: Order::Attack {
                id: t,
                at: V2::ZERO,
            },
            queue: false,
        });
        ids
    }

    #[test]
    fn its_guns_shoot_units_that_come_close() {
        let mut w = landed(7, 2);
        let ids = attack(&mut w, UnitKind::Crew, 4, StructKind::Core);
        run(&mut w, 20.0);
        assert!(ids.iter().all(|i| w.units.index_of(*i).is_none()));
        // The player saw part of the base on the way.
        assert!(w.bases[0].found);
    }

    #[test]
    fn taking_the_core_takes_the_base() {
        let mut w = landed(7, 1);
        w.infinite_ammo = true;
        attack(&mut w, UnitKind::HeavyWalker, 14, StructKind::Core);
        let mut fell = false;
        for _ in 0..240 * TICK_HZ {
            step(&mut w);
            fell |= w
                .events
                .iter()
                .any(|e| matches!(e, Event::MinerFallen { .. }));
            if fell {
                break;
            }
        }
        assert!(fell, "{:?}", w.miner_views());
        assert_eq!(count(&w, 1, |_| true), 0);
        assert!(!w.defeated);
        let drills = count(&w, PLAYER, |s| s.kind == StructKind::DrillLarge);
        assert_eq!(drills, 2);
        run(&mut w, 5.0);
        assert!(w.units.side.iter().all(|&s| s != 1));
    }

    #[test]
    fn guns_of_both_sides_duel() {
        let mut w = landed(7, 1);
        let c = w.bases[0].core_pos;
        let all = w.structures.iter().flatten();
        let gun = all
            .filter(|s| s.side == 1 && s.kind == StructKind::MachineGun)
            .min_by(|a, b| a.pos.dist(w.core_pos).total_cmp(&b.pos.dist(w.core_pos)))
            .map(|s| (s.id, s.pos))
            .unwrap();
        let p = gun.1 + (gun.1 - c).norm() * 20.0;
        let mine = w.place_built(StructKind::Autocannon, p, p, 0.0).unwrap();
        // The player cannot give orders to what is not theirs.
        w.apply(&Command::Demolish(gun.0));
        assert!(w.structure(gun.0).is_some());
        let mut alarm = false;
        for _ in 0..10 * TICK_HZ {
            step(&mut w);
            alarm |= w
                .events
                .iter()
                .any(|e| matches!(e, Event::UnderAttack { id, .. } if *id == mine));
        }
        assert!(alarm);
        let hp = w.structure(gun.0).map_or(0.0, |s| s.hp);
        assert!(hp < 700.0, "{hp}");
        // Nothing goes onto the other miner's ground works or walls.
        let all = w.structures.iter().flatten();
        let wall = all
            .filter(|s| s.side == 1 && s.kind == StructKind::Wall)
            .map(|s| s.pos)
            .next()
            .unwrap();
        assert!(w.place(StructKind::MachineGun, wall, wall, 0.0).is_err());
    }
}
