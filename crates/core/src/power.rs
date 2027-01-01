//! Power: generators, the load of everything placed, and shortages.
//!
//! The colony has one power balance in megawatts (MW). Generators add to the
//! supply once built. Every other structure has a load ([`load`]) that counts
//! from the moment it is placed, so a site reserves its power. Placing
//! something, or ordering an upgrade that adds load, needs that much unused
//! supply; conveyors are the exception and can always be laid, because they
//! also run without power.
//!
//! The colony lands with a nuclear reactor. More power comes from the
//! generator the landing site suits: solar arrays, wind turbines or more
//! reactors ([`SiteStyle::generator`](crate::map::SiteStyle::generator)).
//!
//! When the built load is above the supply (a generator was lost, or many
//! conveyors were laid), power goes to defenses first, then to production,
//! then to conveyors ([`Tier`]). In a tier that gets a share of its load:
//! - energy weapons fire at that share of their rate, energy mines and
//!   electrified walls do that share of their damage, and seismic sensors
//!   stop below half. Guns that fire ammunition are not affected;
//! - drills, munitions plants and factories work at that share of their rate;
//! - conveyors lose that much of their powered speed and packing, down to
//!   the unpowered [`BELT_SPEED`](crate::economy::BELT_SPEED).
//!
//! Test bases (`fortress`, `testline`, `testgun`) and debug mode have
//! unlimited power.

use crate::structures::{StructKind, Structure};
use crate::upgrades::{Addon, UpKind};
use crate::world::World;

/// Conveyor speed factor with full power.
pub const BELT_POWERED_SPEED: f32 = 1.5;
/// Factor on the gap between items with full power: more items per meter.
pub const BELT_POWERED_GAP: f32 = 0.8;
/// MW per meter of conveyor and parallel line.
pub const BELT_MW_PER_M: f32 = 0.05;
/// MW per meter of electrified wall.
pub const SHOCK_WALL_MW_PER_M: f32 = 0.2;
/// MW per laser mine and per electric mine.
pub const LASER_MINE_MW: f32 = 0.5;
pub const ARC_MINE_MW: f32 = 0.25;
/// Below this share energy weapons and energy mines do not fire at all.
pub const MIN_SHARE: f32 = 0.05;
/// A seismic sensor needs at least this share.
pub const SENSOR_SHARE: f32 = 0.5;

/// Who gets power first in a shortage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum Tier {
    Defense = 0,
    Production = 1,
    Conveyor = 2,
}

pub const TIERS: usize = 3;

/// The colony's power balance, updated every tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Power {
    /// Off until the colony lands, and in test bases: unlimited power.
    pub metered: bool,
    /// MW from built generators.
    pub supply: f32,
    /// MW reserved by everything placed, built or not.
    pub used: f32,
    /// Share of its load each [`Tier`] gets, 0 to 1.
    pub share: [f32; TIERS],
}

impl Default for Power {
    fn default() -> Power {
        Power {
            metered: false,
            supply: 0.0,
            used: 0.0,
            share: [1.0; TIERS],
        }
    }
}

impl Power {
    pub fn share(&self, t: Tier) -> f32 {
        self.share[t as usize]
    }

    /// Whether `mw` more load fits the supply.
    pub fn fits(&self, mw: f32) -> bool {
        !self.metered || mw <= 0.0 || self.used + mw <= self.supply + 1e-3
    }
}

/// The tier a structure's load belongs to.
pub fn tier(kind: StructKind) -> Tier {
    match kind {
        StructKind::Conveyor => Tier::Conveyor,
        StructKind::Wall | StructKind::Seismic => Tier::Defense,
        k if k.weapon().is_some() || k.is_field() => Tier::Defense,
        _ => Tier::Production,
    }
}

/// MW a structure of `kind` uses: `len` meters for walls and conveyors,
/// `lines` parallel conveyor lines, `mines` mines in a field.
pub fn load_of(kind: StructKind, len: f32, lines: u8, addon: Addon, mines: usize) -> f32 {
    let t = crate::tuning::get();
    match kind {
        StructKind::Conveyor => len * t.belt_mw_per_m * lines as f32,
        StructKind::Wall if addon == Addon::Electric => len * t.shock_wall_mw_per_m,
        StructKind::LaserField => mines as f32 * t.laser_mine_mw,
        StructKind::ArcField => mines as f32 * t.arc_mine_mw,
        k if k.costs_by_line() => 0.0,
        k => t.struct_mw[k as usize],
    }
}

/// Mines a structure's load counts.
fn mine_count(s: &Structure) -> usize {
    if s.kind.is_field() {
        crate::structures::field_mines(s.a, s.b, s.spacing).len()
    } else {
        0
    }
}

/// MW a structure uses as it stands now.
pub fn load(s: &Structure) -> f32 {
    load_of(s.kind, s.a.dist(s.b), 1 + s.level, s.addon, mine_count(s))
}

/// MW an upgrade adds to a structure's load (0 when it adds none).
pub fn upgrade_load(s: &Structure, what: UpKind) -> f32 {
    upgrade_load_for(s.kind, s.a.dist(s.b), s.level, s.addon, what)
}

/// [`upgrade_load`] from a structure's parts.
pub fn upgrade_load_for(kind: StructKind, len: f32, level: u8, addon: Addon, what: UpKind) -> f32 {
    let (mut k, mut lines, mut add) = (kind, 1 + level, addon);
    match what {
        UpKind::Level => lines += 1,
        UpKind::Addon(a) => add = a,
        UpKind::Tier => k = crate::upgrades::tier_up(kind).unwrap_or(kind),
        UpKind::Speed => {}
    }
    (load_of(k, len, lines, add, 0) - load_of(kind, len, 1 + level, addon, 0)).max(0.0)
}

impl World {
    /// Whether power is unlimited now.
    pub fn free_power(&self) -> bool {
        self.debug || !self.power.metered
    }

    /// The generator that can be built at the landing site.
    pub fn site_generator(&self) -> Option<StructKind> {
        let site = self.map.sites.get(self.landed?)?;
        Some(site.style.generator())
    }

    /// Recounts supply and reserved load from the structures.
    pub fn count_power(&mut self) {
        let (mut supply, mut used) = (0.0, 0.0);
        for s in self.structures.iter().flatten() {
            if s.side != self.side {
                continue;
            }
            if s.eco.built {
                supply += s.kind.power_output();
            }
            used += load(s) + s.upgrade.map_or(0.0, |u| upgrade_load(s, u.what));
        }
        self.power.supply = supply;
        self.power.used = used;
    }

    /// Shares the supply out over the tiers. Runs once a tick.
    pub(crate) fn power_step(&mut self) {
        self.count_power();
        let mut share = [1.0; TIERS];
        if !self.free_power() {
            let mut need = [0.0f32; TIERS];
            for s in self.structures.iter().flatten() {
                if s.side != self.side || !s.eco.built {
                    continue;
                }
                need[tier(s.kind) as usize] += load(s);
            }
            let mut left = self.power.supply;
            for (sh, n) in share.iter_mut().zip(need) {
                if n > 0.0 {
                    *sh = (left / n).clamp(0.0, 1.0);
                    left = (left - n).max(0.0);
                }
            }
        }
        // Belt speeds are recomputed when their share changes; steps of 5%
        // keep that rare.
        let c = Tier::Conveyor as usize;
        share[c] = (share[c] * 20.0).floor() / 20.0;
        if share[c] != self.power.share[c] {
            self.mods_dirty = true;
        }
        self.power.share = share;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::economy::{Status, BELT_SPEED, ITEM_GAP};
    use crate::map::SiteStyle;
    use crate::math::V2;
    use crate::structures::PlaceError;
    use crate::tick::step;

    fn landed() -> World {
        let mut w = World::flat(5);
        w.apply(&Command::Land(0));
        w.bank.ore = 9000.0;
        w.bank.crystals = 5000.0;
        step(&mut w);
        w
    }

    fn find(w: &World, kind: StructKind) -> u32 {
        w.structures
            .iter()
            .flatten()
            .find(|s| s.kind == kind)
            .map(|s| s.id)
            .expect("kind is there")
    }

    /// Lancers in a row until one is refused; how many went down.
    fn fill(w: &mut World) -> (usize, PlaceError) {
        for k in 0..40 {
            let p = V2::new(-60.0 + 6.0 * k as f32, 60.0);
            if let Err(e) = w.place(StructKind::Lancer, p, p, 0.0) {
                return (k, e);
            }
        }
        panic!("no limit");
    }

    #[test]
    fn the_colony_lands_with_a_reactor_and_spare_power() {
        let w = landed();
        let p = w.power;
        assert!(p.metered);
        assert_eq!(p.supply, StructKind::Reactor.power_output());
        assert!(p.used > 10.0 && p.used < p.supply * 0.6, "{p:?}");
        assert_eq!(p.share, [1.0; TIERS]);
    }

    #[test]
    fn placing_stops_at_the_supply_until_a_generator_is_built() {
        let mut w = landed();
        let (n, e) = fill(&mut w);
        assert!(n >= 2);
        assert_eq!(e, PlaceError::NoPower);
        // Things without a load, and conveyors, still go down.
        let (a, b) = (V2::new(-60.0, -60.0), V2::new(-40.0, -60.0));
        w.place(StructKind::Wall, a, b, 0.0).unwrap();
        // So does a generator; its power counts once it is built.
        let g = V2::new(-60.0, -40.0);
        let id = w.place(StructKind::SolarArray, g, g, 0.0).unwrap();
        w.count_power();
        let before = w.power.supply;
        let p = V2::new(-60.0, 80.0);
        assert_eq!(
            w.place(StructKind::Lancer, p, p, 0.0),
            Err(PlaceError::NoPower)
        );
        w.structures[id as usize].as_mut().unwrap().finish();
        w.place(StructKind::Lancer, p, p, 0.0).unwrap();
        assert!(w.power.supply > before);
    }

    #[test]
    fn only_the_sites_own_generator_can_be_built() {
        let mut w = landed();
        assert_eq!(w.site_generator(), Some(StructKind::SolarArray));
        let p = V2::new(-60.0, -40.0);
        for k in [StructKind::WindTurbine, StructKind::Reactor] {
            assert_eq!(w.place(k, p, p, 0.0), Err(PlaceError::WrongSite));
        }
        // Every kind of generator is some site's.
        let styles = [
            SiteStyle::Canyon,
            SiteStyle::Plain,
            SiteStyle::Ridge,
            SiteStyle::Broken,
        ];
        for k in StructKind::ALL.into_iter().filter(|k| k.is_generator()) {
            assert!(styles.iter().any(|s| s.generator() == k), "{k:?}");
        }
    }

    #[test]
    fn a_shortage_takes_conveyors_first_then_production_then_defenses() {
        let mut w = landed();
        let l = V2::new(-30.0, 30.0);
        let lancer = w.place_built(StructKind::Lancer, l, l, 0.0).unwrap();
        step(&mut w);
        let belt = find(&w, StructKind::Conveyor);
        let speed = |w: &World| {
            let b = w.structure(belt).unwrap().eco.belt.clone().unwrap();
            (b.speed, b.gap)
        };
        let full = speed(&w);
        assert!((full.0 - BELT_SPEED * BELT_POWERED_SPEED).abs() < 1e-4);
        assert!((full.1 - ITEM_GAP * BELT_POWERED_GAP).abs() < 1e-4);
        // One solar array in place of the reactor: enough for the defenses
        // (one lancer, two machine guns) only.
        let r = find(&w, StructKind::Reactor);
        w.remove_structure(r, true);
        let g = V2::new(-60.0, -40.0);
        let solar = w.place_built(StructKind::SolarArray, g, g, 0.0).unwrap();
        step(&mut w);
        let s = w.power.share;
        assert_eq!(s[0], 1.0, "{s:?}");
        assert!(s[1] < 0.2 && s[2] == 0.0, "{s:?}");
        assert_eq!(speed(&w), (BELT_SPEED, ITEM_GAP));
        let drill = find(&w, StructKind::DrillLarge);
        assert_eq!(w.structure(drill).unwrap().eco.status, Status::NoPower);
        assert_eq!(w.structure(lancer).unwrap().eco.status, Status::Ok);
        // Nothing left: the lancer goes silent too, machine guns do not.
        w.remove_structure(solar, true);
        step(&mut w);
        assert_eq!(w.power.share, [0.0; TIERS]);
        assert_eq!(w.structure(lancer).unwrap().eco.status, Status::NoPower);
        let shots = |w: &mut World, weapon| {
            let mut n = 0;
            for _ in 0..100 {
                w.spawn_group(crate::kinds::UnitKind::Drone, V2::new(20.0, 20.0), 2, 2.0);
                step(w);
                n += w
                    .events
                    .iter()
                    .filter(
                        |e| matches!(e, crate::world::Event::Shot { weapon: x, .. } if *x == weapon),
                    )
                    .count();
            }
            n
        };
        assert_eq!(shots(&mut w, crate::weapons::WeaponKind::Lancer), 0);
        assert!(shots(&mut w, crate::weapons::WeaponKind::MachineGun) > 0);
        // Debug mode has unlimited power.
        w.apply(&Command::Debug(true));
        step(&mut w);
        assert_eq!(w.power.share, [1.0; TIERS]);
        assert!(shots(&mut w, crate::weapons::WeaponKind::Lancer) > 0);
    }

    #[test]
    fn upgrades_that_add_load_need_power_too() {
        let mut w = landed();
        let belt = find(&w, StructKind::Conveyor);
        let mg = find(&w, StructKind::MachineGun);
        let tier = |w: &World| upgrade_load(w.structure(mg).unwrap(), UpKind::Tier);
        assert!(tier(&w) > 0.0);
        let s = w.structure(belt).unwrap();
        let more = upgrade_load(s, UpKind::Level);
        assert!((more - load(s)).abs() < 1e-5);
        assert_eq!(upgrade_load(s, UpKind::Speed), 0.0);
        // No room left for the Gatling's extra load.
        w.power.supply = 0.0;
        let r = find(&w, StructKind::Reactor);
        w.remove_structure(r, true);
        w.order_upgrade(mg, UpKind::Tier);
        assert!(w.structure(mg).unwrap().upgrade.is_none());
        // A turret level adds none, so it is allowed.
        w.order_upgrade(mg, UpKind::Level);
        assert!(w.structure(mg).unwrap().upgrade.is_some());
        // A conveyor line is allowed: conveyors run without power.
        w.order_upgrade(belt, UpKind::Level);
        assert!(w.structure(belt).unwrap().upgrade.is_some());
    }

    #[test]
    fn every_site_lands_with_its_reactor() {
        use crate::biome::Biome;
        // Water and craters of every biome stay clear of the reactor.
        for biome in [
            Biome::Cratered,
            Biome::TemperateForest,
            Biome::Rainforest,
            Biome::Desert,
            Biome::Tundra,
            Biome::Glacier,
        ] {
            for seed in [1u64, 2, 3, 42, 777] {
                let mut m = crate::mission::Mission::seeded(seed);
                m.biome = Some(biome);
                for site in 0..4 {
                    let mut w = World::from_mission(&m);
                    w.land(site);
                    w.count_power();
                    assert!(
                        w.power.supply >= StructKind::Reactor.power_output(),
                        "{biome:?} seed {seed} site {site}"
                    );
                }
            }
        }
    }
}
