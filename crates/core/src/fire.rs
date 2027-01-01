//! Ammunition effects on landing, the flamethrower's stream, and fire on
//! Hive units.
//!
//! Fire: a Hive unit set alight burns for `BURN_S` seconds, taking
//! [`WeaponKind::Fire`] damage per second. Twice a second each burning unit
//! may set Hive units touching it alight (`SPREAD_CHANCE`), so fire runs
//! through a dense swarm, up to `MAX_HOPS` units away from where it was
//! set. After burning a unit is scorched and cannot catch
//! fire again for `SCORCH_S` seconds, so fire burns out. Ascendant units do
//! not burn.

use crate::kinds::Team;
use crate::math::{hash_unit, point_segment};
use crate::weapons::{
    Ammo, Projectile, WeaponKind, BLAST_AROUND, BLAST_HIT, CHAIN_BEHIND, CHAIN_EXTRA, CHAIN_HIT,
    CHAIN_REACH, FLAME_PAST, FLAME_WIDTH, INCENDIARY_HIT, INCENDIARY_RADIUS,
};
use crate::world::{Event, World};
use crate::TICK_DT;

/// Seconds a unit burns.
pub const BURN_S: f32 = 4.0;
/// Seconds after burning before a unit can catch fire again.
pub const SCORCH_S: f32 = 6.0;
/// Fire spreads to units within this distance of a burning unit's edge.
pub const SPREAD_GAP: f32 = 0.6;
/// Chance per check (every `SPREAD_EVERY` ticks) that a touching unit
/// catches.
pub const SPREAD_CHANCE: f32 = 0.25;
pub const SPREAD_EVERY: u64 = 10;
/// Fire passes from unit to unit at most this many times from where it was
/// set, so one fire stays a patch of a few meters.
pub const MAX_HOPS: u8 = 2;
/// Burning units reported to the front end every this many ticks, at most
/// this many each time.
pub const FLAME_EVERY: u64 = 3;
pub const MAX_FLAME_EVENTS: usize = 400;

impl World {
    /// Sets Hive unit `i` alight unless it is burning, scorched, or
    /// Ascendant.
    pub fn ignite(&mut self, i: usize) {
        self.ignite_hop(i, 0);
    }

    fn ignite_hop(&mut self, i: usize, hops: u8) {
        let u = &mut self.units;
        if i < u.len() && u.team[i] == Team::Hive && !u.kind[i].is_ascendant() && u.burn[i] == 0.0 {
            u.burn[i] = BURN_S;
            u.burn_hops[i] = hops;
        }
    }

    /// Units `side` fights within `r` meters of `p`, nearest first.
    fn foes_near(&self, side: u8, p: crate::math::V2, r: f32) -> Vec<usize> {
        let u = &self.units;
        let mut out = Vec::new();
        self.grid.for_each_near(p, r + 1.0, |j| {
            let j = j as usize;
            if j < u.len() && u.side[j] != side && u.pos[j].dist(p) <= r {
                out.push(j);
            }
        });
        out.sort_by(|a, b| {
            u.pos[*a]
                .dist(p)
                .total_cmp(&u.pos[*b].dist(p))
                .then(a.cmp(b))
        });
        out
    }

    /// A round of a miner's reaching unit `j`, with its ammunition.
    pub(crate) fn round_lands(&mut self, j: usize, p: &Projectile) {
        let at = self.units.pos[j];
        match p.ammo {
            Ammo::Standard => self.units.hurt(j, p.damage, p.weapon),
            Ammo::Chain => {
                self.units.hurt(j, p.damage * CHAIN_HIT, p.weapon);
                // On through the next ones behind it.
                let dir = (p.to - p.from).norm();
                let behind: Vec<usize> = self
                    .foes_near(p.side, at, CHAIN_REACH)
                    .into_iter()
                    .filter(|&k| k != j && (self.units.pos[k] - at).dot(dir) > 0.0)
                    .take(CHAIN_EXTRA)
                    .collect();
                for k in behind {
                    self.units.hurt(k, p.damage * CHAIN_BEHIND, p.weapon);
                }
            }
            Ammo::Exploding => {
                let r = WeaponKind::Blast.stats().splash;
                for k in self.foes_near(p.side, at, r) {
                    let share = if k == j { BLAST_HIT } else { BLAST_AROUND };
                    self.units.hurt(k, p.damage * share, WeaponKind::Blast);
                }
                let y = self.terrain.height_at(at) + 0.6;
                self.events.push(Event::Impact {
                    weapon: WeaponKind::Blast,
                    at: [at.x, y, at.y],
                });
            }
            Ammo::Incendiary => {
                self.units.hurt(j, p.damage * INCENDIARY_HIT, p.weapon);
                for k in self.foes_near(p.side, at, INCENDIARY_RADIUS) {
                    self.ignite(k);
                }
            }
        }
    }

    /// The flamethrower's stream: everything within `FLAME_WIDTH` of its
    /// line, out to `FLAME_PAST` beyond the aim point, is hurt and set alight.
    pub(crate) fn flame_lands(&mut self, p: &Projectile) {
        let dir = (p.to - p.from).norm();
        let end = p.to + dir * FLAME_PAST;
        let mid = p.from.lerp(end, 0.5);
        let reach = p.from.dist(end) * 0.5 + FLAME_WIDTH;
        let u = &self.units;
        let mut hit = Vec::new();
        self.grid.for_each_near(mid, reach + 1.0, |j| {
            let j = j as usize;
            if j < u.len()
                && u.side[j] != p.side
                && point_segment(u.pos[j], p.from, end).0 <= FLAME_WIDTH + u.kind[j].stats().radius
            {
                hit.push(j);
            }
        });
        hit.sort_unstable();
        for j in hit {
            self.units.hurt(j, p.damage, WeaponKind::Flame);
            self.ignite(j);
        }
    }

    /// Burning units take damage, spread fire, and burn out. Serial, after
    /// rounds land.
    pub(crate) fn fire_step(&mut self) {
        let dps = WeaponKind::Fire.stats().damage;
        let spread = self.tick.is_multiple_of(SPREAD_EVERY);
        let report = self.tick.is_multiple_of(FLAME_EVERY);
        let mut catch = Vec::new();
        let mut flames = 0;
        for i in 0..self.units.len() {
            let b = self.units.burn[i];
            if b < 0.0 {
                self.units.burn[i] = (b + TICK_DT).min(0.0);
                continue;
            }
            if b == 0.0 {
                continue;
            }
            self.units.hurt(i, dps * TICK_DT, WeaponKind::Fire);
            let left = b - TICK_DT;
            self.units.burn[i] = if left <= 0.0 { -SCORCH_S } else { left };
            let u = &self.units;
            let p = u.pos[i];
            let r = u.kind[i].stats().radius;
            if spread && u.burn_hops[i] < MAX_HOPS {
                let (seed, tick, id) = (self.seed, self.tick, u.id[i].to_bits());
                let hops = u.burn_hops[i] + 1;
                self.grid.for_each_near(p, r + SPREAD_GAP + 2.5, |j| {
                    let j = j as usize;
                    if j < u.len()
                        && j != i
                        && u.team[j] == Team::Hive
                        && u.burn[j] == 0.0
                        && u.pos[j].dist(p) <= r + u.kind[j].stats().radius + SPREAD_GAP
                        && hash_unit(seed, tick, id ^ u.id[j].to_bits().rotate_left(17))
                            < SPREAD_CHANCE
                    {
                        catch.push((j, hops));
                    }
                });
            }
            if report && flames < MAX_FLAME_EVENTS && self.noticed(u.last_side[i], p) {
                flames += 1;
                let y = self.terrain.height_at(p);
                self.events.push(Event::Burning {
                    at: [p.x, y, p.y],
                    size: r,
                });
            }
        }
        catch.sort_unstable();
        catch.dedup_by_key(|c| c.0);
        for (j, hops) in catch {
            self.ignite_hop(j, hops);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::UnitKind;
    use crate::math::V2;
    use crate::structures::StructKind;

    fn burning(w: &World) -> usize {
        (0..w.units.len())
            .filter(|&i| w.units.burn[i] > 0.0)
            .count()
    }

    #[test]
    fn fire_spreads_through_a_dense_swarm_and_burns_out() {
        let mut w = World::flat(5);
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        w.spawn_group(UnitKind::Drone, V2::new(60.0, 0.0), 300, 12.0);
        let n = w.units.len();
        w.ignite(0);
        let mut peak = 0;
        for _ in 0..(40 * crate::TICK_HZ) {
            crate::tick::step(&mut w);
            peak = peak.max(burning(&w));
        }
        let burned = n - w.units.len();
        assert!(peak >= 5, "fire never spread (peak {peak})");
        assert!(burned >= 10, "only {burned} burned");
        assert!(burned < n / 2, "{burned} of {n} burned");
        assert_eq!(burning(&w), 0, "fire still burning after 40 s");
    }

    #[test]
    fn scorched_units_do_not_catch_again_and_ascendant_never_burns() {
        let mut w = World::flat(5);
        w.spawn_group(UnitKind::Warrior, V2::new(0.0, 0.0), 1, 0.0);
        w.spawn_group(UnitKind::Strider, V2::new(10.0, 0.0), 1, 0.0);
        w.ignite(0);
        w.ignite(1);
        assert_eq!(w.units.burn[0], BURN_S);
        assert_eq!(w.units.burn[1], 0.0);
        for _ in 0..((BURN_S * crate::TICK_HZ as f32) as usize + 1) {
            w.fire_step();
            w.tick += 1;
        }
        assert!(w.units.burn[0] < 0.0);
        assert_eq!(w.units.last_hit[0], WeaponKind::Fire);
        w.ignite(0);
        assert!(w.units.burn[0] < 0.0, "a scorched unit caught fire");
    }

    /// Hits a row of drones along +x with one round of `ammo` aimed at the
    /// first; returns the hp lost by each and whether each is burning.
    fn row_hit(ammo: Ammo) -> Vec<(f32, bool, WeaponKind)> {
        let mut w = World::flat(5);
        for k in 0..4 {
            w.spawn_group(
                UnitKind::Breacher,
                V2::new(10.0 + 1.5 * k as f32, 0.0),
                1,
                0.0,
            );
        }
        w.grid.rebuild(&w.units.pos);
        let full = UnitKind::Breacher.stats().max_hp;
        let p = Projectile {
            weapon: WeaponKind::Autocannon,
            from: V2::new(0.0, 0.0),
            from_y: 1.0,
            to: w.units.pos[0],
            target: w.units.id[0].to_bits(),
            structure: 0,
            side: crate::miners::PLAYER,
            t: 0.0,
            flight: 0.1,
            damage: 40.0,
            ammo,
        };
        w.round_lands(0, &p);
        (0..4)
            .map(|i| {
                (
                    full - w.units.hp[i],
                    w.units.burn[i] > 0.0,
                    w.units.last_hit[i],
                )
            })
            .collect()
    }

    #[test]
    fn each_ammunition_hits_differently() {
        let std = row_hit(Ammo::Standard);
        assert_eq!(std[0].0, 40.0);
        assert!(std[1..].iter().all(|h| h.0 == 0.0));

        let chain = row_hit(Ammo::Chain);
        assert_eq!(chain[0].0, 40.0 * CHAIN_HIT);
        assert_eq!(chain[1].0, 40.0 * CHAIN_BEHIND);
        assert_eq!(chain[2].0, 0.0, "beyond the chain's reach");

        let blast = row_hit(Ammo::Exploding);
        assert_eq!(blast[0].0, 40.0 * BLAST_HIT);
        assert_eq!(blast[1].0, 40.0 * BLAST_AROUND);
        assert_eq!(blast[0].2, WeaponKind::Blast);
        assert_eq!(blast[3].0, 0.0);

        let fire = row_hit(Ammo::Incendiary);
        assert_eq!(fire[0].0, 40.0 * INCENDIARY_HIT);
        assert!(fire[0].1 && !fire[2].1, "{fire:?}");
    }

    #[test]
    fn the_flamethrower_burns_a_line_deep() {
        let mut w = World::flat(5);
        // A column straight down the stream, and one unit off to the side.
        for k in 0..5 {
            w.spawn_group(UnitKind::Drone, V2::new(6.0 + 2.0 * k as f32, 0.0), 1, 0.0);
        }
        w.spawn_group(UnitKind::Drone, V2::new(8.0, 6.0), 1, 0.0);
        w.grid.rebuild(&w.units.pos);
        let p = Projectile {
            weapon: WeaponKind::Flame,
            from: V2::new(0.0, 0.0),
            from_y: 1.0,
            to: V2::new(10.0, 0.0),
            target: 0,
            structure: 0,
            side: crate::miners::PLAYER,
            t: 0.0,
            flight: 0.1,
            damage: 5.0,
            ammo: Ammo::Standard,
        };
        w.flame_lands(&p);
        assert_eq!(burning(&w), 5);
        assert_eq!(w.units.burn[5], 0.0);
    }

    #[test]
    fn a_second_barrel_doubles_the_autocannon_rate() {
        let shots = |double: bool| {
            let mut w = World::flat(5);
            w.infinite_ammo = true;
            let c = V2::new(0.0, 0.0);
            w.place_built(StructKind::Core, c, c, 0.0);
            let p = V2::new(10.0, 0.0);
            let id = w.place_built(StructKind::Autocannon, p, p, 0.0).unwrap();
            if double {
                w.structures[id as usize].as_mut().unwrap().speed_level = 1;
                w.mods_dirty = true;
            }
            w.spawn_group(UnitKind::Colossus, V2::new(30.0, 0.0), 1, 0.0);
            let mut n = 0;
            for _ in 0..(4 * crate::TICK_HZ) {
                crate::tick::step(&mut w);
                n += w
                    .events
                    .iter()
                    .filter(|e| {
                        matches!(e, Event::Shot { weapon, .. } if *weapon == WeaponKind::Autocannon)
                    })
                    .count();
            }
            n
        };
        let (one, two) = (shots(false), shots(true));
        assert!(two + 2 >= one * 2 && one > 3, "{one} vs {two}");
    }

    #[test]
    fn set_ammo_loads_only_guns_that_take_it() {
        let mut w = World::flat(5);
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        let p = V2::new(10.0, 0.0);
        let mg = w.place_built(StructKind::MachineGun, p, p, 0.0).unwrap();
        let p = V2::new(-10.0, 0.0);
        let mortar = w.place_built(StructKind::Mortar, p, p, 0.0).unwrap();
        for id in [mg, mortar] {
            w.apply(&Command::SetAmmo {
                id,
                ammo: Ammo::Incendiary,
            });
        }
        assert_eq!(w.structure(mg).unwrap().ammo, Ammo::Incendiary);
        assert_eq!(w.structure(mortar).unwrap().ammo, Ammo::Standard);
        assert_eq!(w.structure(mg).unwrap().rounds_per_shot(), 1.5);
    }

    #[test]
    fn test_gun_places_one_loaded_gun() {
        let mut w = World::flat(5);
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        w.apply(&Command::TestGun(StructKind::Gatling, Ammo::Exploding));
        let g: Vec<_> = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == StructKind::Gatling)
            .collect();
        assert_eq!(g.len(), 1);
        assert_eq!(g[0].ammo, Ammo::Exploding);
        assert!(g[0].eco.built && w.infinite_ammo);
    }
}
