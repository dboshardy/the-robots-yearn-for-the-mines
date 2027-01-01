//! Upgrades on single structures, colony research, and wall add-ons.
//!
//! Increases are fractions of the base stat that add up per level: +15% at
//! level 1, +40% at level 2, +65% at level 3 ([`BONUS`]). A turret upgrade
//! raises damage, health and armor, plus rate of fire (machine gun) or
//! range (autocannon, mortar). Research raises a stat for every structure
//! of its kind. The two add together.
//!
//! An upgrade is ordered on a built structure: its crystals are paid at
//! once, a worker carries the kit to it, and it draws its ore from the same
//! source as construction while it keeps working. Research runs at the
//! Core, one topic at a time, paid up front: turret topics in crystals, wall
//! and conveyor topics in ore, combat robotics in both.

use crate::economy::{Source, Status, ITEM_GAP};
use crate::kinds::{Team, UnitKind};
use crate::math::V2;
use crate::structures::{StructKind, Structure};
use crate::units::UnitId;
use crate::weapons::WeaponKind;
use crate::world::{Event, World};
use crate::TICK_DT;

/// Total increase at each level, 0 to 3.
pub const BONUS: [f32; 4] = [0.0, 0.15, 0.40, 0.65];

pub fn bonus(level: u8) -> f32 {
    BONUS[(level as usize).min(3)]
}

/// Colony research topics.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Research {
    /// Range of every turret.
    Range = 0,
    /// Damage of every turret.
    Damage = 1,
    /// Health and armor of every turret.
    Armor = 2,
    /// Health and armor of every wall.
    WallDurability = 3,
    /// Speed of every conveyor.
    BeltSpeed = 4,
    /// Health of every conveyor.
    BeltDurability = 5,
    /// Unlocks combat units at the factories, one tier per level (see
    /// [`robotics_level`]). Workers never need it.
    Robotics = 6,
}

/// Combat robotics level a factory needs before it builds `kind`; 0 for
/// units that need no research (builder bots).
pub fn robotics_level(kind: UnitKind) -> u8 {
    match kind {
        UnitKind::Scout | UnitKind::AntiSwarm => 1,
        UnitKind::Walker => 2,
        UnitKind::HeavyWalker => 3,
        _ => 0,
    }
}

/// Ore, crystals and seconds of each level of one topic.
pub type LevelCosts = [(f32, f32, f32); 3];

/// Turret topics are paid in crystals, wall and conveyor topics in ore,
/// combat robotics in both.
const TURRET_COST: LevelCosts = [(0.0, 150.0, 30.0), (0.0, 300.0, 60.0), (0.0, 500.0, 90.0)];
const WORKS_COST: LevelCosts = [(300.0, 0.0, 30.0), (600.0, 0.0, 60.0), (1000.0, 0.0, 90.0)];
const ROBOTICS_COST: LevelCosts = [
    (600.0, 250.0, 120.0),
    (900.0, 250.0, 120.0),
    (1200.0, 400.0, 150.0),
];
/// Costs per topic, by `Research`. The tuning file overrides these
/// (`[research.<key>_<level>]`).
pub const RESEARCH_COST: [LevelCosts; Research::COUNT] = [
    TURRET_COST,
    TURRET_COST,
    TURRET_COST,
    WORKS_COST,
    WORKS_COST,
    WORKS_COST,
    ROBOTICS_COST,
];

impl Research {
    pub const COUNT: usize = 7;
    pub const ALL: [Research; Research::COUNT] = [
        Research::Range,
        Research::Damage,
        Research::Armor,
        Research::WallDurability,
        Research::BeltSpeed,
        Research::BeltDurability,
        Research::Robotics,
    ];

    pub fn from_u8(v: u8) -> Option<Research> {
        Self::ALL.get(v as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Research::Range => "turret range",
            Research::Damage => "turret damage",
            Research::Armor => "turret health and armor",
            Research::WallDurability => "wall durability",
            Research::BeltSpeed => "conveyor speed",
            Research::BeltDurability => "conveyor durability",
            Research::Robotics => "combat robotics",
        }
    }

    /// Name in the tuning file.
    pub fn key(self) -> &'static str {
        match self {
            Research::Range => "turret_range",
            Research::Damage => "turret_damage",
            Research::Armor => "turret_armor",
            Research::WallDurability => "wall_durability",
            Research::BeltSpeed => "conveyor_speed",
            Research::BeltDurability => "conveyor_durability",
            Research::Robotics => "robotics",
        }
    }

    /// Ore, crystals and seconds for a level (1 to 3).
    pub fn cost(self, level: u8) -> (f32, f32, f32) {
        crate::tuning::get().research_cost[self as usize][(level.clamp(1, 3) - 1) as usize]
    }
}

#[derive(Clone, Debug, Default)]
pub struct ResearchState {
    pub level: [u8; Research::COUNT],
    /// Topic being researched and seconds left.
    pub active: Option<(Research, f32)>,
}

impl ResearchState {
    pub fn bonus(&self, r: Research) -> f32 {
        bonus(self.level[r as usize])
    }

    /// Whether combat robotics has reached the level `kind` needs.
    pub fn unlocks(&self, kind: UnitKind) -> bool {
        self.level[Research::Robotics as usize] >= robotics_level(kind)
    }
}

/// Wall add-ons, one per segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
#[repr(u8)]
pub enum Addon {
    #[default]
    None = 0,
    /// Wire strip outside the wall: slows and cuts what crosses it.
    Concertina = 1,
    /// Tank traps and stakes outside the wall: slow, and the Hive paths
    /// around them where it can.
    Obstacles = 2,
    /// Directional mines facing outward; one shot each.
    Claymore = 3,
    /// Pop-up mines bursting around themselves; one shot each.
    Betty = 4,
    /// Shocks drones that strike the wall.
    Electric = 5,
}

impl Addon {
    pub const ALL: [Addon; 6] = [
        Addon::None,
        Addon::Concertina,
        Addon::Obstacles,
        Addon::Claymore,
        Addon::Betty,
        Addon::Electric,
    ];

    pub fn from_u8(v: u8) -> Option<Addon> {
        Self::ALL.get(v as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Addon::None => "none",
            Addon::Concertina => "concertina wire",
            Addon::Obstacles => "obstacles",
            Addon::Claymore => "claymore traps",
            Addon::Betty => "bouncing betty traps",
            Addon::Electric => "electrified wall",
        }
    }

    /// Ore per meter of wall, and crystals per segment.
    pub fn cost(self) -> (f32, f32) {
        match self {
            Addon::None => (0.0, 0.0),
            Addon::Concertina => (2.0, 0.0),
            Addon::Obstacles => (3.0, 0.0),
            Addon::Claymore => (8.0, 0.0),
            Addon::Betty => (6.0, 0.0),
            Addon::Electric => (4.0, 30.0),
        }
    }

    /// Meters of wall per mine.
    fn spacing(self) -> f32 {
        match self {
            Addon::Claymore => 6.0,
            Addon::Betty => 5.0,
            _ => 0.0,
        }
    }
}

/// Wire and obstacle strips start this far outside the wall, meters.
pub const STRIP_OFFSET: f32 = 3.0;
/// Speed factor on wire and on obstacles.
pub const WIRE_SLOW: f32 = 0.5;
pub const OBSTACLE_SLOW: f32 = 0.35;
/// Extra Hive path cost per obstacle cell.
pub const OBSTACLE_COST: f32 = 12.0;
/// `World::slow` code of a trench cell (1 wire, 2 obstacles).
pub const TRENCH_CODE: u8 = 3;
/// Mines go off when a Hive unit comes this close (claymore, betty).
const CLAYMORE_TRIGGER: f32 = 8.0;
const BETTY_TRIGGER: f32 = 3.5;
/// A buried mine goes off when a Hive unit is this close.
pub const MINE_TRIGGER: f32 = 2.0;
/// Half angle of a claymore's blast cone.
const CLAYMORE_HALF: f32 = 0.7;
/// Rearming a mine costs this much ore, standing in for its ammunition.
pub const REARM_ORE: f32 = 5.0;
/// Ore to fit an autocannon's second barrel.
pub const DOUBLE_ORE: f32 = 180.0;
/// What an ordered upgrade does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UpKind {
    /// Turret level, wall durability, hub level, or conveyor lines.
    Level,
    /// Conveyor speed.
    Speed,
    /// Fit a wall add-on (replacing any other).
    Addon(Addon),
    /// Replace the structure with its next tier in place (see `tier_up`).
    Tier,
}

/// The next tier a structure becomes with `UpKind::Tier`, built in place:
/// same footprint, keeps its level, orders and ammunition.
pub fn tier_up(kind: StructKind) -> Option<StructKind> {
    match kind {
        StructKind::MachineGun => Some(StructKind::Gatling),
        _ => None,
    }
}

/// An upgrade in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct UpgradeJob {
    pub what: UpKind,
    pub cost: f32,
    pub paid: f32,
    pub crystals: f32,
    /// A worker brought the kit.
    pub kit: bool,
}

/// Stat multipliers a structure has from upgrades and research.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mods {
    pub damage: f32,
    pub range: f32,
    pub rate: f32,
    pub hp: f32,
    /// Damage taken is divided by this.
    pub armor: f32,
}

impl Default for Mods {
    fn default() -> Mods {
        Mods {
            damage: 1.0,
            range: 1.0,
            rate: 1.0,
            hp: 1.0,
            armor: 1.0,
        }
    }
}

/// Highest level of each upgrade.
pub fn max_level(kind: StructKind, what: UpKind) -> u8 {
    match (kind, what) {
        (k, UpKind::Level) if k.weapon().is_some() => 3,
        // Speed on an autocannon fits the second barrel (double autocannon).
        (StructKind::Autocannon, UpKind::Speed) => 1,
        (StructKind::Wall, UpKind::Level) => 3,
        (StructKind::Hub, UpKind::Level) => 2,
        (StructKind::Conveyor, UpKind::Level | UpKind::Speed) => 3,
        (k, UpKind::Tier) if tier_up(k).is_some() => 1,
        _ => 0,
    }
}

/// Ore and crystals for the next level of an upgrade on `s`, or `None` if
/// it cannot be upgraded that way.
pub fn upgrade_cost(s: &Structure, what: UpKind) -> Option<(f32, f32)> {
    upgrade_cost_for(s.kind, s.a.dist(s.b), s.level, s.speed_level, s.addon, what)
}

/// [`upgrade_cost`] from a structure's parts.
pub fn upgrade_cost_for(
    kind: StructKind,
    len: f32,
    level: u8,
    speed_level: u8,
    addon: Addon,
    what: UpKind,
) -> Option<(f32, f32)> {
    match what {
        UpKind::Tier => {
            let next = tier_up(kind)?;
            // The difference in price, and never free.
            Some(((next.ore_cost() - kind.ore_cost()).max(60.0), 0.0))
        }
        UpKind::Addon(a) => {
            if kind != StructKind::Wall || a == addon || a == Addon::None {
                return None;
            }
            let (per_m, cr) = a.cost();
            Some(((per_m * len).ceil(), cr))
        }
        UpKind::Level | UpKind::Speed => {
            let cur = if what == UpKind::Speed {
                speed_level
            } else {
                level
            };
            if cur >= max_level(kind, what) {
                return None;
            }
            let n = (cur + 1) as f32;
            Some(match (kind, what) {
                (StructKind::Autocannon, UpKind::Speed) => (DOUBLE_ORE, 0.0),
                (k, _) if k.weapon().is_some() => (k.ore_cost() * 0.5 * n, 30.0 * n),
                (StructKind::Wall, _) => ((len * 2.0 * n).ceil(), 0.0),
                (StructKind::Hub, _) => (100.0 * n, if n >= 2.0 { 40.0 } else { 0.0 }),
                (StructKind::Conveyor, UpKind::Level) => ((len * n).ceil(), 0.0),
                (StructKind::Conveyor, _) => ((len * n).ceil(), 10.0 * n),
                _ => return None,
            })
        }
    }
}

/// Conveyors a hub takes at a level.
pub fn hub_ports(level: u8) -> usize {
    match level {
        0 => 6,
        1 => 10,
        _ => 16,
    }
}

/// Outward direction of a wall: the side away from the Core.
pub fn wall_out(s: &Structure, core: V2) -> V2 {
    let n = (s.b - s.a).norm().perp();
    if (s.pos - core).dot(n) >= 0.0 {
        n
    } else {
        -n
    }
}

/// Mine positions along a wall with a mine add-on.
pub fn mine_spots(s: &Structure, core: V2) -> Vec<V2> {
    let sp = s.addon.spacing();
    if sp <= 0.0 {
        return Vec::new();
    }
    let len = s.a.dist(s.b);
    let n = ((len / sp).floor() as usize).max(1);
    let out = wall_out(s, core);
    (0..n)
        .map(|k| s.a.lerp(s.b, (k as f32 + 0.5) / n as f32) + out * 1.5)
        .collect()
}

impl World {
    /// Starts research on a topic at the Core.
    pub fn start_research(&mut self, r: Research) {
        if self.core_id.is_none() || self.research.active.is_some() {
            return;
        }
        let level = self.research.level[r as usize];
        if level >= 3 {
            return;
        }
        let (ore, cr, secs) = r.cost(level + 1);
        if (self.bank.crystals < cr || self.bank.ore < ore) && !self.debug {
            return;
        }
        if !self.debug {
            self.bank.ore -= ore;
            self.bank.crystals -= cr;
        }
        let secs = if self.debug { 0.0 } else { secs };
        self.research.active = Some((r, secs));
    }

    /// Stops research and refunds it.
    pub fn cancel_research(&mut self) {
        if let Some((r, _)) = self.research.active.take() {
            let level = self.research.level[r as usize];
            let (ore, cr, _) = r.cost(level + 1);
            self.bank.ore += ore;
            self.bank.crystals += cr;
        }
    }

    /// Orders an upgrade on a built structure. Crystals are paid now.
    pub fn order_upgrade(&mut self, id: u32, what: UpKind) {
        let debug = self.debug;
        let crystals = self.bank.crystals;
        let Some(Some(s)) = self.structures.get(id as usize) else {
            return;
        };
        if !s.eco.built || s.upgrade.is_some() {
            return;
        }
        let Some((ore, cr)) = upgrade_cost(s, what) else {
            return;
        };
        if cr > crystals && !debug {
            return;
        }
        let mw = crate::power::upgrade_load(s, what);
        // Conveyors also run without power, so a line is never refused.
        if !self.free_power() && s.kind != StructKind::Conveyor {
            self.count_power();
            if !self.power.fits(mw) {
                return;
            }
        }
        if !debug {
            self.bank.crystals -= cr;
        }
        let s = self.structures[id as usize].as_mut().expect("checked");
        s.upgrade = Some(UpgradeJob {
            what,
            cost: ore,
            paid: 0.0,
            crystals: cr,
            kit: debug,
        });
    }

    /// Cancels an upgrade in progress; refunds its crystals and the ore
    /// paid so far to the Core's store.
    pub fn cancel_upgrade(&mut self, id: u32) {
        if let Some(Some(s)) = self.structures.get_mut(id as usize) {
            if let Some(u) = s.upgrade.take() {
                self.bank.crystals += u.crystals;
                self.bank.ore += u.paid;
            }
        }
    }

    /// Progress on upgrades with their kit in place, and on research.
    pub(crate) fn upgrade_step(&mut self) {
        let debug = self.debug;
        if let Some((r, left)) = self.research.active {
            let left = left - TICK_DT;
            if left <= 0.0 {
                self.research.level[r as usize] += 1;
                self.research.active = None;
                self.mods_dirty = true;
            } else {
                self.research.active = Some((r, left));
            }
        }
        for id in 0..self.structures.len() as u32 {
            let Some(s) = self.structure(id) else {
                continue;
            };
            let Some(u) = s.upgrade else { continue };
            if s.side != self.side || !u.kit {
                continue;
            }
            let (kind, pos) = (s.kind, s.pos);
            let src = self.source_for(kind, pos);
            let Some(src) = src else {
                self.structures[id as usize]
                    .as_mut()
                    .expect("listed")
                    .eco
                    .status = Status::OutOfReach;
                continue;
            };
            let left = (u.cost - u.paid).max(0.0);
            let spend = if debug {
                left
            } else {
                (crate::economy::BUILD_RATE * TICK_DT)
                    .min(left)
                    .min(self.source_ore(src))
            };
            if !debug {
                self.spend(src, spend);
            }
            let s = self.structures[id as usize].as_mut().expect("listed");
            let mut job = u;
            job.paid += spend;
            let mut retiered = None;
            if job.paid >= job.cost - 1e-3 {
                s.upgrade = None;
                match job.what {
                    UpKind::Level => s.level += 1,
                    UpKind::Speed => s.speed_level += 1,
                    UpKind::Addon(a) => {
                        s.addon = a;
                        s.mines = vec![true; mine_spots(s, self.core_pos).len()];
                        self.traps_dirty = true;
                    }
                    UpKind::Tier => {
                        if let Some(next) = tier_up(s.kind) {
                            let frac = s.hp / s.max_hp();
                            s.kind = next;
                            s.hp = frac * s.max_hp();
                            retiered = Some((s.cells.clone(), next));
                        }
                    }
                }
                if let Some((cells, next)) = retiered.take() {
                    self.set_cells(&cells, id + 1, next as u8, next.breach_cost());
                    self.fields_dirty = true;
                }
                self.mods_dirty = true;
                self.links_dirty = true;
            } else {
                s.upgrade = Some(job);
            }
        }
    }

    /// Recomputes every structure's stat multipliers, belt speed and lines,
    /// keeping each one's HP fraction. The side being stepped only.
    pub fn refresh_mods(&mut self) {
        let res = self.research.clone();
        let powered = self.power.share(crate::power::Tier::Conveyor);
        let (fast, tight) = {
            let t = crate::tuning::get();
            (
                1.0 + (t.belt_powered_speed - 1.0) * powered,
                1.0 + (t.belt_powered_gap - 1.0) * powered,
            )
        };
        for s in self.structures.iter_mut().flatten() {
            if s.side != self.side {
                continue;
            }
            let frac = s.hp / s.max_hp();
            let up = bonus(s.level);
            let mut m = Mods::default();
            match s.kind {
                k if k.weapon().is_some() => {
                    m.damage = 1.0 + up + res.bonus(Research::Damage);
                    m.hp = 1.0 + up + res.bonus(Research::Armor);
                    m.armor = 1.0 + 0.5 * (up + res.bonus(Research::Armor));
                    m.range = 1.0 + res.bonus(Research::Range);
                    // Machine guns fire faster; the energy weapons, which use
                    // no ammunition, recharge faster (a shorter cooldown).
                    if matches!(
                        k,
                        StructKind::MachineGun
                            | StructKind::Gatling
                            | StructKind::Lancer
                            | StructKind::ArcProjector
                    ) {
                        m.rate = 1.0 + up;
                    } else {
                        m.range += up;
                    }
                    // The second barrel doubles an autocannon's rate.
                    if k == StructKind::Autocannon && s.speed_level >= 1 {
                        m.rate *= 2.0;
                    }
                }
                StructKind::Wall => {
                    let b = up + res.bonus(Research::WallDurability);
                    m.hp = 1.0 + b;
                    m.armor = 1.0 + 0.5 * b;
                }
                StructKind::Conveyor => {
                    m.hp = 1.0 + res.bonus(Research::BeltDurability);
                    let speed = 1.0 + bonus(s.speed_level) + res.bonus(Research::BeltSpeed);
                    if let Some(b) = s.eco.belt.as_mut() {
                        b.speed = crate::economy::BELT_SPEED * speed * fast;
                        b.gap = ITEM_GAP * tight / (1 + s.level) as f32;
                    }
                }
                _ => {}
            }
            s.mods = m;
            if s.eco.built {
                s.hp = (frac * s.max_hp()).min(s.max_hp());
            }
        }
    }

    /// Rebuilds the wire and obstacle cells in front of walls, and the
    /// Hive path cost of obstacles.
    pub fn rebuild_traps(&mut self) {
        self.traps_dirty = false;
        let n = self.terrain.n * self.terrain.n;
        let mut slow = vec![0u8; n];
        let cores = self.core_spots();
        for s in self.structures.iter().flatten() {
            if s.kind != StructKind::Wall || !s.eco.built {
                continue;
            }
            let code = match s.addon {
                Addon::Concertina => 1,
                Addon::Obstacles => 2,
                _ => continue,
            };
            let out = wall_out(s, cores[s.side as usize]);
            for off in [STRIP_OFFSET, STRIP_OFFSET + 1.5] {
                let a = s.a + out * off;
                let b = s.b + out * off;
                for c in crate::structures::wall_cells(&self.terrain, a, b) {
                    if c < n
                        && !self.terrain.blocked[c]
                        && self.occupant[c] == 0
                        && self.cell_kind[c] == crate::world::NO_STRUCT
                    {
                        slow[c] = code;
                    }
                }
            }
        }
        // Built trenches.
        for s in self.structures.iter().flatten() {
            if s.kind == StructKind::Trench && s.eco.built {
                for &c in &s.cells {
                    slow[c] = TRENCH_CODE;
                }
            }
        }
        // Obstacles change the Hive's paths.
        let had = self.slow.contains(&2);
        let has = slow.contains(&2);
        for (c, &v) in slow.iter().enumerate() {
            let was = self.slow.get(c).copied().unwrap_or(0) == 2;
            let is = v == 2;
            if was != is {
                self.hive_cost[c] += if is { OBSTACLE_COST } else { -OBSTACLE_COST };
            }
        }
        self.any_wire = slow.contains(&1);
        self.slow = std::sync::Arc::new(slow);
        if had || has {
            self.fields_dirty = true;
        }
    }

    /// Damage factor for a Colony unit at `p`: less in a built trench.
    pub fn cover_at(&self, p: V2) -> f32 {
        match self.terrain.cell_of(p) {
            Some(c) if self.slow.get(c) == Some(&TRENCH_CODE) => crate::structures::TRENCH_COVER,
            _ => 1.0,
        }
    }

    /// Mines go off, wire cuts what crosses it. Serial, after combat.
    pub(crate) fn traps_step(&mut self) {
        // Wire: damage per second to Hive units on wire cells.
        if self.any_wire {
            let dmg = WeaponKind::Wire.stats().damage * TICK_DT;
            let u = &mut self.units;
            for i in 0..u.len() {
                if u.team[i] != Team::Hive {
                    continue;
                }
                if let Some(c) = self.terrain.cell_of(u.pos[i]) {
                    if self.slow[c] == 1 {
                        u.hurt(i, dmg, WeaponKind::Wire);
                    }
                }
            }
        }
        if !self.tick.is_multiple_of(4) {
            return;
        }
        let cores = self.core_spots();
        let shares = self.defense_shares();
        let mut blasts: Vec<(WeaponKind, V2, V2, usize, u8)> = Vec::new();
        let tick = self.tick;
        for s in self.structures.iter_mut().flatten() {
            let field = s.kind.is_field();
            if !(field || matches!(s.addon, Addon::Claymore | Addon::Betty)) || !s.eco.built {
                continue;
            }
            if !s.mines.contains(&true) {
                continue;
            }
            let (side, core) = (s.side, cores[s.side as usize]);
            let powered = shares[s.side as usize];
            // Energy mines need power to go off.
            let energy = matches!(s.kind, StructKind::LaserField | StructKind::ArcField);
            if energy && powered < crate::power::MIN_SHARE {
                continue;
            }
            let (spots, out) = if field {
                (
                    crate::structures::field_mines(s.a, s.b, s.spacing),
                    V2::new(1.0, 0.0),
                )
            } else {
                (mine_spots(s, core), wall_out(s, core))
            };
            let (w, r) = if let Some(fw) = s.kind.field_weapon() {
                (fw, MINE_TRIGGER)
            } else if s.addon == Addon::Claymore {
                (WeaponKind::Claymore, CLAYMORE_TRIGGER)
            } else {
                (WeaponKind::Betty, BETTY_TRIGGER)
            };
            for (k, p) in spots.iter().enumerate() {
                if !s.mines.get(k).copied().unwrap_or(false) {
                    continue;
                }
                let u = &self.units;
                let near = self.grid.nearest(*p, r, &u.pos, |j| {
                    j < u.len()
                        && u.side[j] != side
                        && (w != WeaponKind::Claymore || (u.pos[j] - *p).dot(out) > 0.0)
                });
                if let Some(j) = near {
                    s.mines[k] = false;
                    s.eco.last_hit = tick;
                    blasts.push((w, *p, out, j, side));
                }
            }
        }
        for (w, p, out, first, side) in blasts {
            self.units.striker = side;
            let noticed = self.noticed(side, p);
            let powered = shares[side as usize];
            let ws = w.stats();
            let damage = match w {
                WeaponKind::LaserMine | WeaponKind::ArcMine => ws.damage * powered,
                _ => ws.damage,
            };
            // A laser mine's beam hits the one that set it off.
            if ws.splash <= 0.0 && w != WeaponKind::Claymore {
                let u = &mut self.units;
                if first < u.len() {
                    u.hurt(first, damage, w);
                    let y = self.terrain.height_at(p);
                    if noticed {
                        self.events.push(Event::Impact {
                            weapon: w,
                            at: [p.x, y + 0.8, p.y],
                        });
                    }
                }
                continue;
            }
            let reach = if w == WeaponKind::Claymore {
                ws.range
            } else {
                ws.splash
            };
            let u = &mut self.units;
            let mut hit = Vec::new();
            self.grid.for_each_near(p, reach + 1.0, |j| {
                let j = j as usize;
                if j >= u.len() || u.side[j] == side {
                    return;
                }
                let d = u.pos[j] - p;
                if d.len() > reach {
                    return;
                }
                if w == WeaponKind::Claymore
                    && crate::math::angle_diff(d.angle(), out.angle()).abs() > CLAYMORE_HALF
                {
                    return;
                }
                hit.push(j);
            });
            for j in hit {
                u.hurt(j, damage, w);
            }
            if !noticed {
                continue;
            }
            let at = if w == WeaponKind::Claymore {
                p + out * 4.0
            } else {
                p
            };
            let y = self.terrain.height_at(at);
            self.events.push(Event::Impact {
                weapon: w,
                at: [at.x, y + 0.8, at.y],
            });
        }
        self.units.striker = crate::miners::PLAYER;
    }

    /// Units that carry ammunition refill from depots in reach, or from a
    /// gun close by. Serial, every half second.
    pub(crate) fn refill_units(&mut self) {
        if self.infinite_ammo {
            for i in 0..self.units.len() {
                if let Some(m) = self.units.kind[i].magazine() {
                    self.units.ammo[i] = m;
                }
            }
            return;
        }
        let crate_rounds = crate::economy::AMMO_PER_CRATE;
        let ammo = crate::economy::Item::Ammo as usize;
        for i in 0..self.units.len() {
            let Some(mag) = self.units.kind[i].magazine() else {
                continue;
            };
            if self.units.side[i] != self.side {
                continue;
            }
            if self.units.ammo[i] > mag * 0.5 {
                continue;
            }
            let p = self.units.pos[i];
            // A depot in reach with crates.
            let depot = self
                .structures
                .iter()
                .flatten()
                .filter(|d| d.side == self.side && d.kind == StructKind::Depot)
                .filter(|d| d.eco.built)
                .filter(|d| d.eco.store[ammo] > 0)
                .filter(|d| d.pos.dist(p) <= crate::economy::DEPOT_REACH)
                .map(|d| d.id)
                .min();
            if let Some(d) = depot {
                if let Some(Some(s)) = self.structures.get_mut(d as usize) {
                    s.eco.store[ammo] -= 1;
                }
                self.units.ammo[i] = (self.units.ammo[i] + crate_rounds).min(mag);
                continue;
            }
            // A gun close by with rounds to spare.
            let gun = self
                .structures
                .iter()
                .flatten()
                .filter(|g| g.side == self.side && g.kind.weapon().is_some())
                .filter(|g| g.eco.built)
                .filter(|g| g.pos.dist(p) <= UNIT_REFILL_REACH)
                .filter(|g| {
                    let w = g.kind.weapon().expect("armed");
                    g.eco.mag > crate::economy::magazine(w) * 0.3
                })
                .map(|g| g.id)
                .min();
            if let Some(g) = gun {
                if let Some(Some(s)) = self.structures.get_mut(g as usize) {
                    let take = crate_rounds.min(mag - self.units.ammo[i]).min(s.eco.mag);
                    s.eco.mag -= take;
                    self.units.ammo[i] += take;
                }
            }
        }
    }

    /// Rearm spent mines on a wall (workers do this at the wall).
    pub(crate) fn rearm(&mut self, id: u32, src: Option<Source>) -> bool {
        let Some(s) = self.structure(id) else {
            return false;
        };
        let spent = s.mines.iter().filter(|m| !**m).count();
        if spent == 0 {
            return false;
        }
        // Field mines cost half their build price to rearm.
        let per = if s.kind.is_field() {
            s.kind.mine_ore() * 0.5
        } else {
            REARM_ORE
        };
        let cost = spent as f32 * per;
        if !self.debug {
            let Some(src) = src else { return false };
            if self.source_ore(src) < cost {
                return false;
            }
            self.spend(src, cost);
        }
        if let Some(Some(s)) = self.structures.get_mut(id as usize) {
            s.mines.iter_mut().for_each(|m| *m = true);
        }
        true
    }

    /// Ammunition fraction of a unit (1 for units that never run dry).
    pub fn unit_ammo(&self, id: UnitId) -> f32 {
        self.units.index_of(id).map_or(0.0, |i| {
            self.units.kind[i]
                .magazine()
                .map_or(1.0, |m| self.units.ammo[i] / m)
        })
    }
}

/// Units refill from guns this close, meters.
pub const UNIT_REFILL_REACH: f32 = 10.0;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::tick::step;

    #[test]
    fn energy_weapon_levels_shorten_the_cooldown_not_the_range() {
        let mut w = World::flat(5);
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        for (k, kind) in [StructKind::Lancer, StructKind::ArcProjector]
            .into_iter()
            .enumerate()
        {
            let p = V2::new(12.0, 8.0 * k as f32);
            let id = w.place_built(kind, p, p, 0.0).unwrap();
            w.structures[id as usize].as_mut().unwrap().level = 3;
            w.refresh_mods();
            let m = w.structures[id as usize].as_ref().unwrap().mods;
            assert!((m.rate - (1.0 + bonus(3))).abs() < 1e-6, "{kind:?} {m:?}");
            assert_eq!(m.range, 1.0, "{kind:?}");
        }
    }

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * crate::TICK_HZ as f32) as usize {
            step(w);
        }
    }

    fn landed() -> World {
        let mut w = World::flat(11);
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        w
    }

    fn first(w: &World, kind: StructKind) -> u32 {
        w.structures
            .iter()
            .flatten()
            .find(|s| s.kind == kind)
            .map(|s| s.id)
            .unwrap()
    }

    #[test]
    fn a_turret_upgrade_is_carried_in_and_raises_its_stats() {
        let mut w = landed();
        let mg = first(&w, StructKind::MachineGun);
        w.bank.crystals = 100.0;
        w.apply(&Command::Upgrade {
            id: mg,
            what: UpKind::Level,
        });
        assert_eq!(w.bank.crystals, 70.0);
        assert!(w.structure(mg).unwrap().upgrade.is_some());
        run(&mut w, 40.0);
        let s = w.structure(mg).unwrap();
        assert_eq!(s.level, 1);
        assert!(s.upgrade.is_none());
        assert!((s.mods.damage - 1.15).abs() < 1e-5);
        assert!((s.mods.rate - 1.15).abs() < 1e-5);
        assert!((s.max_hp() - StructKind::MachineGun.max_hp() * 1.15).abs() < 1e-3);
        // No more crystals: the next level is refused.
        w.bank.crystals = 0.0;
        w.apply(&Command::Upgrade {
            id: mg,
            what: UpKind::Level,
        });
        assert!(w.structure(mg).unwrap().upgrade.is_none());
    }

    #[test]
    fn wall_and_conveyor_research_takes_ore_alone() {
        for r in Research::ALL {
            let ore_only = matches!(
                r,
                Research::WallDurability | Research::BeltSpeed | Research::BeltDurability
            );
            for level in 1..=3 {
                let (ore, crystals, _) = r.cost(level);
                assert_eq!(crystals == 0.0, ore_only, "{}", r.name());
                assert!(ore + crystals > 0.0);
            }
        }
    }

    #[test]
    fn research_raises_every_turret_and_adds_to_upgrades() {
        let mut w = landed();
        w.bank.crystals = 1000.0;
        w.apply(&Command::Research(Research::Range));
        assert_eq!(w.bank.crystals, 850.0);
        // One topic at a time.
        w.apply(&Command::Research(Research::Damage));
        assert_eq!(w.bank.crystals, 850.0);
        run(&mut w, 31.0);
        assert_eq!(w.research.level[Research::Range as usize], 1);
        for s in w.structures.iter().flatten() {
            if s.kind.weapon().is_some() {
                assert!((s.mods.range - 1.15).abs() < 1e-5);
            }
        }
        // A gun built after the research has it too.
        w.apply(&Command::Debug(true));
        let id = w
            .place(StructKind::Autocannon, V2::new(-20.0, 20.0), V2::ZERO, 0.0)
            .unwrap();
        run(&mut w, 0.2);
        assert!((w.structure(id).unwrap().mods.range - 1.15).abs() < 1e-5);
        w.apply(&Command::Upgrade {
            id,
            what: UpKind::Level,
        });
        run(&mut w, 0.2);
        // Autocannon upgrades add range on top of research.
        assert!((w.structure(id).unwrap().mods.range - 1.30).abs() < 1e-5);
    }

    #[test]
    fn conveyor_lines_speed_and_hub_levels() {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        let belt = first(&w, StructKind::Conveyor);
        w.apply(&Command::Upgrade {
            id: belt,
            what: UpKind::Level,
        });
        run(&mut w, 0.2);
        w.apply(&Command::Upgrade {
            id: belt,
            what: UpKind::Speed,
        });
        run(&mut w, 0.2);
        let b = w.structure(belt).unwrap().eco.belt.as_ref().unwrap();
        let t = crate::tuning::get();
        assert!((b.gap - ITEM_GAP * t.belt_powered_gap / 2.0).abs() < 1e-5);
        assert!((b.speed - crate::economy::BELT_SPEED * 1.15 * t.belt_powered_speed).abs() < 1e-4);
        let hub_at = V2::new(-12.0, -28.0);
        let hub = w.place(StructKind::Hub, hub_at, hub_at, 0.0).unwrap();
        run(&mut w, 0.1);
        assert_eq!(w.structure(hub).unwrap().ports(), 6);
        for _ in 0..3 {
            w.apply(&Command::Upgrade {
                id: hub,
                what: UpKind::Level,
            });
            run(&mut w, 0.1);
        }
        assert_eq!(w.structure(hub).unwrap().ports(), 16);
    }

    /// A built wall across x = 58 from z -20 to 20, with an add-on, in a
    /// landed world at the origin; drones held at `from`.
    fn wall_with(addon: Addon) -> (World, u32) {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        let wall = w
            .place(
                StructKind::Wall,
                V2::new(58.0, -20.0),
                V2::new(58.0, 20.0),
                0.0,
            )
            .unwrap();
        run(&mut w, 0.1);
        w.apply(&Command::Upgrade {
            id: wall,
            what: UpKind::Addon(addon),
        });
        run(&mut w, 0.1);
        w.apply(&Command::Debug(false));
        assert_eq!(w.structure(wall).unwrap().addon, addon);
        (w, wall)
    }

    fn hive_at(w: &mut World, at: V2, n: u32) -> Vec<UnitId> {
        let before = w.units.len();
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: at,
            count: n,
            spread: 1.0,
        });
        w.units.id[before..].to_vec()
    }

    fn alive(w: &World, ids: &[UnitId]) -> usize {
        ids.iter()
            .filter(|id| w.units.index_of(**id).is_some())
            .count()
    }

    #[test]
    fn wire_slows_and_cuts_what_crosses_it() {
        let (mut w, _) = wall_with(Addon::Concertina);
        // Wire cells lie outside the wall (away from the Core).
        let c = w.terrain.cell_of(V2::new(61.5, 0.0)).unwrap();
        assert_eq!(w.slow[c], 1);
        let c = w.terrain.cell_of(V2::new(55.0, 0.0)).unwrap();
        assert_eq!(w.slow[c], 0);
        let d = hive_at(&mut w, V2::new(62.0, 0.0), 1)[0];
        w.apply(&Command::HoldHere {
            units: vec![d],
            leash: 0.5,
        });
        run(&mut w, 2.0);
        let i = w.units.index_of(d).unwrap();
        assert!(w.units.hp[i] < 20.0 - 5.0, "{}", w.units.hp[i]);
    }

    #[test]
    fn claymores_fire_outward_once_and_crew_rearm_them() {
        let (mut w, wall) = wall_with(Addon::Claymore);
        let mines = w.structure(wall).unwrap().mines.len();
        assert!(mines >= 6);
        let out = hive_at(&mut w, V2::new(65.0, 0.0), 6);
        w.apply(&Command::HoldHere {
            units: out.clone(),
            leash: 0.5,
        });
        run(&mut w, 0.5);
        assert_eq!(alive(&w, &out), 0);
        let armed = w
            .structure(wall)
            .unwrap()
            .mines
            .iter()
            .filter(|m| **m)
            .count();
        assert!(armed < mines);
        // Crew rearm them once it is quiet.
        run(&mut w, 40.0);
        assert!(w.structure(wall).unwrap().mines.iter().all(|m| *m));
    }

    #[test]
    fn a_wall_built_into_a_gun_raises_it_onto_a_tower() {
        let mut w = landed();
        let at = V2::new(40.0, -40.0);
        let gun = w.place(StructKind::MachineGun, at, at, 0.0).unwrap();
        assert!(!w.structure(gun).unwrap().on_wall);
        w.place(StructKind::Wall, V2::new(20.0, -40.0), at, 0.0)
            .unwrap();
        let g = w.structure(gun).unwrap();
        assert!(g.on_wall && g.tower);
        assert_eq!(g.half_arc(), std::f32::consts::PI);
        assert!(g.muzzle_height() > crate::structures::WALL_HEIGHT);
        // A gun placed onto a wall keeps the limited arc.
        let mid = V2::new(28.0, -40.0);
        let on = w.place(StructKind::MachineGun, mid, mid, 0.0).unwrap();
        let g = w.structure(on).unwrap();
        assert!(g.on_wall && !g.tower);
    }

    #[test]
    fn an_electrified_wall_shocks_what_strikes_it() {
        let (mut w, wall) = wall_with(Addon::Electric);
        w.structures[wall as usize].as_mut().unwrap().hp = 1e9;
        let d = hive_at(&mut w, V2::new(61.0, 0.0), 8);
        run(&mut w, 6.0);
        assert!(alive(&w, &d) < 8);
    }

    #[test]
    fn bigger_factories_build_walkers_and_heavy_walkers() {
        let mut w = landed();
        w.bank.ore = 5000.0;
        w.bank.crystals = 500.0;
        w.apply(&Command::Debug(true));
        let m = w
            .place(
                StructKind::FactoryMedium,
                V2::new(-30.0, 30.0),
                V2::ZERO,
                0.0,
            )
            .unwrap();
        let l = w
            .place(StructKind::FactoryLarge, V2::new(30.0, 40.0), V2::ZERO, 0.0)
            .unwrap();
        run(&mut w, 0.1);
        w.apply(&Command::Debug(false));
        w.research.level[Research::Robotics as usize] = 3;
        let count = |w: &World, k: UnitKind| w.units.kind.iter().filter(|x| **x == k).count();
        // The small factory cannot build walkers.
        let small = first(&w, StructKind::Factory);
        w.apply(&Command::QueueUnit {
            factory: small,
            kind: UnitKind::Walker,
        });
        assert!(w.structure(small).unwrap().eco.queue.is_empty());
        w.apply(&Command::QueueUnit {
            factory: m,
            kind: UnitKind::Walker,
        });
        w.apply(&Command::QueueUnit {
            factory: l,
            kind: UnitKind::HeavyWalker,
        });
        w.apply(&Command::QueueUnit {
            factory: small,
            kind: UnitKind::AntiSwarm,
        });
        let walkers = count(&w, UnitKind::Walker);
        let crystals = w.bank.crystals;
        run(&mut w, 46.0);
        assert_eq!(count(&w, UnitKind::Walker), walkers + 1);
        assert_eq!(count(&w, UnitKind::HeavyWalker), 1);
        assert_eq!(count(&w, UnitKind::AntiSwarm), 1);
        assert_eq!(w.bank.crystals, crystals - 215.0);
    }

    #[test]
    fn combat_units_wait_for_robotics_and_workers_do_not() {
        let mut w = landed();
        let f = first(&w, StructKind::Factory);
        let queued = |w: &World| w.structure(f).unwrap().eco.queue.clone();
        for kind in [UnitKind::Scout, UnitKind::AntiSwarm, UnitKind::Bot] {
            w.apply(&Command::QueueUnit { factory: f, kind });
        }
        assert_eq!(queued(&w), vec![UnitKind::Bot]);

        // Research takes ore as well as crystals; short of either, nothing.
        let (ore, cr, secs) = Research::Robotics.cost(1);
        (w.bank.ore, w.bank.crystals) = (ore - 1.0, cr);
        w.apply(&Command::Research(Research::Robotics));
        assert!(w.research.active.is_none());
        (w.bank.ore, w.bank.crystals) = (ore, cr);
        w.apply(&Command::Research(Research::Robotics));
        assert_eq!((w.bank.ore, w.bank.crystals), (0.0, 0.0));
        w.apply(&Command::CancelResearch);
        assert_eq!((w.bank.ore, w.bank.crystals), (ore, cr));
        w.apply(&Command::Research(Research::Robotics));
        run(&mut w, secs + 1.0);

        w.apply(&Command::QueueUnit {
            factory: f,
            kind: UnitKind::AntiSwarm,
        });
        assert_eq!(queued(&w).last(), Some(&UnitKind::AntiSwarm));
        assert!(!w.research.unlocks(UnitKind::Walker));
        assert!(!w.research.unlocks(UnitKind::HeavyWalker));
    }

    #[test]
    fn units_run_dry_and_refill_at_a_depot() {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        let depot_at = V2::new(-30.0, 30.0);
        let depot = w.place(StructKind::Depot, depot_at, depot_at, 0.0).unwrap();
        run(&mut w, 0.1);
        w.apply(&Command::Debug(false));
        w.structures[depot as usize].as_mut().unwrap().eco.store
            [crate::economy::Item::Ammo as usize] = 10;
        let i = (0..w.units.len())
            .find(|&i| w.units.kind[i] == UnitKind::Walker)
            .unwrap();
        let id = w.units.id[i];
        w.units.ammo[i] = 0.0;
        // Empty: it does not fire at a drone in range.
        let p = w.units.pos[i];
        let d = hive_at(&mut w, p + V2::new(8.0, 0.0), 1)[0];
        w.apply(&Command::HoldHere {
            units: vec![d],
            leash: 0.5,
        });
        let k = w.units.index_of(id).unwrap();
        w.units.pos[k] = p;
        run(&mut w, 0.2);
        assert_eq!(w.unit_ammo(id), 0.0);
        // Walk to the depot: it refills.
        w.apply(&Command::Order {
            units: vec![id],
            order: crate::units::Order::Move(depot_at + V2::new(0.0, 8.0)),
            queue: false,
        });
        run(&mut w, 25.0);
        assert!(w.unit_ammo(id) > 0.5, "{}", w.unit_ammo(id));
    }

    /// Ticks a lone Hive unit of `kind` takes to walk from x = 66 to x = 52
    /// toward the Core, with or without a trench across x = 58.
    fn crossing_ticks(kind: UnitKind, trench: bool) -> usize {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        if trench {
            let t = w
                .place(
                    StructKind::Trench,
                    V2::new(58.0, -24.0),
                    V2::new(58.0, 24.0),
                    0.0,
                )
                .unwrap();
            run(&mut w, 0.1);
            assert!(w.structure(t).unwrap().eco.built);
        }
        w.apply(&Command::Debug(false));
        let before = w.units.len();
        w.apply(&Command::Spawn {
            kind,
            center: V2::new(66.0, 0.0),
            count: 1,
            spread: 0.0,
        });
        let id = w.units.id[before];
        for t in 0..2000 {
            step(&mut w);
            let i = w.units.index_of(id).expect("alive");
            if w.units.pos[i].x < 52.0 {
                return t;
            }
        }
        panic!("never crossed");
    }

    #[test]
    fn trenches_hold_small_hive_units_longer_than_large_ones() {
        let delay = |k| crossing_ticks(k, true) as f32 / crossing_ticks(k, false) as f32;
        let drone = delay(UnitKind::Drone);
        let warrior = delay(UnitKind::Warrior);
        assert!(drone > 1.4, "drone {drone}");
        assert!(
            warrior > 1.02 && warrior < drone,
            "warrior {warrior} drone {drone}"
        );
    }

    #[test]
    fn trenches_cover_colony_units_and_block_other_building() {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        let t = w
            .place(
                StructKind::Trench,
                V2::new(58.0, -10.0),
                V2::new(58.0, 10.0),
                0.0,
            )
            .unwrap();
        // Not covering until dug.
        assert_eq!(w.cover_at(V2::new(58.5, 0.0)), 1.0);
        run(&mut w, 0.1);
        assert!(w.structure(t).unwrap().eco.built);
        assert_eq!(
            w.cover_at(V2::new(58.5, 0.0)),
            crate::structures::TRENCH_COVER
        );
        assert_eq!(w.cover_at(V2::new(50.0, 0.0)), 1.0);
        // Nothing else goes on a trench; units walk over it.
        let wall = w.place(
            StructKind::Wall,
            V2::new(50.0, 0.0),
            V2::new(66.0, 0.0),
            0.0,
        );
        assert_eq!(wall, Err(crate::structures::PlaceError::Occupied));
        let c = w.terrain.cell_of(V2::new(58.5, 0.0)).unwrap();
        assert_eq!(w.occupant[c], 0);
        // Demolished: the ground is free again.
        w.apply(&Command::Demolish(t));
        run(&mut w, 0.1);
        assert_eq!(w.cover_at(V2::new(58.5, 0.0)), 1.0);
        assert!(w
            .place(
                StructKind::Wall,
                V2::new(50.0, 0.0),
                V2::new(66.0, 0.0),
                0.0
            )
            .is_ok());
    }

    #[test]
    fn mine_fields_go_off_under_the_hive_and_crew_rearm_them() {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        let f = w
            .place(
                StructKind::MineField,
                V2::new(46.0, -7.0),
                V2::new(59.0, 7.0),
                3.0,
            )
            .unwrap();
        run(&mut w, 0.1);
        w.apply(&Command::Debug(false));
        let s = w.structure(f).unwrap();
        let n = s.mines.len();
        let spots = crate::structures::field_mines(s.a, s.b, s.spacing);
        assert_eq!(n, spots.len());
        assert!(n >= 16, "{n}");
        assert!(s.mines.iter().all(|m| *m));
        let d = hive_at(&mut w, spots[n / 2], 6);
        run(&mut w, 0.5);
        assert_eq!(alive(&w, &d), 0);
        let armed = w.structure(f).unwrap().mines.iter().filter(|m| **m).count();
        assert!(armed < n && armed > 0, "{armed} of {n}");
        run(&mut w, 40.0);
        assert!(w.structure(f).unwrap().mines.iter().all(|m| *m));
    }

    #[test]
    fn mine_fields_snap_and_check_size() {
        let mut w = landed();
        let too_big = w.place(
            StructKind::MineField,
            V2::new(60.0, -20.0),
            V2::new(100.0, 20.0),
            0.0,
        );
        assert_eq!(too_big, Err(crate::structures::PlaceError::TooLong));
        let f = w
            .place(
                StructKind::MineField,
                V2::new(60.3, -5.2),
                V2::new(70.1, 5.9),
                0.0,
            )
            .unwrap();
        let s = w.structure(f).unwrap();
        let cell = w.terrain.cell;
        for v in [s.a.x, s.a.y, s.b.x, s.b.y] {
            let k = (v + w.terrain.half) / cell;
            assert!((k - k.round()).abs() < 1e-4, "{v}");
        }
        assert_eq!(s.spacing, crate::structures::MINE_SPACING);
        assert_eq!(
            s.eco.cost,
            crate::structures::field_mines(s.a, s.b, s.spacing).len() as f32
                * crate::tuning::get().mine_ore
        );
        // Not on top of another field.
        let over = w.place(
            StructKind::MineField,
            V2::new(66.0, 0.0),
            V2::new(76.0, 8.0),
            0.0,
        );
        assert_eq!(over, Err(crate::structures::PlaceError::Occupied));
    }
}
