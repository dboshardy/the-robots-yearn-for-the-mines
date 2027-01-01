//! How the other miners run their bases.
//!
//! Each base has a [`Foreman`] that decides every [`THINK_TICKS`]. It works
//! through the same calls and at the same prices as the player: sites need
//! crew or a conveyor, units come out of factories, ore out of deposits.
//!
//! - **Plan**: a [`Job`] per structure of the base. What is destroyed is
//!   placed again, once no enemy is near, and joined to the network again.
//! - **Expansion**: conveyors and hubs out to the nearest deposit that
//!   nobody mines, a drill there and guns beside it.
//! - **Level**: guns, walls and factories of the next level, one at a time.
//! - **Army and raids**: combat units up to a number that grows with the
//!   level. Every few minutes a party of them gathers outside another base,
//!   the player's or another miner's, and shoots its way in, structure by
//!   structure, until it is beaten or out of ammunition.
//!
//! How often and how strong is in the `[miners]` section of the tuning file.

use crate::economy::{deposit_for, is_network, is_worker, Link};
use crate::flow::{FlowField, UNREACHABLE};
use crate::kinds::UnitKind;
use crate::map::Resource;
use crate::math::{hash_unit, V2};
use crate::miners::{can_be_shot, nearest_point, LEVEL_MAX, PLAYER, POST_LEASH};
use crate::structures::{wall_cells, PlaceError, StructKind, Structure};
use crate::units::{Order, UnitId};
use crate::upgrades::{Addon, Research, UpKind};
use crate::world::{Event, World, NO_STRUCT};
use crate::TICK_HZ;

/// Ticks between two decisions of a base.
const THINK_TICKS: u64 = 2 * TICK_HZ as u64;
/// Defaults of the `[miners]` tuning keys of the same names.
pub const EXPAND_MINUTES: f32 = 5.0;
pub const LEVEL_UP_MINUTES: f32 = 8.0;
pub const RAID_FIRST_MINUTES: f32 = 12.0;
pub const RAID_EVERY_MINUTES: f32 = 6.0;
pub const RAID_UNITS: f32 = 2.0;
pub const RAID_UNITS_PER_LEVEL: f32 = 2.0;

/// Seconds a structure stays down before it is placed again, and how far
/// enemies must be.
const REBUILD_AFTER_S: f32 = 20.0;
const QUIET_RANGE: f32 = 45.0;
/// Sites open at once.
const SITES_MAX: usize = 3;
/// Ore kept back from new projects and units.
const RESERVE: f32 = 300.0;
/// Longest piece of a conveyor on the way to a deposit, meters.
const PIECE_MAX: f32 = 44.0;
/// From the drill to the hub that serves the outpost, meters.
const HUB_GAP: f32 = 9.0;
/// Least power an outpost takes.
const OUTPOST_MW: f32 = 8.0;
/// Ways to lay a route that are tried before the deposit is given up.
const ROUTE_TRIES: usize = 40;
/// Meters a conveyor goes around for each cell right beside an obstacle.
const CLOSE_COST: f32 = 8.0;
/// Deposits this near another Core are left to it, and this near armed
/// enemies or a nest to them.
const RIVAL_CLEAR: f32 = 70.0;
const NEST_CLEAR: f32 = 50.0;
/// Least ore worth a drill.
const DEPOSIT_MIN: f32 = 300.0;
/// Units that stay home when a party leaves.
const GUARD: usize = 2;
/// A party gathers this far from what it attacks, meters.
const RALLY_GAP: f32 = 65.0;
/// It turns back below this share of its units or rounds.
const BEATEN: f32 = 0.4;
const DRY: f32 = 0.2;
/// Seconds on one target without doing it any damage, and for a whole raid.
const STUCK_S: f32 = 45.0;
const RAID_MAX_S: f32 = 480.0;
/// A party goes this many meters farther for each gun that covers a target
/// within this range.
const GUN_DETOUR: f32 = 8.0;
const GUN_COVER: f32 = 30.0;
/// Enemy units this near a party are fought before it goes on, for so long.
const FIGHT_RANGE: f32 = 26.0;
const STAND_MAX_S: f32 = 25.0;
/// Chance that a party goes for a base that is not the nearest.
const FAR_TARGET: f32 = 0.3;

/// A structure the base wants to have.
#[derive(Clone, Debug)]
pub struct Job {
    pub kind: StructKind,
    a: V2,
    b: V2,
    yaw: f32,
    /// The structure it is joined to, toward the Core.
    feed: Option<V2>,
    /// Out at a deposit, not at the base.
    outpost: bool,
    addon: Addon,
    level: u8,
    /// Tick it was found missing (0: it stands).
    lost: u64,
}

impl Job {
    fn of(s: &Structure, feed: Option<V2>, outpost: bool) -> Job {
        Job {
            kind: s.kind,
            a: s.a,
            b: s.b,
            yaw: if s.kind.is_field() { s.spacing } else { s.yaw },
            feed,
            outpost,
            addon: s.addon,
            level: s.level,
            lost: 0,
        }
    }

    fn is(&self, s: &Structure) -> bool {
        s.kind == self.kind && s.a.dist2(self.a) < 0.1 && s.b.dist2(self.b) < 0.1
    }

    /// What is rebuilt first.
    fn rank(&self) -> u8 {
        match self.kind {
            k if k.is_generator() => 0,
            StructKind::Hub => 1,
            k if k.mines().is_some() => 1,
            StructKind::MunitionsPlant | StructKind::Depot | StructKind::Factory => 2,
            k if k.weapon().is_some() => 3,
            _ => 4,
        }
    }
}

/// A party on its way.
#[derive(Clone, Debug)]
struct Raid {
    prey: u8,
    party: Vec<UnitId>,
    size: usize,
    rally: V2,
    /// Gathered, or tired of waiting.
    assault: bool,
    /// Tick to stop waiting at the rally point.
    wait: u64,
    /// Tick to turn back at the latest.
    end: u64,
    /// The structure it is on, its HP when last seen to drop, and when.
    focus: Option<(u32, f32, u64)>,
    /// Since when it has stood to fight units, and until when it presses on
    /// without looking at them.
    stand: Option<u64>,
    press: u64,
    /// Structures it could not get at.
    skip: Vec<u32>,
    reported: bool,
}

/// What one base is up to.
#[derive(Clone, Debug, Default)]
pub struct Foreman {
    pub plan: Vec<Job>,
    workers: usize,
    /// Where units stand by.
    post: V2,
    /// The side the nests are on, radians from the Core.
    face: f32,
    next_expand: u64,
    next_level: u64,
    pub(crate) next_raid: u64,
    /// Deposits not to try before a tick.
    shunned: Vec<(usize, u64)>,
    /// Something could not be placed for lack of power.
    short: bool,
    /// Wall rings of this level (plus one) are in the plan.
    walled: u8,
    raid: Option<Raid>,
}

/// What became of a try to place the next part of a level.
#[derive(PartialEq)]
enum Step {
    Placed,
    Waits,
    Nothing,
}

fn secs(s: f32) -> u64 {
    (s * TICK_HZ as f32) as u64
}

fn minutes(m: f32) -> u64 {
    (m * 60.0 * TICK_HZ as f32) as u64
}

/// Units in a raiding party of a base of this level.
pub fn raid_size(level: u8) -> usize {
    let t = crate::tuning::get();
    (t.raid_units + t.raid_units_per_level * level as f32).round() as usize
}

/// Combat robotics a base works toward at a level.
pub(crate) fn robotics(level: u8) -> u8 {
    [0, 1, 1, 2, 2, 3][level.min(LEVEL_MAX) as usize]
}

impl World {
    /// The bases decide, each at its own ticks.
    pub(crate) fn foremen_step(&mut self) {
        for k in 0..self.bases.len() {
            let b = &mut self.bases[k];
            if b.fallen || b.core_id.is_none() {
                continue;
            }
            if !(self.tick + 13 * k as u64).is_multiple_of(THINK_TICKS) {
                continue;
            }
            let mut fm = std::mem::take(&mut b.foreman);
            self.with_side(k as u8 + 1, |w| {
                let settled = w.keep_plan(&mut fm);
                w.keep_workers(&fm);
                w.keep_power(&mut fm);
                if settled && w.bank.ore >= RESERVE {
                    w.grow(&mut fm);
                }
                w.keep_army(&fm);
                w.run_raid(&mut fm);
            });
            self.bases[k].foreman = fm;
        }
    }

    fn own_level(&self) -> u8 {
        self.bases[self.side as usize - 1].level
    }

    /// The plan of a base that just landed: all that stands.
    pub(crate) fn hire_foreman(&mut self, workers: u32, post: V2, face: f32) {
        let t = crate::tuning::get();
        // Each conveyor joins two buildings; follow them out from the Core.
        let mut feed: Vec<Option<Option<V2>>> = vec![None; self.structures.len()];
        let mut open: Vec<u32> = self.core_id.into_iter().collect();
        for &c in &open {
            feed[c as usize] = Some(None);
        }
        while let Some(id) = open.pop() {
            let at = self.structure(id).map(|s| s.pos);
            for s in self.structures.iter().flatten() {
                let Some(b) = &s.eco.belt else { continue };
                let (Link::Node(x), Link::Node(y)) = (b.from, b.to) else {
                    continue;
                };
                for (p, q) in [(x, y), (y, x)] {
                    if p == id && feed[q as usize].is_none() {
                        feed[q as usize] = Some(at);
                        open.push(q);
                    }
                }
            }
        }
        let own = self.structures.iter().flatten();
        let own = own.filter(|s| s.side == self.side);
        let plan = own
            .filter(|s| !matches!(s.kind, StructKind::Core | StructKind::Conveyor))
            .map(|s| Job::of(s, feed[s.id as usize].flatten(), false))
            .collect();
        let level = self.own_level();
        // Bases do not act in step.
        let late = |key: u64| 0.8 + 0.4 * hash_unit(self.seed, self.side as u64, key);
        let fm = Foreman {
            plan,
            workers: workers as usize,
            post,
            face,
            next_expand: self.tick + minutes(t.expand_minutes * late(1) * 0.5),
            next_level: self.tick + minutes(t.level_up_minutes * late(2)),
            next_raid: self.tick + minutes(t.raid_first_minutes * late(3)),
            walled: level,
            ..Foreman::default()
        };
        self.bases[self.side as usize - 1].foreman = fm;
    }

    // --- The plan ---------------------------------------------------------

    fn standing(&self, j: &Job) -> Option<&Structure> {
        let mut all = self.structures.iter().flatten();
        all.find(|s| s.side == self.side && j.is(s))
    }

    /// An armed enemy or a nest within `r` of `p`.
    fn enemy_near(&self, p: V2, r: f32) -> bool {
        let u = &self.units;
        (0..u.len()).any(|i| {
            u.side[i] != self.side
                && u.pos[i].dist2(p) <= r * r
                && !is_worker(u.kind[i])
                && u.hp[i] > 0.0
        })
    }

    /// Places again what is gone and joins what is cut off. True if nothing
    /// is left to do.
    fn keep_plan(&mut self, fm: &mut Foreman) -> bool {
        self.sweep_belts();
        // Drills move on when their deposit is empty, and leave it to
        // whoever took it.
        let mut dry = Vec::new();
        fm.plan.retain(|j| {
            let Some(d) = deposit_for(&self.deposits, j.kind, j.a) else {
                return j.kind.mines().is_none();
            };
            let stands = self.standing(j).map(|s| s.id);
            let taken = stands.is_none() && self.mined(d);
            let empty = self.deposits[d].amount <= 0.0;
            if empty {
                dry.extend(stands);
            }
            !taken && !empty
        });
        for id in dry {
            self.remove_structure(id, false);
        }
        let mut open = self.open_sites();
        let mut settled = open < SITES_MAX;
        let mut order: Vec<usize> = (0..fm.plan.len()).collect();
        order.sort_by_key(|&i| (fm.plan[i].outpost, fm.plan[i].rank(), i));
        let wait = secs(REBUILD_AFTER_S);
        for i in order {
            let j = fm.plan[i].clone();
            if let Some(s) = self.standing(&j) {
                let (id, built, busy) = (s.id, s.eco.built, s.upgrade.is_some());
                let (addon, level) = (s.addon, s.level);
                fm.plan[i].lost = 0;
                if let (Some(from), false, false) = (j.feed, self.links_dirty, self.on_net(id)) {
                    if self.own_node(from) {
                        let _ = self.place(StructKind::Conveyor, from, j.a, 0.0);
                    }
                }
                if built && !busy {
                    if addon != j.addon && j.addon != Addon::None {
                        self.order_upgrade(id, UpKind::Addon(j.addon));
                    } else if level < j.level {
                        self.order_upgrade(id, UpKind::Level);
                    }
                }
                continue;
            }
            if j.lost == 0 {
                fm.plan[i].lost = self.tick;
                settled = false;
                continue;
            }
            if self.tick - j.lost < wait {
                settled = false;
                continue;
            }
            if self.enemy_near(j.a, QUIET_RANGE) {
                fm.plan[i].lost = self.tick;
                settled = false;
                continue;
            }
            if open >= SITES_MAX || self.bank.ore < j.kind.ore_cost() * 0.5 {
                settled = false;
                continue;
            }
            match self.place(j.kind, j.a, j.b, j.yaw) {
                Ok(_) => {
                    open += 1;
                    settled = false;
                }
                Err(PlaceError::NoPower) => {
                    fm.short = true;
                    settled = false;
                }
                // No crystals, or something else stands there now.
                Err(_) => {}
            }
        }
        settled
    }

    /// Sites of the base that need a worker.
    fn open_sites(&self) -> usize {
        let all = self.structures.iter().flatten();
        all.filter(|s| s.side == self.side && !s.eco.built && !is_network(s.kind))
            .count()
    }

    /// Whether a building of the base stands at `p`.
    fn own_node(&self, p: V2) -> bool {
        self.structures
            .iter()
            .flatten()
            .any(|s| s.side == self.side && s.kind != StructKind::Conveyor && s.pos.dist2(p) < 0.1)
    }

    /// Takes up the conveyors that lead nowhere since a building is gone.
    fn sweep_belts(&mut self) {
        loop {
            let loose: Vec<u32> = self
                .structures
                .iter()
                .flatten()
                .filter(|s| s.side == self.side)
                .filter(|s| {
                    let b = s.eco.belt.as_ref();
                    b.is_some_and(|b| b.from == Link::None || b.to == Link::None)
                })
                .map(|s| s.id)
                .collect();
            if loose.is_empty() {
                return;
            }
            for id in loose {
                self.remove_structure(id, false);
            }
        }
    }

    /// Builds bots for workers that died.
    fn keep_workers(&mut self, fm: &Foreman) {
        let u = &self.units;
        let have = (0..u.len())
            .filter(|&i| u.side[i] == self.side && is_worker(u.kind[i]))
            .count();
        let Some((id, queued)) = self.factory(StructKind::Factory, UnitKind::Bot) else {
            return;
        };
        if have + queued < fm.workers && queued < 2 {
            self.queue_unit(id, UnitKind::Bot);
        }
    }

    /// The base's factory of a kind, if built, and how many of `unit` all
    /// of them have queued.
    fn factory(&self, kind: StructKind, unit: UnitKind) -> Option<(u32, usize)> {
        let all = self.structures.iter().flatten();
        let own = all.filter(|s| s.side == self.side && s.kind == kind && s.eco.built);
        let mut out: Option<(u32, usize)> = None;
        for s in own {
            let n = s.eco.queue.iter().filter(|k| **k == unit).count();
            out = Some(out.map_or((s.id, n), |(id, m)| (id, m + n)));
        }
        out
    }

    /// One more generator when something did not fit the supply.
    fn keep_power(&mut self, fm: &mut Foreman) {
        if !std::mem::take(&mut fm.short) {
            return;
        }
        let kind = self.site_generator().unwrap_or(StructKind::Reactor);
        let mut all = self.structures.iter().flatten();
        if all.any(|s| s.side == self.side && s.kind.is_generator() && !s.eco.built) {
            return;
        }
        self.place_near(fm, kind, None);
    }

    /// Adds a building of the base to the plan, in the first free place out
    /// from the Core, joined to `feed`.
    fn place_near(&mut self, fm: &mut Foreman, kind: StructKind, feed: Option<V2>) -> Step {
        let back = fm.face + std::f32::consts::PI;
        for (p, a) in self.core_spots_out(back) {
            if self.check_place(kind, p, p).is_err() {
                continue;
            }
            match self.add_job(fm, kind, p, p, a, feed, false) {
                Ok(_) => return Step::Placed,
                Err(PlaceError::NoPower) => {
                    fm.short = true;
                    return Step::Waits;
                }
                Err(PlaceError::NoCrystals) => return Step::Waits,
                Err(_) => {}
            }
        }
        Step::Nothing
    }

    /// Places a structure, joins it to `feed`, and adds it to the plan.
    #[allow(clippy::too_many_arguments)]
    fn add_job(
        &mut self,
        fm: &mut Foreman,
        kind: StructKind,
        a: V2,
        b: V2,
        yaw: f32,
        feed: Option<V2>,
        outpost: bool,
    ) -> Result<u32, PlaceError> {
        let id = self.place(kind, a, b, yaw)?;
        let s = self.structure(id).expect("just placed");
        let job = Job::of(s, feed, outpost);
        if let Some(from) = feed {
            if let Err(e) = self.place(StructKind::Conveyor, from, job.a, 0.0) {
                self.remove_structure(id, false);
                return Err(e);
            }
        }
        fm.plan.push(job);
        Ok(id)
    }

    // --- Growth -----------------------------------------------------------

    fn grow(&mut self, fm: &mut Foreman) {
        let t = crate::tuning::get();
        let level = self.own_level();
        let drills = fm.plan.iter().filter(|j| j.outpost);
        let drills = drills.filter(|j| j.kind.mines().is_some()).count();
        if self.tick >= fm.next_expand && t.expand_minutes > 0.0 && drills < 2 + level as usize {
            match self.expand(fm) {
                Step::Placed => fm.next_expand = self.tick + minutes(t.expand_minutes),
                // Nothing to take: look again in a while.
                Step::Nothing => fm.next_expand = self.tick + minutes(1.0),
                Step::Waits => {}
            }
            return;
        }
        let due = self.tick >= fm.next_level && t.level_up_minutes > 0.0 && level < LEVEL_MAX;
        if due && self.next_part(fm, level + 1) == Step::Nothing && self.open_sites() == 0 {
            self.bases[self.side as usize - 1].level = level + 1;
            fm.next_level = self.tick + minutes(t.level_up_minutes);
        }
    }

    /// Places the next thing a base of `level` has and this one lacks.
    fn next_part(&mut self, fm: &mut Foreman, level: u8) -> Step {
        use StructKind::*;
        let c = self.core_pos;
        let has = |fm: &Foreman, k: StructKind| {
            let mine = fm.plan.iter().filter(|j| !j.outpost);
            mine.filter(|j| j.kind == k).count()
        };
        // A large drill takes the place of the small one.
        if let Some(i) = fm.plan.iter().position(|j| j.kind == DrillSmall) {
            let mw = |k| crate::power::load_of(k, 0.0, 1, Addon::None, 0);
            self.count_power();
            if !self.power.fits(mw(DrillLarge) - mw(DrillSmall)) {
                fm.short = true;
                return Step::Waits;
            }
            let j = fm.plan.remove(i);
            if let Some(id) = self.standing(&j).map(|s| s.id) {
                self.remove_structure(id, false);
            }
            self.sweep_belts();
            let _ = self.add_job(fm, DrillLarge, j.a, j.a, j.yaw, j.feed, false);
            return Step::Placed;
        }
        if has(fm, MunitionsPlant) == 0 {
            return self.place_near(fm, MunitionsPlant, Some(c));
        }
        if has(fm, Depot) < 2 {
            let plant = fm.plan.iter().find(|j| j.kind == MunitionsPlant);
            let plant = plant.map(|j| j.a);
            return self.place_near(fm, Depot, plant);
        }
        for (k, from) in [(Factory, 0), (FactoryMedium, 3), (FactoryLarge, 5)] {
            if level >= from && has(fm, k) == 0 {
                match self.place_near(fm, k, None) {
                    Step::Nothing => {}
                    s => return s,
                }
            }
        }
        // Guns: what the next level has more of.
        let face = fm.face;
        let mut left = std::collections::HashMap::new();
        for (kind, n, r, from) in crate::miners::guns(level) {
            let have = left.entry(kind).or_insert_with(|| has(fm, kind));
            let got = (*have).min(n);
            *have -= got;
            if got == n {
                continue;
            }
            for (p, a) in self.ring_spots(n, r, face + from) {
                if self.check_place(kind, p, p).is_err() {
                    continue;
                }
                match self.add_job(fm, kind, p, p, a, None, false) {
                    Ok(_) => return Step::Placed,
                    Err(PlaceError::NoPower) => {
                        fm.short = true;
                        return Step::Waits;
                    }
                    Err(PlaceError::NoCrystals) => return Step::Waits,
                    Err(_) => {}
                }
            }
        }
        // Mines and walls, all in one go: they are cheap.
        if fm.walled < level {
            fm.walled = level;
            if level >= 3 && has(fm, MineField) == 0 {
                for (lo, hi) in crate::miners::mine_spots(c, face) {
                    let _ = self.add_job(fm, MineField, lo, hi, 0.0, None, false);
                }
            }
            for (a, b) in crate::miners::walls(c, face, level) {
                let mut all = fm.plan.iter();
                if !all.any(|j| j.kind == Wall && j.a.dist(a) < 1.0 && j.b.dist(b) < 1.0) {
                    let _ = self.add_job(fm, Wall, a, b, 0.0, None, false);
                }
            }
            for j in &mut fm.plan {
                if j.kind == Wall && level >= 4 {
                    j.addon = Addon::Electric;
                }
                if j.kind.weapon().is_some() && level >= 5 {
                    j.level = 3;
                }
            }
            return Step::Placed;
        }
        Step::Nothing
    }

    /// Whether a drill of any side stands on deposit `d`.
    fn mined(&self, d: usize) -> bool {
        let mut all = self.structures.iter().flatten();
        all.any(|s| s.kind.mines().is_some() && s.eco.deposit == Some(d))
    }

    /// Opens up the deposit that is nearest by conveyor: ore, and crystals
    /// while the base has none.
    fn expand(&mut self, fm: &mut Foreman) -> Step {
        let crystals = fm.plan.iter().any(|j| j.kind == StructKind::CrystalDrill);
        let (me, tick) = (self.side, self.tick);
        self.count_power();
        if !self.power.fits(OUTPOST_MW) {
            fm.short = true;
            return Step::Waits;
        }
        fm.shunned.retain(|(_, t)| *t > tick);
        let cores = self.core_spots();
        let free: Vec<usize> = (0..self.deposits.len())
            .filter(|&d| {
                let dep = &self.deposits[d];
                let rival = |k: usize| k != me as usize && cores[k].dist(dep.pos) < RIVAL_CLEAR;
                dep.amount >= DEPOSIT_MIN
                    && (dep.kind == Resource::Ore || !crystals)
                    && !fm.shunned.iter().any(|(s, _)| *s == d)
                    && !(0..cores.len()).any(rival)
                    && !self.mined(d)
                    && !self.enemy_near(dep.pos, NEST_CLEAR)
            })
            .collect();
        if free.is_empty() {
            return Step::Nothing;
        }
        // Ways from everywhere to the nearest place a conveyor can start.
        let t = self.terrain.clone();
        let mut extra: Vec<f32> = (*self.colony_cost).clone();
        for (c, &k) in self.cell_kind.iter().enumerate() {
            if k == StructKind::Wall as u8 {
                extra[c] = 0.0;
            }
        }
        // Straight pieces need room: keep off rock and buildings.
        for c in 0..extra.len() {
            let solid = |c: usize| t.blocked[c] && !t.wet[c] || extra[c] == f32::INFINITY;
            if !solid(c) && t.neighbors4(c).any(solid) {
                extra[c] += CLOSE_COST;
            }
        }
        let mut goals = Vec::new();
        for v in self.own_views() {
            let starts = matches!(v.kind, StructKind::Core | StructKind::Hub);
            if !starts || v.free_ports == 0 || !v.on_net {
                continue;
            }
            for &c in &self.structure(v.id).expect("viewed").cells {
                extra[c] = 0.0;
                goals.push(c);
            }
        }
        let field = FlowField::build_with(&t, &extra, &goals);
        // Crystals count as nearer: everything past walkers needs them.
        let far = |d: usize| {
            let dep = &self.deposits[d];
            let w = if dep.kind == Resource::Crystal {
                0.6
            } else {
                1.0
            };
            field.dist_at(&t, dep.pos) * w
        };
        let best = free
            .into_iter()
            .filter(|&d| far(d) < UNREACHABLE)
            .min_by(|&a, &b| far(a).total_cmp(&far(b)).then(a.cmp(&b)));
        let Some(d) = best else {
            return Step::Nothing;
        };
        // Walk it down, cell by cell.
        let mut way = vec![self.deposits[d].pos];
        for _ in 0..t.n * 4 {
            let p = *way.last().expect("not empty");
            let Some(c) = t.cell_of(p) else { break };
            if field.dist[c] == 0.0 || field.dir[c] == V2::ZERO {
                break;
            }
            way.push(t.cell_center(c) + field.dir[c] * (t.cell * 1.2));
        }
        way.reverse();
        // Hubs may stand on it or a little to either side.
        let wide: Vec<V2> = (0..way.len())
            .flat_map(|i| {
                let next = way[(i + 1).min(way.len() - 1)];
                let side = (next - way[i.min(way.len().saturating_sub(2))])
                    .norm()
                    .perp()
                    * 5.0;
                [way[i], way[i] + side, way[i] - side]
            })
            .collect();
        let step = self.build_outpost(fm, d, &wide);
        if step == Step::Nothing {
            fm.shunned.push((d, tick + minutes(10.0)));
        }
        step
    }

    /// Whether a conveyor fits straight from `a` to `b`, buildings of the
    /// base at either end aside.
    fn belt_fits(&self, a: V2, b: V2) -> bool {
        let side = (b - a).norm().perp();
        [V2::ZERO, side, side * -1.0].iter().all(|&o| {
            wall_cells(&self.terrain, a + o, b + o)
                .into_iter()
                .all(|c| {
                    if c == usize::MAX {
                        return false;
                    }
                    let p = self.terrain.cell_center(c);
                    if p.dist(a) < 7.0 || p.dist(b) < 7.0 {
                        return true;
                    }
                    let k = self.cell_kind[c];
                    (!self.terrain.blocked[c] || self.terrain.wet[c])
                        && (k == NO_STRUCT || k == StructKind::Wall as u8)
                })
        })
    }

    /// The fewest points of `way` to put hubs on so that straight conveyors
    /// run from `start` over them to `end`. `bad`: pieces known not to fit
    /// (`way.len()` stands for `end`).
    fn hub_spots(
        &self,
        way: &[V2],
        start: V2,
        end: V2,
        bad: &[(usize, usize)],
    ) -> Option<Vec<usize>> {
        let n = way.len();
        let hub: Vec<bool> = way
            .iter()
            .map(|&p| self.check_place(StructKind::Hub, p, p).is_ok())
            .collect();
        // Breadth first: `via[i]` is the point before `i`.
        let mut via: Vec<Option<usize>> = vec![None; n + 1];
        let mut row = std::collections::VecDeque::from([0]);
        while let Some(i) = row.pop_front() {
            let p = if i == 0 { start } else { way[i] };
            // The last one first: long pieces are preferred.
            for k in (i + 1..=n).rev() {
                let q = if k == n { end } else { way[k] };
                if via[k].is_some()
                    || k < n && !hub[k]
                    || k == n && i == 0
                    || !(HUB_GAP..=PIECE_MAX).contains(&p.dist(q))
                    || bad.contains(&(i, k))
                    || !self.belt_fits(p, q)
                {
                    continue;
                }
                via[k] = Some(i);
                row.push_back(k);
            }
            if let Some(mut i) = via[n] {
                let mut out = Vec::new();
                while i != 0 {
                    out.push(i);
                    i = via[i].expect("reached");
                }
                out.reverse();
                return Some(out);
            }
        }
        None
    }

    /// Hubs and conveyors along `way`, the drill at its end, guns beside it.
    fn build_outpost(&mut self, fm: &mut Foreman, d: usize, way: &[V2]) -> Step {
        let dep = self.deposits[d].clone();
        let drill = match dep.kind {
            Resource::Ore => StructKind::DrillLarge,
            Resource::Crystal => StructKind::CrystalDrill,
        };
        // The node it starts from.
        let Some(start) = self.node_under(way[0]) else {
            return Step::Nothing;
        };
        let end = dep.pos;
        let level = self.own_level();
        let guns: &[StructKind] = match level {
            0 => &[],
            1 => &[StructKind::MachineGun],
            2 | 3 => &[StructKind::MachineGun, StructKind::Autocannon],
            _ => &[
                StructKind::MachineGun,
                StructKind::Autocannon,
                StructKind::Autocannon,
            ],
        };
        let mw = |k: StructKind| crate::power::load_of(k, 0.0, 1, Addon::None, 0);
        let need = mw(StructKind::Hub) * (way.len() / 45 + 1) as f32
            + mw(drill)
            + guns.iter().map(|k| mw(*k)).sum::<f32>();
        self.count_power();
        if !self.power.fits(need) {
            fm.short = true;
            return Step::Waits;
        }
        // Each piece that turns out not to fit is left out of the next try.
        let before = fm.plan.len();
        let mut bad = Vec::new();
        let (from, yaw) = loop {
            let Some(hubs) = self.hub_spots(way, start, end, &bad) else {
                return Step::Nothing;
            };
            let (mut from, mut prev, mut ok) = (start, 0, true);
            for i in hubs {
                let p = way[i];
                let hub = self.add_job(fm, StructKind::Hub, p, p, 0.0, Some(from), true);
                if hub.is_err() {
                    bad.push((prev, i));
                    ok = false;
                    break;
                }
                (from, prev) = (fm.plan.last().expect("just added").a, i);
            }
            let yaw = (end - from).angle();
            if ok {
                let drill = self.add_job(fm, drill, end, end, yaw, Some(from), true);
                if drill.is_ok() {
                    break (from, yaw);
                }
                bad.push((prev, way.len()));
            }
            for j in fm.plan.split_off(before) {
                if let Some(id) = self.standing(&j).map(|s| s.id) {
                    self.remove_structure(id, false);
                }
            }
            self.sweep_belts();
            if bad.len() > ROUTE_TRIES {
                return Step::Nothing;
            }
        };
        // Guns on the far side of the drill first.
        for &g in guns {
            'spots: for r in [10.0, 13.0, 16.0] {
                for k in 0..10 {
                    let turn = 0.6 * ((k + 1) / 2) as f32 * if k % 2 == 0 { 1.0 } else { -1.0 };
                    let p = end + V2::from_angle(yaw + turn) * r;
                    if p.dist(from) < HUB_GAP
                        || self.check_place(g, p, p).is_err()
                        || !self.belt_fits(from, p)
                        || self.crosses_node(from, p)
                    {
                        continue;
                    }
                    if self
                        .add_job(fm, g, p, p, yaw + turn, Some(from), true)
                        .is_ok()
                    {
                        break 'spots;
                    }
                }
            }
        }
        Step::Placed
    }

    /// Whether a building lies on the line between two others.
    fn crosses_node(&self, a: V2, b: V2) -> bool {
        self.structures.iter().flatten().any(|s| {
            let h = s.kind.footprint() as f32 * crate::terrain::NAV_CELL * 0.5;
            s.pos.dist2(a) > 0.1
                && h > 0.0
                && crate::math::point_segment(s.pos, a, b).0 < h * 1.42 + 0.7
        })
    }

    /// Center of the base's building that covers `p`.
    fn node_under(&self, p: V2) -> Option<V2> {
        let occ = self.occupant[self.terrain.cell_of(p)?];
        let s = self.structure(occ.checked_sub(1)?)?;
        (s.side == self.side).then_some(s.pos)
    }

    // --- Army and raids ---------------------------------------------------

    /// Combat units of the base, strongest first.
    fn own_army(&self) -> Vec<usize> {
        let u = &self.units;
        let mut out: Vec<usize> = (0..u.len())
            .filter(|&i| u.side[i] == self.side && u.kind[i].weapon().is_some())
            .filter(|&i| !is_worker(u.kind[i]))
            .collect();
        let worth = |i: usize| u.kind[i].build_cost().0;
        out.sort_by(|&a, &b| worth(b).total_cmp(&worth(a)).then(u.id[a].cmp(&u.id[b])));
        out
    }

    /// Researches, builds units, and sends new and returning ones to the
    /// base's post.
    fn keep_army(&mut self, fm: &Foreman) {
        let level = self.own_level();
        if self.research.level[Research::Robotics as usize] < robotics(level) {
            self.start_research(Research::Robotics);
        }
        let army = self.own_army();
        let want = raid_size(level) + GUARD;
        let mut all = self.structures.iter().flatten();
        let busy = all.any(|s| {
            let fights = s.eco.queue.iter().any(|k| *k != UnitKind::Bot);
            s.side == self.side && fights
        });
        if army.len() < want && !busy {
            use UnitKind::*;
            let kinds = [
                (HeavyWalker, StructKind::FactoryLarge),
                (Walker, StructKind::FactoryMedium),
                (AntiSwarm, StructKind::Factory),
            ];
            let heavies = army.iter().filter(|&&i| self.units.kind[i] == HeavyWalker);
            let heavies = heavies.count();
            for (kind, plant) in kinds {
                // One heavy for every three others.
                if kind == HeavyWalker && heavies * 4 > army.len() {
                    continue;
                }
                let (ore, crystals, _) = kind.build_cost();
                let Some((id, _)) = self.factory(plant, kind) else {
                    continue;
                };
                if self.research.unlocks(kind) && self.bank.crystals >= crystals {
                    if self.bank.ore >= ore + RESERVE {
                        self.queue_unit(id, kind);
                    }
                    // Saves for this one rather than buy a lesser one.
                    break;
                }
            }
        }
        let away = |id: UnitId| fm.raid.as_ref().is_some_and(|r| r.party.contains(&id));
        for i in army {
            if away(self.units.id[i]) {
                continue;
            }
            let p = self.units.pos[i];
            let home = p.dist(fm.post);
            let near = home < 14.0;
            let order = match self.units.order[i] {
                Order::Hold { .. } if home < 60.0 => continue,
                _ if near => Order::Hold {
                    anchor: p,
                    leash: POST_LEASH,
                },
                Order::Move(t) if t == fm.post => continue,
                _ => Order::Move(fm.post),
            };
            self.units.order[i] = order;
            self.units.waypoints[i].clear();
        }
    }

    /// A combat unit of another side close to `p`.
    fn fighter_near(&self, p: V2) -> bool {
        let u = &self.units;
        let foe =
            |j: usize| j < u.len() && u.side[j] != self.side && u.armed(j) && !is_worker(u.kind[j]);
        self.grid.nearest(p, FIGHT_RANGE, &u.pos, foe).is_some()
    }

    /// The structure of side `k` a party at `p` goes for next.
    fn raid_target(&self, k: u8, p: V2, skip: &[u32]) -> Option<(u32, V2)> {
        let own = || self.structures.iter().flatten().filter(|s| s.side == k);
        let guns: Vec<V2> = own()
            .filter(|s| s.kind.weapon().is_some() && s.eco.built)
            .map(|s| s.pos)
            .collect();
        own()
            .filter(|s| can_be_shot(s) && !skip.contains(&s.id))
            .map(|s| {
                let q = nearest_point(s, p);
                // What few guns cover comes first: outposts before the base.
                let cover = guns.iter().filter(|g| g.dist(q) < GUN_COVER).count();
                // Guns first, walls only when they are in the way.
                let bias = match s.kind {
                    StructKind::Wall => 25.0,
                    k if k.weapon().is_some() => -10.0,
                    _ => 0.0,
                };
                let bias = bias + GUN_DETOUR * cover as f32;
                (q.dist(p) + bias, s.id, q)
            })
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map(|(_, id, q)| (id, q))
    }

    fn order_party(&mut self, party: &[UnitId], order: Order) {
        for id in party {
            if let Some(i) = self.units.index_of(*id) {
                self.units.order[i] = order;
                self.units.waypoints[i].clear();
            }
        }
    }

    fn start_raid(&mut self, fm: &mut Foreman) {
        let size = raid_size(self.own_level());
        let army = self.own_army();
        let ready: Vec<UnitId> = army
            .iter()
            .map(|&i| self.units.id[i])
            .filter(|id| self.unit_ammo(*id) >= 0.5)
            .take(size.min(army.len().saturating_sub(GUARD)))
            .collect();
        if size == 0 || ready.len() < size.div_ceil(2) {
            return;
        }
        // Mostly the nearest base.
        let cores = self.core_spots();
        let mut prey: Vec<u8> = (0..cores.len() as u8)
            .filter(|&k| k != self.side && self.core_of(k).1.is_some())
            .collect();
        let d = |k: u8| cores[k as usize].dist2(self.core_pos);
        prey.sort_by(|&a, &b| d(a).total_cmp(&d(b)));
        let far = hash_unit(self.seed, self.tick, self.side as u64) < FAR_TARGET;
        let Some(&prey) = prey.get(far as usize).or(prey.first()) else {
            return;
        };
        let Some((_, at)) = self.raid_target(prey, self.core_pos, &[]) else {
            return;
        };
        let home = at.dist(self.core_pos);
        let rally = if home < RALLY_GAP + 30.0 {
            fm.post
        } else {
            self.open_point(at + (self.core_pos - at).norm() * RALLY_GAP)
        };
        self.order_party(&ready, Order::Move(rally));
        fm.raid = Some(Raid {
            prey,
            size: ready.len(),
            party: ready,
            rally,
            assault: false,
            wait: self.tick + secs(home / 2.0 + 30.0),
            end: self.tick + secs(home / 2.0 + RAID_MAX_S),
            focus: None,
            stand: None,
            press: 0,
            skip: Vec::new(),
            reported: false,
        });
    }

    fn run_raid(&mut self, fm: &mut Foreman) {
        let t = crate::tuning::get();
        let Some(mut r) = fm.raid.take() else {
            if t.raid_every_minutes > 0.0 && self.tick >= fm.next_raid {
                self.start_raid(fm);
                if fm.raid.is_none() {
                    fm.next_raid = self.tick + minutes(0.5);
                }
            }
            return;
        };
        r.party.retain(|id| self.units.index_of(*id).is_some());
        let n = r.party.len().max(1) as f32;
        let ammo = r.party.iter().map(|id| self.unit_ammo(*id)).sum::<f32>() / n;
        let core = self.core_id.and_then(|id| self.structure(id));
        let home_hurt = core.is_some_and(|c| c.hp < c.max_hp() * 0.5);
        if (r.party.len() as f32) < r.size as f32 * BEATEN
            || ammo < DRY
            || home_hurt
            || self.tick >= r.end
            || self.core_of(r.prey).1.is_none()
        {
            return self.end_raid(fm, r);
        }
        let pos: Vec<V2> = r
            .party
            .iter()
            .filter_map(|id| self.units.index_of(*id))
            .map(|i| self.units.pos[i])
            .collect();
        if r.prey == PLAYER && !r.reported {
            if let Some(&p) = pos.iter().find(|p| self.fog.visible(**p)) {
                r.reported = true;
                let y = self.terrain.height_at(p);
                self.events.push(Event::MinerRaid {
                    at: [p.x, y, p.y],
                    count: r.party.len() as u32,
                });
            }
        }
        if !r.assault {
            let there = pos.iter().filter(|p| p.dist(r.rally) < 15.0).count();
            r.assault = there as f32 >= 0.7 * n || self.tick >= r.wait;
        }
        if r.assault {
            if let Some((id, hp, since)) = r.focus {
                match self.structure(id).filter(|s| s.side == r.prey) {
                    None => r.focus = None,
                    Some(s) if s.hp < hp => r.focus = Some((id, s.hp, self.tick)),
                    Some(_) if self.tick - since > secs(STUCK_S) => {
                        r.skip.push(id);
                        r.focus = None;
                    }
                    Some(_) => {}
                }
            }
            // Units close by come first: an attack order would shoot past
            // them.
            let met = self.tick >= r.press && pos.iter().any(|p| self.fighter_near(*p));
            let stood = r.stand.map_or(0, |t| self.tick - t);
            if met && stood < secs(STAND_MAX_S) {
                if r.stand.is_none() {
                    r.stand = Some(self.tick);
                    for id in &r.party {
                        if let Some(i) = self.units.index_of(*id) {
                            self.units.order[i] = Order::Hold {
                                anchor: self.units.pos[i],
                                leash: POST_LEASH,
                            };
                        }
                    }
                }
                r.focus = None;
                fm.raid = Some(r);
                return;
            }
            if r.stand.take().is_some() && met {
                r.press = self.tick + secs(STAND_MAX_S);
            }
            if r.focus.is_none() {
                let mid = pos.iter().fold(V2::ZERO, |a, p| a + *p) * (1.0 / n);
                let Some((id, q)) = self.raid_target(r.prey, mid, &r.skip) else {
                    return self.end_raid(fm, r);
                };
                let at = self.open_point(q + (mid - q).norm() * 12.0);
                self.order_party(&r.party, Order::Attack { id, at });
                let hp = self.structure(id).map_or(0.0, |s| s.hp);
                r.focus = Some((id, hp, self.tick));
            }
        }
        fm.raid = Some(r);
    }

    fn end_raid(&mut self, fm: &mut Foreman, r: Raid) {
        self.order_party(&r.party, Order::Move(fm.post));
        let late = 0.8 + 0.4 * hash_unit(self.seed, self.tick, 7 + self.side as u64);
        let every = crate::tuning::get().raid_every_minutes;
        fm.next_raid = self.tick + minutes(every * late);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::tick::step;

    fn landed(seed: u64, size: &str, miners: u32, level: u8) -> World {
        let m = crate::mission::parse(&format!(
            "[mission]\nseed = {seed}\nsize = \"{size}\"\naliens = \"hive\"\nminers = {miners}\nminer_level = {level}\n"
        ))
        .unwrap();
        let mut w = World::from_mission(&m);
        w.land(0);
        w.apply(&Command::SetSpawning(false));
        w
    }

    fn run(w: &mut World, secs: f32, mut until: impl FnMut(&World) -> bool) -> bool {
        for _ in 0..(secs * TICK_HZ as f32) as usize {
            step(w);
            if until(w) {
                return true;
            }
        }
        false
    }

    /// Leaves one thing to do, now: `next_expand`, `next_level` or
    /// `next_raid`, as picked.
    fn only(w: &mut World, pick: impl Fn(&mut Foreman) -> Option<&mut u64>) {
        for b in &mut w.bases {
            let f = &mut b.foreman;
            (f.next_expand, f.next_level, f.next_raid) = (u64::MAX, u64::MAX, u64::MAX);
            if let Some(t) = pick(f) {
                *t = 0;
            }
        }
    }

    fn find(w: &World, kind: StructKind) -> Vec<u32> {
        let all = w.structures.iter().flatten();
        all.filter(|s| s.side == 1 && s.kind == kind)
            .map(|s| s.id)
            .collect()
    }

    /// More combat units for side 1, at its base.
    fn arm(w: &mut World, n: u32) {
        let from = w.units.len();
        w.spawn_group(UnitKind::Walker, w.bases[0].foreman.post, n, 6.0);
        w.units.side[from..].fill(1);
    }

    #[test]
    fn what_is_destroyed_is_built_again_and_joined() {
        let mut w = landed(7, "small", 1, 1);
        only(&mut w, |_| None);
        w.bases[0].bank.ore = 5000.0;
        run(&mut w, 3.0, |_| false);
        let guns = find(&w, StructKind::MachineGun).len();
        let mut hit = vec![find(&w, StructKind::MachineGun)[0]];
        hit.extend(find(&w, StructKind::MunitionsPlant));
        hit.extend(find(&w, StructKind::DrillLarge));
        for &id in &hit {
            w.structures[id as usize].as_mut().unwrap().hp = 0.0;
        }
        run(&mut w, 2.0, |_| false);
        assert!(hit.iter().all(|&id| w.structure(id).is_none()));
        let whole = |w: &World| {
            w.bases[0].foreman.plan.iter().all(|j| {
                let mut all = w.structures.iter().flatten();
                let s = all.find(|s| s.side == 1 && j.is(s));
                s.is_some_and(|s| s.eco.built && (j.feed.is_none() || w.on_net(s.id)))
            })
        };
        assert!(run(&mut w, 240.0, whole), "{:?}", w.bases[0].foreman.plan);
        assert_eq!(find(&w, StructKind::MachineGun).len(), guns);
        // The ore flows again.
        let drill = w.structure(find(&w, StructKind::DrillLarge)[0]).unwrap();
        let d = drill.eco.deposit.unwrap();
        let (left, ore) = (w.deposits[d].amount, w.bases[0].prod.total[0]);
        run(&mut w, 30.0, |_| false);
        assert!(w.deposits[d].amount < left && w.bases[0].prod.total[0] > ore);
    }

    #[test]
    fn dead_workers_are_replaced_by_bots() {
        let mut w = landed(7, "small", 1, 2);
        only(&mut w, |_| None);
        for i in 0..w.units.len() {
            if w.units.side[i] == 1 && w.units.kind[i] == UnitKind::Crew {
                w.units.hp[i] = 0.0;
            }
        }
        let bots = |w: &World| {
            let u = &w.units;
            let bots = (0..u.len()).filter(|&i| u.side[i] == 1 && u.kind[i] == UnitKind::Bot);
            bots.count() == 3
        };
        assert!(run(&mut w, 90.0, bots));
        assert!(!run(&mut w, 30.0, |w| !bots(w)), "more than it lost");
    }

    #[test]
    fn a_base_mines_the_shared_deposits() {
        for (seed, level) in [(7, 0), (1, 1), (3, 3), (6, 4)] {
            let mut w = landed(seed, "small", 1, level);
            only(&mut w, |f| Some(&mut f.next_expand));
            let home = w.bases[0].landed.map(|s| w.map.sites[s].deposit);
            let full = w.deposits.clone();
            let ships = |w: &World| {
                let all = w.structures.iter().flatten();
                let mut drills = all.filter(|s| s.side == 1 && s.kind.mines().is_some());
                drills.any(|s| {
                    let d = s.eco.deposit.unwrap();
                    // More than fits into the drill and its conveyors.
                    Some(d) != home && w.deposits[d].amount < full[d].amount - 150.0
                })
            };
            let mut done = false;
            for _ in 0..30 {
                w.bases[0].bank.ore = 3000.0;
                done = run(&mut w, 20.0, ships);
                if done {
                    break;
                }
            }
            assert!(done, "seed {seed} level {level}");
            // Never on a deposit the player mines.
            let taken = |k: u8| -> Vec<Option<usize>> {
                let all = w.structures.iter().flatten();
                all.filter(|s| s.side == k && s.kind.mines().is_some())
                    .map(|s| s.eco.deposit)
                    .collect()
            };
            assert!(taken(0).iter().all(|d| !taken(1).contains(d)));
        }
    }

    #[test]
    fn a_base_grows_to_the_next_level() {
        for level in 0..LEVEL_MAX {
            let mut w = landed(7, "small", 1, level);
            only(&mut w, |f| Some(&mut f.next_level));
            let mut up = false;
            for _ in 0..60 {
                (w.bases[0].bank.ore, w.bases[0].bank.crystals) = (5000.0, 1000.0);
                up = run(&mut w, 20.0, |w| w.bases[0].level > level);
                if up {
                    break;
                }
            }
            let stuck = || w.structures.iter().flatten().filter(|s| !s.eco.built);
            assert!(
                up,
                "level {level}: {:?}",
                stuck().map(|s| (s.kind, s.pos)).collect::<Vec<_>>()
            );
            let mut want = std::collections::BTreeMap::new();
            for (k, n, ..) in crate::miners::guns(level + 1) {
                want.entry(k as u8).or_insert((k, 0)).1 += n;
            }
            for (k, n) in want.into_values() {
                let have = find(&w, k).len();
                // A spot or two may be taken by rock or another building.
                assert!(have + 1 >= n, "level {level}: {have} of {n} {k:?}");
            }
        }
    }

    #[test]
    fn units_get_out_of_a_walled_base() {
        for seed in [1, 2, 3, 7] {
            for level in 1..=LEVEL_MAX {
                let w = landed(seed, "small", 1, level);
                let goal = w.terrain.cell_of(w.open_point(w.core_pos)).unwrap();
                let way = FlowField::build_with(&w.terrain, &w.colony_cost, &[goal]);
                for i in 0..w.units.len() {
                    let d = way.dist_at(&w.terrain, w.units.pos[i]);
                    assert!(
                        w.units.side[i] != 1 || d < UNREACHABLE,
                        "seed {seed} level {level}: {:?} shut in",
                        w.units.kind[i]
                    );
                }
            }
        }
    }

    #[test]
    fn a_party_raids_the_player_and_returns() {
        let mut w = landed(6, "small", 1, 4);
        only(&mut w, |f| Some(&mut f.next_raid));
        // The player's walkers are elsewhere.
        for i in 0..w.units.len() {
            if w.units.side[i] == PLAYER && w.units.kind[i] == UnitKind::Walker {
                w.units.hp[i] = 0.0;
            }
        }
        arm(&mut w, 8);
        let mut seen = 0;
        let back = |w: &World| {
            for e in &w.events {
                if let Event::MinerRaid { count, .. } = e {
                    assert!(*count as usize <= raid_size(4));
                    seen += 1;
                }
            }
            w.tick > 100 && w.bases[0].foreman.raid.is_none()
        };
        run(&mut w, 2.5, |_| false);
        let party = w.bases[0].foreman.raid.as_ref().unwrap().party.clone();
        assert!(party.len() >= 3);
        assert!(run(&mut w, 900.0, back));
        assert_eq!(seen, 1);
        assert!(w.structures_lost > 0);
        let next = w.bases[0].foreman.next_raid;
        let every = minutes(RAID_EVERY_MINUTES) as f32;
        assert!((next - w.tick) as f32 >= every * 0.75 && (next - w.tick) as f32 <= every * 1.25);
        // Whoever is left stands by at the base.
        run(&mut w, 200.0, |_| false);
        for id in party {
            if let Some(i) = w.units.index_of(id) {
                let home = w.units.pos[i].dist(w.bases[0].core_pos);
                assert!(home < 60.0, "{home}");
            }
        }
    }

    #[test]
    fn parties_go_for_every_other_base() {
        let mut w = landed(21, "medium", 2, 3);
        arm(&mut w, 8);
        let mut prey = std::collections::BTreeSet::new();
        for t in 1..40 {
            w.tick = t;
            let mut fm = w.bases[0].foreman.clone();
            w.with_side(1, |w| w.start_raid(&mut fm));
            prey.extend(fm.raid.map(|r| r.prey));
        }
        assert_eq!(prey.into_iter().collect::<Vec<_>>(), [0, 2]);
    }
}
