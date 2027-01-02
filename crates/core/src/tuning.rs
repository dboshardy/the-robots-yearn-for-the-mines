//! Tuning: the numbers a designer changes without a rebuild.
//!
//! One table holds unit stats and build costs, weapon stats, structure hit
//! points and costs, the cost per meter of lines, and the map sizes.
//! The defaults are the values in code (`kinds.rs`, `weapons.rs`,
//! `structures.rs`, `map.rs`, `victory.rs`). [`parse`] reads a tuning file
//! (`game/data/tuning.toml`): every key is optional and a missing key keeps
//! its default. [`install`] makes a table current for the whole process;
//! every lookup (`UnitKind::stats`, `StructKind::max_hp`, ...) reads it.
//!
//! The file is a small subset of TOML: `[section]` or `[section.name]`
//! headers, `key = number` lines, `#` comments. Unknown sections, names or
//! keys and bad numbers are errors, and a file with any error changes
//! nothing.
//!
//! A change applies to what happens next: unit and structure hit points
//! already on the field keep their current value against the new maximum.

use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::Once;

use crate::kinds::{KindStats, UnitKind};
use crate::map::MapSize;
use crate::sentry::Difficulty;
use crate::structures::StructKind;
use crate::upgrades::Research;
use crate::weapons::{WeaponKind, WeaponStats};

/// Largest unit radius the separation grid allows (`tick::MAX_RADIUS`).
pub const MAX_UNIT_RADIUS: f32 = 2.2;

/// Every tunable number.
#[derive(Clone, Debug, PartialEq)]
pub struct Tuning {
    pub units: [KindStats; UnitKind::COUNT],
    /// Ore, crystals and seconds to build one at a factory.
    pub unit_cost: [(f32, f32, f32); UnitKind::COUNT],
    /// Cost of each research topic and level, by `Research`.
    pub research_cost: [crate::upgrades::LevelCosts; Research::COUNT],
    /// Rounds carried; 0 for units that never draw ammunition.
    pub magazine: [f32; UnitKind::COUNT],
    pub weapons: [WeaponStats; WeaponKind::COUNT],
    pub struct_hp: [f32; StructKind::ALL.len()],
    pub struct_ore: [f32; StructKind::ALL.len()],
    pub struct_crystals: [f32; StructKind::ALL.len()],
    /// MW each kind uses, and MW each generator supplies.
    pub struct_mw: [f32; StructKind::ALL.len()],
    pub struct_mw_out: [f32; StructKind::ALL.len()],
    pub belt_mw_per_m: f32,
    pub shock_wall_mw_per_m: f32,
    pub laser_mine_mw: f32,
    pub arc_mine_mw: f32,
    /// Conveyors with full power: factor on speed and on the item gap.
    pub belt_powered_speed: f32,
    pub belt_powered_gap: f32,
    pub wall_ore_per_m: f32,
    pub belt_ore_per_m: f32,
    pub trench_ore_per_m: f32,
    /// Conveyor building: meters per second with no worker near, and how
    /// many times faster conveyors and hubs build with one.
    pub belt_build_speed: f32,
    pub worker_build_factor: f32,
    pub mine_ore: f32,
    pub laser_mine_ore: f32,
    pub arc_mine_ore: f32,
    /// Items a second a small, medium and large turret passes on per line.
    pub turret_line_rate: [f32; 3],
    /// Width, landing sites and quota of each map size, by `MapSize`.
    pub map: [crate::map::SizeStats; 3],
    /// Ore in each landing site's vein, as a share of the quota.
    pub site_vein: f32,
    /// Ore in all deposits together, in quotas per miner on the map.
    pub ore_per_miner: f32,
    /// Most minutes one large drill may need to empty a deposit.
    pub deposit_minutes: f32,
    /// Lowest and highest level of other miners, by `Difficulty`.
    pub miner_level: [(u8, u8); 6],
    /// Share of a light, heavy and energy round's damage that a structure of
    /// another miner takes.
    pub siege: [f32; 3],
    /// Minutes between two deposits, and two levels, another miner takes on.
    pub expand_minutes: f32,
    pub level_up_minutes: f32,
    /// Minutes to its first raid and between raids (0: none).
    pub raid_first_minutes: f32,
    pub raid_every_minutes: f32,
    /// Units in a raid at level 0, and more per level.
    pub raid_units: f32,
    pub raid_units_per_level: f32,
    /// Minutes a large drill takes to empty a landing site's vein.
    pub large_drill_minutes: f32,
    /// Hive tactics (see `tactics`): progress that makes the Hive change
    /// its attack, and a surge's wave size factor and length in waves.
    pub adapt_after: f32,
    pub surge_mult: f32,
    pub surge_waves: u32,
    /// Fall of the wave score per round the design expects, and the limit
    /// on a surge's size factor when it falls faster.
    pub adapt_drop: f32,
    pub surge_max: f32,
}

/// Turret sizes, as `StructKind::turret_size` numbers them.
const TURRET_SIZES: [&str; 3] = ["small", "medium", "large"];
/// Damage classes, in the order of `siege`.
const SIEGE_CLASSES: [&str; 3] = ["light", "heavy", "energy"];

impl Tuning {
    /// The values in code.
    pub fn defaults() -> Tuning {
        Tuning {
            units: crate::kinds::DEFAULT_STATS.clone(),
            unit_cost: UnitKind::ALL.map(UnitKind::default_build_cost),
            research_cost: crate::upgrades::RESEARCH_COST,
            magazine: UnitKind::ALL.map(|k| k.default_magazine().unwrap_or(0.0)),
            weapons: crate::weapons::DEFAULT_STATS.clone(),
            struct_hp: StructKind::ALL.map(StructKind::default_max_hp),
            struct_ore: StructKind::ALL.map(StructKind::default_ore_cost),
            struct_crystals: StructKind::ALL.map(StructKind::default_crystal_cost),
            struct_mw: StructKind::ALL.map(StructKind::default_power_load),
            struct_mw_out: StructKind::ALL.map(StructKind::default_power_output),
            belt_mw_per_m: crate::power::BELT_MW_PER_M,
            shock_wall_mw_per_m: crate::power::SHOCK_WALL_MW_PER_M,
            laser_mine_mw: crate::power::LASER_MINE_MW,
            arc_mine_mw: crate::power::ARC_MINE_MW,
            belt_powered_speed: crate::power::BELT_POWERED_SPEED,
            belt_powered_gap: crate::power::BELT_POWERED_GAP,
            wall_ore_per_m: crate::structures::WALL_ORE_PER_M,
            belt_ore_per_m: crate::structures::BELT_ORE_PER_M,
            trench_ore_per_m: crate::structures::TRENCH_ORE_PER_M,
            belt_build_speed: crate::economy::BELT_BUILD_SPEED,
            worker_build_factor: crate::economy::WORKER_BUILD_FACTOR,
            mine_ore: crate::structures::MINE_ORE,
            laser_mine_ore: crate::structures::LASER_MINE_ORE,
            arc_mine_ore: crate::structures::ARC_MINE_ORE,
            turret_line_rate: crate::structures::TURRET_LINE_RATE,
            map: MapSize::ALL.map(MapSize::default_stats),
            site_vein: crate::map::SITE_VEIN,
            ore_per_miner: crate::map::ORE_PER_MINER,
            deposit_minutes: crate::map::DEPOSIT_MINUTES,
            miner_level: crate::miners::LEVELS,
            siege: crate::miners::SIEGE,
            expand_minutes: crate::foreman::EXPAND_MINUTES,
            level_up_minutes: crate::foreman::LEVEL_UP_MINUTES,
            raid_first_minutes: crate::foreman::RAID_FIRST_MINUTES,
            raid_every_minutes: crate::foreman::RAID_EVERY_MINUTES,
            raid_units: crate::foreman::RAID_UNITS,
            raid_units_per_level: crate::foreman::RAID_UNITS_PER_LEVEL,
            large_drill_minutes: crate::economy::LARGE_DRILL_MINUTES,
            adapt_after: crate::tactics::ADAPT_AFTER,
            surge_mult: crate::tactics::SURGE_MULT,
            surge_waves: crate::tactics::SURGE_WAVES,
            adapt_drop: crate::tactics::ADAPT_DROP,
            surge_max: crate::tactics::SURGE_MAX,
        }
    }

    /// The whole table as a tuning file, with every key.
    pub fn to_toml(&self) -> String {
        let mut s = String::from(
            "# Tuning for The Robots Yearn for the Mines.\n\
             # The game reads this file at start and again whenever it changes.\n\
             # Every key is optional: a missing key keeps the value in code.\n\
             # A file with an error changes nothing; the game shows the error.\n\
             # Hit points of units and structures already on the field keep their\n\
             # current value against a new maximum.\n\n",
        );
        s += "[rules]\n";
        s += "# Ore in all deposits of a map together: quotas per miner on it, the player\n";
        s += "# included. The vein of each landing site a miner takes holds site_vein of\n";
        s += "# a quota; every other deposit gets an equal share of the rest. A map gets\n";
        s += "# more deposits when one large drill at full power would need longer than\n";
        s += "# deposit_minutes for one. All three apply from the next battle.\n";
        s += &format!("site_vein = {}\n", self.site_vein);
        s += &format!("ore_per_miner = {}\n", self.ore_per_miner);
        s += &format!("deposit_minutes = {}\n", self.deposit_minutes);
        s += "# Minutes a large drill takes to empty a landing site's vein, at full\n";
        s += "# power and richness 1 (open plain 1.5, ridge 0.9, others 1).\n";
        s += &format!("large_drill_minutes = {}\n\n", self.large_drill_minutes);
        s += "# Map sizes: length of a side in meters, landing sites, and the ore quota\n";
        s += "# unless the mission file sets one, and the fewest and most other miners (the\n";
        s += "# seed picks). All but the quota apply from the next battle.\n";
        for (size, m) in MapSize::ALL.into_iter().zip(&self.map) {
            s += &format!(
                "[map.{}]\nwidth = {}\nsites = {}\nquota = {}\nminers_min = {}\nminers_max = {}\n\n",
                size.key(),
                m.width,
                m.sites,
                m.quota,
                m.miners.0,
                m.miners.1
            );
        }
        s += "# How the Hive answers waves that are beaten back. Each wave adds how far\n";
        s += "# out it was stopped (1 at its nest, 0 at the Core, shared between the nests);\n";
        s += "# at `after` the Hive changes direction or surges. A surge at the\n";
        s += "# designed rate multiplies each nest's next surge_waves waves by surge_size.\n";
        s += "# drop: how much the wave score (0 at the nest, 1 at the Core) is expected to\n";
        s += "# fall from one round of waves to the next. When it falls r times as fast, a\n";
        s += "# surge adds r times as much, and from r = 1 a change of direction enlarges\n";
        s += "# waves too, by r - 1 times as much. Both up to surge_max.\n";
        s += "[adapt]\n";
        s += &format!("after = {}\n", self.adapt_after);
        s += &format!("surge_size = {}\n", self.surge_mult);
        s += &format!("surge_waves = {}\n", self.surge_waves);
        s += &format!("drop = {}\n", self.adapt_drop);
        s += &format!("surge_max = {}\n\n", self.surge_max);
        s += "# Other miners: lowest and highest level of their bases (0 to 5) at each\n";
        s += "# difficulty, and the share of a light (machine gun), heavy (autocannon,\n";
        s += "# mortar, lance) and energy round's damage their structures take, and yours\n";
        s += "# take from them.\n[miners]\n";
        for (d, (lo, hi)) in Difficulty::ALL.into_iter().zip(self.miner_level) {
            s += &format!("{0}_min = {lo}\n{0}_max = {hi}\n", d.name());
        }
        for (c, v) in SIEGE_CLASSES.iter().zip(self.siege) {
            s += &format!("{c}_damage = {v}\n");
        }
        s += "# Minutes until one opens up its next deposit, and builds its next level (0:\n";
        s += "# never); minutes until its first raid and between raids (each is 20% more or\n";
        s += "# less; raid_every 0: no raids); units in a raid at level 0, and more per level.\n";
        for (k, v) in [
            ("expand_minutes", self.expand_minutes),
            ("level_up_minutes", self.level_up_minutes),
            ("raid_first_minutes", self.raid_first_minutes),
            ("raid_every_minutes", self.raid_every_minutes),
            ("raid_units", self.raid_units),
            ("raid_units_per_level", self.raid_units_per_level),
        ] {
            s += &format!("{k} = {v}\n");
        }
        s += "\n";
        s +=
            "[lines]\n# Ore per meter of walls, conveyors and trenches; ore per mine in a field.\n";
        s += &format!("wall_ore_per_m = {}\n", self.wall_ore_per_m);
        s += &format!("conveyor_ore_per_m = {}\n", self.belt_ore_per_m);
        s += &format!("trench_ore_per_m = {}\n", self.trench_ore_per_m);
        s += &format!("mine_ore = {}\n", self.mine_ore);
        s += &format!("laser_mine_ore = {}\n", self.laser_mine_ore);
        s += &format!("arc_mine_ore = {}\n", self.arc_mine_ore);
        s += "# Meters of conveyor built per second with no worker near, and how many\n";
        s += "# times faster conveyors and hubs build with one (1 or more).\n";
        s += &format!("conveyor_build_speed = {}\n", self.belt_build_speed);
        s += &format!("worker_build_factor = {}\n", self.worker_build_factor);
        s += "# Items a second a turret passes on, on its ammunition line and on its\n";
        s += "# resource line, by turret size. A plain conveyor line carries 4,\n";
        s += "# 7.5 with full power.\n";
        for (size, v) in TURRET_SIZES.iter().zip(self.turret_line_rate) {
            s += &format!("{size}_turret_rate = {v}\n");
        }
        s += "\n# Power, in megawatts (MW). MW per meter of conveyor line and of electrified\n";
        s += "# wall, MW per energy mine. conveyor_speed and conveyor_gap: factors on belt\n";
        s += "# speed and on the gap between items with full power (gap 0.2 to 1).\n";
        s += "[power]\n";
        s += &format!("conveyor_mw_per_m = {}\n", self.belt_mw_per_m);
        s += &format!("electric_wall_mw_per_m = {}\n", self.shock_wall_mw_per_m);
        s += &format!("laser_mine_mw = {}\n", self.laser_mine_mw);
        s += &format!("arc_mine_mw = {}\n", self.arc_mine_mw);
        s += &format!("conveyor_speed = {}\n", self.belt_powered_speed);
        s += &format!("conveyor_gap = {}\n", self.belt_powered_gap);
        s += "\n# Research at the Core: ore, crystals and seconds of levels 1 to 3.\n";
        s += "# Combat robotics level 1 unlocks scouts and anti-swarm units, level 2\n";
        s += "# walkers, level 3 heavy walkers.\n";
        for (r, costs) in Research::ALL.into_iter().zip(&self.research_cost) {
            for (i, (o, c, t)) in costs.iter().enumerate() {
                s += &format!(
                    "[research.{}_{}]\nore = {o}\ncrystals = {c}\nseconds = {t}\n\n",
                    r.key(),
                    i + 1
                );
            }
        }
        s += "\n# Units. speed m/s, radius m (at most 2.2), turn_rate rad/s, hp.\n";
        s += "# Built units: ore, crystals, build_s (seconds), magazine (rounds; 0 never runs dry).\n";
        s += "# Any unit may have armor (taken off each hit to the hull), shield (points that\n";
        s += "# soak hits first) and shield_regen (per second, after 3 s without a hit).\n";
        for k in UnitKind::ALL {
            let st = &self.units[k as usize];
            s += &format!("\n[unit.{}]\n", k.name());
            s += &format!("speed = {}\n", st.speed);
            s += &format!("radius = {}\n", st.radius);
            s += &format!("turn_rate = {}\n", st.turn_rate);
            s += &format!("hp = {}\n", st.max_hp);
            if st.armor > 0.0 || st.shield > 0.0 {
                s += &format!("armor = {}\n", st.armor);
                s += &format!("shield = {}\n", st.shield);
                s += &format!("shield_regen = {}\n", st.shield_regen);
            }
            let (o, c, t) = self.unit_cost[k as usize];
            if o > 0.0 || c > 0.0 || t > 0.0 || self.magazine[k as usize] > 0.0 {
                s += &format!("ore = {o}\ncrystals = {c}\nbuild_s = {t}\n");
                s += &format!("magazine = {}\n", self.magazine[k as usize]);
            }
        }
        s += "\n# Weapons. range and min_range m, rate rounds/s, damage per round,\n";
        s += "# splash radius m (0 none), speed m/s (0: arcing shell with a fixed flight\n";
        s += "# time in s), turn_rate rad/s, sweep rad (machine gun's next-target cone).\n";
        for w in WeaponKind::ALL {
            let st = &self.weapons[w as usize];
            s += &format!("\n[weapon.{}]\n", w.key());
            s += &format!("range = {}\n", st.range);
            s += &format!("min_range = {}\n", st.min_range);
            s += &format!("rate = {}\n", st.rate);
            s += &format!("damage = {}\n", st.damage);
            s += &format!("splash = {}\n", st.splash);
            s += &format!("speed = {}\n", st.speed);
            s += &format!("flight = {}\n", st.flight);
            s += &format!("turn_rate = {}\n", st.turn_rate);
            s += &format!("sweep = {}\n", st.sweep);
        }
        s += "\n# Structures. hp, ore and crystals to build. Walls, conveyors, trenches and\n";
        s += "# mine fields cost by length or mine count ([lines]). mw: power it uses;\n";
        s += "# mw_out: power a generator supplies.\n";
        for k in StructKind::ALL {
            let i = k as usize;
            s += &format!("\n[structure.{}]\n", k.name());
            s += &format!("hp = {}\n", self.struct_hp[i]);
            if !k.costs_by_line() {
                s += &format!("ore = {}\n", self.struct_ore[i]);
                s += &format!("crystals = {}\n", self.struct_crystals[i]);
                if k.is_generator() {
                    s += &format!("mw_out = {}\n", self.struct_mw_out[i]);
                } else {
                    s += &format!("mw = {}\n", self.struct_mw[i]);
                }
            }
        }
        s
    }
}

/// Reads a tuning file over the defaults. Errors name their line.
pub fn parse(text: &str) -> Result<Tuning, Vec<String>> {
    let mut t = Tuning::defaults();
    let mut errors = Vec::new();
    let mut section = Section::None;
    for (n, raw) in text.lines().enumerate() {
        let line = raw.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let at = n + 1;
        if let Some(head) = line.strip_prefix('[') {
            let Some(head) = head.strip_suffix(']') else {
                errors.push(format!("line {at}: a section header ends with ]"));
                section = Section::Bad;
                continue;
            };
            section = Section::from(head.trim());
            if section == Section::Bad {
                errors.push(format!("line {at}: unknown section [{}]", head.trim()));
            }
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            errors.push(format!("line {at}: expected key = number"));
            continue;
        };
        let key = key.trim();
        let Ok(v) = value.trim().parse::<f32>() else {
            errors.push(format!(
                "line {at}: {key}: \"{}\" is not a number",
                value.trim()
            ));
            continue;
        };
        if !v.is_finite() || v < 0.0 {
            errors.push(format!("line {at}: {key}: must be 0 or more"));
            continue;
        }
        if let Err(e) = set(&mut t, section, key, v) {
            errors.push(format!("line {at}: {e}"));
        }
    }
    if errors.is_empty() {
        Ok(t)
    } else {
        Err(errors)
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Section {
    None,
    Bad,
    Rules,
    Adapt,
    Map(MapSize),
    Lines,
    Power,
    Miners,
    Unit(UnitKind),
    Weapon(WeaponKind),
    Structure(StructKind),
    /// Topic, and its level from 0.
    Research(Research, usize),
}

impl Section {
    fn from(head: &str) -> Section {
        match head.split_once('.') {
            None if head == "rules" => Section::Rules,
            None if head == "adapt" => Section::Adapt,
            None if head == "lines" => Section::Lines,
            None if head == "power" => Section::Power,
            None if head == "miners" => Section::Miners,
            Some(("map", n)) => MapSize::from_key(n).map_or(Section::Bad, Section::Map),
            Some(("unit", n)) => UnitKind::from_name(n).map_or(Section::Bad, Section::Unit),
            Some(("weapon", n)) => WeaponKind::ALL
                .into_iter()
                .find(|w| w.key() == n)
                .map_or(Section::Bad, Section::Weapon),
            Some(("research", n)) => Research::ALL
                .into_iter()
                .find_map(|r| {
                    let level = n.strip_prefix(r.key())?.strip_prefix('_')?;
                    let level = ["1", "2", "3"].iter().position(|l| *l == level)?;
                    Some(Section::Research(r, level))
                })
                .unwrap_or(Section::Bad),
            Some(("structure", n)) => {
                StructKind::from_name(n).map_or(Section::Bad, Section::Structure)
            }
            _ => Section::Bad,
        }
    }
}

fn set(t: &mut Tuning, section: Section, key: &str, v: f32) -> Result<(), String> {
    let unknown = || format!("unknown key {key}");
    match section {
        Section::None => return Err(format!("{key} comes before any [section]")),
        // Already reported at the header.
        Section::Bad => return Ok(()),
        Section::Rules => match key {
            "site_vein" => t.site_vein = v,
            "ore_per_miner" => t.ore_per_miner = v,
            "deposit_minutes" if v < 1.0 => return Err("deposit_minutes: 1 or more".into()),
            "deposit_minutes" => t.deposit_minutes = v,
            "large_drill_minutes" => {
                if v < 0.1 {
                    return Err("large_drill_minutes: must be 0.1 or more".into());
                }
                t.large_drill_minutes = v;
            }
            _ => return Err(unknown()),
        },
        Section::Adapt => match key {
            "after" => t.adapt_after = v,
            "surge_size" => t.surge_mult = v,
            "surge_waves" => t.surge_waves = v.round() as u32,
            "drop" if v < 0.01 => return Err("drop: must be 0.01 or more".into()),
            "drop" => t.adapt_drop = v,
            "surge_max" => t.surge_max = v,
            _ => return Err(unknown()),
        },
        Section::Map(size) => {
            let m = &mut t.map[size as usize];
            let (lo, hi) = crate::map::WIDTH_RANGE;
            match key {
                "width" if !(lo..=hi).contains(&v) => {
                    return Err(format!("width: {lo} to {hi} meters"))
                }
                "width" => m.width = v,
                "sites" if v < 1.0 || v > crate::map::SITES_MAX as f32 || v.fract() != 0.0 => {
                    return Err(format!("sites: 1 to {}", crate::map::SITES_MAX))
                }
                "sites" => m.sites = v as usize,
                "quota" if v < 1.0 => return Err("quota: 1 or more".into()),
                "quota" => m.quota = v,
                "miners_min" | "miners_max"
                    if v.fract() != 0.0 || v > crate::miners::MINERS_MAX as f32 =>
                {
                    return Err(format!("{key}: 0 to {}", crate::miners::MINERS_MAX))
                }
                "miners_min" => m.miners.0 = v as u32,
                "miners_max" => m.miners.1 = v as u32,
                _ => return Err(unknown()),
            }
        }
        Section::Lines => match key {
            "wall_ore_per_m" => t.wall_ore_per_m = v,
            "conveyor_ore_per_m" => t.belt_ore_per_m = v,
            "trench_ore_per_m" => t.trench_ore_per_m = v,
            "conveyor_build_speed" => t.belt_build_speed = v,
            "worker_build_factor" => {
                if v < 1.0 {
                    return Err("worker_build_factor: must be 1 or more".into());
                }
                t.worker_build_factor = v;
            }
            "mine_ore" => t.mine_ore = v,
            "laser_mine_ore" => t.laser_mine_ore = v,
            "arc_mine_ore" => t.arc_mine_ore = v,
            "small_turret_rate" => t.turret_line_rate[0] = v,
            "medium_turret_rate" => t.turret_line_rate[1] = v,
            "large_turret_rate" => t.turret_line_rate[2] = v,
            _ => return Err(unknown()),
        },
        Section::Miners => {
            if let Some(k) = SIEGE_CLASSES
                .iter()
                .position(|c| key.strip_suffix("_damage") == Some(*c))
            {
                t.siege[k] = v;
                return Ok(());
            }
            let pace = match key {
                "expand_minutes" => Some(&mut t.expand_minutes),
                "level_up_minutes" => Some(&mut t.level_up_minutes),
                "raid_first_minutes" => Some(&mut t.raid_first_minutes),
                "raid_every_minutes" => Some(&mut t.raid_every_minutes),
                "raid_units" => Some(&mut t.raid_units),
                "raid_units_per_level" => Some(&mut t.raid_units_per_level),
                _ => None,
            };
            if let Some(p) = pace {
                *p = v;
                return Ok(());
            }
            let (name, high) = match (key.strip_suffix("_min"), key.strip_suffix("_max")) {
                (Some(n), _) => (n, false),
                (_, Some(n)) => (n, true),
                _ => return Err(unknown()),
            };
            let d = Difficulty::from_name(name).ok_or_else(unknown)?;
            if v.fract() != 0.0 || v > crate::miners::LEVEL_MAX as f32 {
                return Err(format!("{key}: 0 to {}", crate::miners::LEVEL_MAX));
            }
            let e = &mut t.miner_level[d as usize];
            if high {
                e.1 = v as u8;
            } else {
                e.0 = v as u8;
            }
        }
        Section::Power => match key {
            "conveyor_mw_per_m" => t.belt_mw_per_m = v,
            "electric_wall_mw_per_m" => t.shock_wall_mw_per_m = v,
            "laser_mine_mw" => t.laser_mine_mw = v,
            "arc_mine_mw" => t.arc_mine_mw = v,
            "conveyor_speed" => t.belt_powered_speed = v,
            "conveyor_gap" => {
                if !(0.2..=1.0).contains(&v) {
                    return Err("conveyor_gap: must be 0.2 to 1".into());
                }
                t.belt_powered_gap = v;
            }
            _ => return Err(unknown()),
        },
        Section::Unit(k) => {
            let i = k as usize;
            let st = &mut t.units[i];
            match key {
                "speed" => st.speed = v,
                "radius" => {
                    if v > MAX_UNIT_RADIUS || v == 0.0 {
                        return Err(format!(
                            "radius: must be above 0 and at most {MAX_UNIT_RADIUS}"
                        ));
                    }
                    st.radius = v;
                }
                "turn_rate" => st.turn_rate = v,
                "hp" => st.max_hp = v.max(1.0),
                "armor" => st.armor = v,
                "shield" => st.shield = v,
                "shield_regen" => st.shield_regen = v,
                "ore" => t.unit_cost[i].0 = v,
                "crystals" => t.unit_cost[i].1 = v,
                "build_s" => t.unit_cost[i].2 = v,
                "magazine" => t.magazine[i] = v,
                _ => return Err(unknown()),
            }
        }
        Section::Research(r, i) => match key {
            "ore" => t.research_cost[r as usize][i].0 = v,
            "crystals" => t.research_cost[r as usize][i].1 = v,
            "seconds" => t.research_cost[r as usize][i].2 = v,
            _ => return Err(unknown()),
        },
        Section::Weapon(w) => {
            let st = &mut t.weapons[w as usize];
            match key {
                "range" => st.range = v,
                "min_range" => st.min_range = v,
                "rate" => st.rate = v,
                "damage" => st.damage = v,
                "splash" => st.splash = v,
                "speed" => st.speed = v,
                "flight" => st.flight = v,
                "turn_rate" => st.turn_rate = v,
                "sweep" => st.sweep = v,
                _ => return Err(unknown()),
            }
        }
        Section::Structure(k) => {
            let i = k as usize;
            match key {
                "hp" => t.struct_hp[i] = v.max(1.0),
                "ore" if !k.costs_by_line() => t.struct_ore[i] = v,
                "crystals" if !k.costs_by_line() => t.struct_crystals[i] = v,
                "mw_out" if k.is_generator() => t.struct_mw_out[i] = v,
                "mw" if !k.is_generator() && !k.costs_by_line() => t.struct_mw[i] = v,
                "ore" | "crystals" => {
                    return Err(format!(
                        "{} costs by length or mine count: set it under [lines]",
                        k.name()
                    ))
                }
                _ => return Err(unknown()),
            }
        }
    }
    Ok(())
}

static CURRENT: AtomicPtr<Tuning> = AtomicPtr::new(std::ptr::null_mut());
static INIT: Once = Once::new();

/// The current table.
#[inline]
pub fn get() -> &'static Tuning {
    let mut p = CURRENT.load(Ordering::Acquire);
    if p.is_null() {
        INIT.call_once(|| {
            let _ = CURRENT.compare_exchange(
                std::ptr::null_mut(),
                Box::into_raw(Box::new(Tuning::defaults())),
                Ordering::AcqRel,
                Ordering::Acquire,
            );
        });
        p = CURRENT.load(Ordering::Acquire);
    }
    // SAFETY: every pointer stored in CURRENT comes from Box::into_raw and is
    // never freed (a replaced table is leaked: reloads are rare and a table
    // is a few kilobytes), so it lives for the rest of the process.
    unsafe { &*p }
}

/// Makes `t` the current table for the whole process.
pub fn install(t: Tuning) {
    get();
    CURRENT.store(Box::into_raw(Box::new(t)), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_round_trip_through_the_file() {
        let d = Tuning::defaults();
        assert_eq!(parse(&d.to_toml()).unwrap(), d);
        assert_eq!(parse("").unwrap(), d);
    }

    #[test]
    fn shipped_file_parses() {
        let text = include_str!("../../../game/data/tuning.toml");
        if let Err(e) = parse(text) {
            panic!("{}", e.join("\n"));
        }
    }

    #[test]
    fn keys_override_defaults() {
        let t = parse(
            "[unit.drone]\nspeed = 7.5 # faster\n\n[weapon.machine_gun]\ndamage = 12\n\
             [structure.mortar]\nore = 200\n[map.large]\nquota = 3000\n[lines]\nmine_ore = 5\n",
        )
        .unwrap();
        assert_eq!(t.units[UnitKind::Drone as usize].speed, 7.5);
        assert_eq!(t.weapons[WeaponKind::MachineGun as usize].damage, 12.0);
        assert_eq!(t.struct_ore[StructKind::Mortar as usize], 200.0);
        assert_eq!(t.map[2].quota, 3000.0);
        assert_eq!(t.mine_ore, 5.0);
        // Untouched keys keep their defaults.
        let d = Tuning::defaults();
        assert_eq!(
            t.units[UnitKind::Walker as usize],
            d.units[UnitKind::Walker as usize]
        );
    }

    #[test]
    fn errors_name_the_line_and_change_nothing() {
        let e = parse("[unit.drone]\nspeed = fast\n[unit.dragon]\nhp = 1\n[weapon.mortar]\nreach = 3\n[unit.walker]\nradius = 4\n[structure.wall]\nore = 1\n")
            .unwrap_err();
        assert_eq!(e.len(), 5, "{e:?}");
        assert!(e[0].starts_with("line 2:"), "{}", e[0]);
        assert!(e[1].contains("[unit.dragon]"), "{}", e[1]);
        assert!(e[2].contains("reach"), "{}", e[2]);
        assert!(e[3].contains("radius"), "{}", e[3]);
        assert!(e[4].contains("[lines]"), "{}", e[4]);
        assert!(parse("speed = 1\n").is_err());
        assert!(parse("[rules]\nsite_vein = -5\n").is_err());
    }

    /// Writes the shipped file from the defaults:
    /// `cargo test -p game-core write_tuning_file -- --ignored`.
    #[test]
    #[ignore]
    fn write_tuning_file() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../game/data/tuning.toml");
        std::fs::write(path, Tuning::defaults().to_toml()).unwrap();
    }
}
