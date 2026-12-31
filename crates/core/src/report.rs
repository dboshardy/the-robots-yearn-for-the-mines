//! The battle report: what the end-of-battle screen shows. Resource curves
//! sampled every [`SAMPLE_S`] seconds from landing, Hive kills per weapon,
//! Colony units lost per kind, structures lost per sector, and the wave
//! reached.

use crate::economy::{P_AMMO_MADE, P_AMMO_USED, P_ORE};
use crate::kinds::{Team, UnitKind};
use crate::math::V2;
use crate::structures::StructKind;
use crate::weapons::WeaponKind;
use crate::world::World;
use crate::TICK_HZ;

/// Seconds between samples.
pub const SAMPLE_S: u32 = 10;
/// Samples kept; past this, every other sample is dropped and the spacing
/// doubles.
pub const MAX_SAMPLES: usize = 720;
/// Compass sectors around the Core, east first, clockwise on screen
/// (east, south-east, south, ...; north is -z).
pub const SECTORS: usize = 8;

/// One point on the resource curves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Seconds since landing.
    pub t: f32,
    pub ore: f32,
    pub crystals: f32,
    /// Ammunition in guns' magazines, rounds.
    pub ammo: f32,
    /// Ore mined, rounds made and rounds fired over the last minute.
    pub mined: f32,
    pub made: f32,
    pub fired: f32,
    pub colony: u32,
    pub hive: u32,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub samples: Vec<Sample>,
    /// Seconds between kept samples (doubles when the list is thinned).
    pub every_s: u32,
    /// Hive units killed, per weapon (`WeaponKind as usize`).
    pub kills: [u32; WeaponKind::COUNT],
    /// Hive units killed, per kind.
    pub hive_killed: [u32; UnitKind::COUNT],
    /// Colony units lost, per kind.
    pub colony_lost: [u32; UnitKind::COUNT],
    /// Structures destroyed per sector (see [`SECTORS`]), conveyors apart.
    pub lost_by_sector: [u32; SECTORS],
    pub belts_lost_by_sector: [u32; SECTORS],
    /// Highest wave number any node reached.
    pub wave: u32,
    /// Tick of landing, and of the end (the player left, or defeat).
    pub start_tick: Option<u64>,
    pub end_tick: Option<u64>,
    next_sample: u64,
}

/// Sector of a point around `core`: 0 east, then clockwise as seen from
/// above with north at -z (1 south-east, 2 south, ...).
pub fn sector(core: V2, p: V2) -> usize {
    let d = p - core;
    let a = d.y.atan2(d.x);
    let step = std::f32::consts::TAU / SECTORS as f32;
    ((a / step).round() as i32).rem_euclid(SECTORS as i32) as usize
}

pub fn sector_name(k: usize) -> &'static str {
    [
        "east",
        "south-east",
        "south",
        "south-west",
        "west",
        "north-west",
        "north",
        "north-east",
    ][k % SECTORS]
}

impl World {
    /// A unit died: count it. `weapon` is what killed it.
    pub(crate) fn report_death(&mut self, kind: UnitKind, team: Team, weapon: WeaponKind) {
        if self.landed.is_none() {
            return;
        }
        let r = &mut self.report;
        match team {
            Team::Hive => {
                if kind != UnitKind::Nest || weapon != WeaponKind::Claws {
                    r.kills[weapon as usize] += 1;
                }
                r.hive_killed[kind as usize] += 1;
            }
            Team::Colony => r.colony_lost[kind as usize] += 1,
        }
    }

    /// A structure was destroyed by the Hive.
    pub(crate) fn report_lost(&mut self, kind: StructKind, at: V2) {
        if self.landed.is_none() {
            return;
        }
        let k = sector(self.core_pos, at);
        if kind == StructKind::Conveyor {
            self.report.belts_lost_by_sector[k] += 1;
        } else {
            self.report.lost_by_sector[k] += 1;
        }
    }

    /// Samples the curves and notes the wave and the end. Serial, once a
    /// tick.
    pub(crate) fn report_step(&mut self) {
        if self.landed.is_none() {
            return;
        }
        let tick = self.tick;
        let r = &mut self.report;
        if r.start_tick.is_none() {
            r.start_tick = Some(tick);
            r.every_s = SAMPLE_S;
            r.next_sample = tick;
        }
        let wave = self
            .spawner
            .nodes
            .iter()
            .map(|n| n.waves_sent)
            .max()
            .unwrap_or(0);
        r.wave = r.wave.max(wave);
        // One last sample at the end, then no more.
        let ending = r.end_tick.is_none() && (self.settled.is_some() || self.defeated);
        if ending {
            r.end_tick = Some(tick);
        }
        if !ending && (tick < r.next_sample || r.end_tick.is_some()) {
            return;
        }
        // Debug mode fills the store and the guns: no samples while it is on.
        if self.debug && !ending {
            r.next_sample = tick + (r.every_s * TICK_HZ) as u64;
            return;
        }
        r.next_sample = tick + (r.every_s * TICK_HZ) as u64;
        let start = r.start_tick.unwrap_or(0);
        let minute = self.prod.last_minute();
        let (ammo, _) = self.ammo_totals();
        let s = Sample {
            t: (tick - start) as f32 / TICK_HZ as f32,
            ore: self.bank.ore,
            crystals: self.bank.crystals,
            ammo,
            mined: minute[P_ORE],
            made: minute[P_AMMO_MADE],
            fired: minute[P_AMMO_USED],
            colony: self.count_team(Team::Colony) as u32,
            hive: self.count_team(Team::Hive) as u32,
        };
        let r = &mut self.report;
        r.samples.push(s);
        if r.samples.len() > MAX_SAMPLES {
            // Keep every other sample, the newest included.
            let n = r.samples.len();
            let kept: Vec<Sample> = r
                .samples
                .iter()
                .enumerate()
                .filter(|(i, _)| (n - 1 - i).is_multiple_of(2))
                .map(|(_, s)| *s)
                .collect();
            r.samples = kept;
            r.every_s *= 2;
            r.next_sample = tick + (r.every_s * TICK_HZ) as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::tick::step;

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * TICK_HZ as f32) as usize {
            step(w);
        }
    }

    fn landed() -> World {
        let mut w = World::flat(11);
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        w
    }

    #[test]
    fn sectors_go_clockwise_from_east() {
        let c = V2::new(10.0, 10.0);
        assert_eq!(sector(c, c + V2::new(5.0, 0.0)), 0);
        assert_eq!(sector(c, c + V2::new(5.0, 5.0)), 1);
        assert_eq!(sector(c, c + V2::new(0.0, 5.0)), 2);
        assert_eq!(sector(c, c + V2::new(-5.0, 0.0)), 4);
        assert_eq!(sector(c, c + V2::new(0.0, -5.0)), 6);
        assert_eq!(sector(c, c + V2::new(5.0, -5.0)), 7);
        assert_eq!(sector_name(6), "north");
    }

    #[test]
    fn curves_are_sampled_every_ten_seconds_from_landing() {
        let mut w = landed();
        run(&mut w, 35.0);
        let r = &w.report;
        assert_eq!(r.samples.len(), 4, "{:?}", r.samples);
        assert_eq!(r.samples[0].t, 0.0);
        assert!((r.samples[3].t - 30.0).abs() < 0.01);
        assert!(r.samples[3].colony > 0);
        assert!(r.samples[3].mined > 0.0);
    }

    #[test]
    fn long_battles_thin_the_samples() {
        let mut w = landed();
        w.report.samples = vec![Sample::default(); MAX_SAMPLES];
        w.report.start_tick = Some(0);
        w.report.every_s = SAMPLE_S;
        run(&mut w, 0.1);
        assert!(w.report.samples.len() <= MAX_SAMPLES / 2 + 1);
        assert_eq!(w.report.every_s, SAMPLE_S * 2);
    }

    #[test]
    fn kills_losses_and_sectors_are_counted() {
        let mut w = landed();
        let c = w.core_pos;
        // Drones killed by a machine gun next to the base.
        let mg = w
            .structures
            .iter()
            .flatten()
            .find(|s| s.kind == StructKind::MachineGun)
            .map(|s| s.pos)
            .unwrap();
        w.spawn_group(UnitKind::Drone, mg + (mg - c).norm() * 20.0, 10, 2.0);
        run(&mut w, 15.0);
        let r = &w.report;
        assert!(
            r.hive_killed[UnitKind::Drone as usize] >= 10,
            "{:?}",
            r.hive_killed
        );
        let by_weapons: u32 = r.kills.iter().sum();
        assert!(by_weapons >= 10);
        // A structure destroyed east of the Core.
        let at = c + V2::new(30.0, 0.0);
        let id = w
            .place_built(StructKind::Hub, at, at, 0.0)
            .expect("hub placed");
        w.structures[id as usize].as_mut().unwrap().hp = 0.0;
        run(&mut w, 0.1);
        assert_eq!(w.report.lost_by_sector[0], 1);
        // A Colony unit lost.
        let i = (0..w.units.len())
            .find(|&i| w.units.kind[i] == UnitKind::Walker)
            .unwrap();
        w.units.hp[i] = 0.0;
        run(&mut w, 0.1);
        assert_eq!(w.report.colony_lost[UnitKind::Walker as usize], 1);
    }

    #[test]
    fn the_end_is_noted_and_sampling_stops() {
        let mut w = landed();
        run(&mut w, 1.0);
        w.defeated = true;
        run(&mut w, 0.1);
        let end = w.report.end_tick.expect("end noted");
        // The sample taken at the end.
        let t = w.report.samples.last().unwrap().t;
        assert!(t > 0.9 && t < 1.15, "{t}");
        let n = w.report.samples.len();
        run(&mut w, 30.0);
        assert_eq!(w.report.end_tick, Some(end));
        assert_eq!(w.report.samples.len(), n);
    }
}
