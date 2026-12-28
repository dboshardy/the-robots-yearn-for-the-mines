//! How a battle is won: extraction (hold the ore target), conquest (destroy
//! every Hive nest) or stability (hold several waves in a row with few
//! losses while ammunition production keeps up with use).
//!
//! Nests are Hive units of kind [`UnitKind::Nest`] placed on the spawn
//! nodes at landing. A destroyed nest's node stops spawning.

use crate::economy::{P_AMMO_MADE, P_AMMO_USED};
use crate::kinds::UnitKind;
use crate::units::UnitId;
use crate::world::{Event, World};

/// Waves in a row the colony must hold for a stability victory.
pub const STABLE_WAVES: u32 = 5;
/// Most structures (conveyors not counted) the colony may lose during one
/// wave and still count it as held.
pub const STABLE_LOSSES: u32 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Victory {
    #[default]
    None = 0,
    Extraction = 1,
    Conquest = 2,
    Stability = 3,
}

impl Victory {
    pub fn name(self) -> &'static str {
        match self {
            Victory::None => "none",
            Victory::Extraction => "extraction",
            Victory::Conquest => "conquest",
            Victory::Stability => "stability",
        }
    }
}

/// Progress toward a stability victory. The nests' waves count together: a
/// wave is one round, every standing nest's n-th wave. It ends when each
/// nest has launched its part and the sentry has scored them all (all units
/// gone, or the timeout). It is held if the structures lost and the
/// ammunition made and fired since the last ended wave pass the test; a
/// failed wave resets the streak.
#[derive(Clone, Debug, Default)]
pub struct Stability {
    pub streak: u32,
    /// Last round that ended.
    pub round: u32,
    /// Counters at the end of the last ended wave.
    pub lost_mark: u32,
    pub made_mark: f32,
    pub used_mark: f32,
    /// Why the last wave did not count, if it did not: 1 losses, 2
    /// ammunition, 3 both.
    pub last_fail: u8,
}

impl World {
    /// Puts a nest on every spawn node (at landing).
    pub(crate) fn place_nests(&mut self) {
        self.nests.clear();
        let spots: Vec<_> = self.spawner.nodes.iter().map(|n| n.pos).collect();
        for p in spots {
            let before = self.units.len();
            self.spawn_group(UnitKind::Nest, p, 1, 0.0);
            if let Some(&id) = self.units.id.get(before) {
                self.nests.push(id);
            }
        }
        self.nests_total = self.nests.len() as u32;
        self.nest_spots = self.spawner.nodes.iter().map(|n| n.pos).collect();
    }

    /// Every nest spot as (x, z, HP fraction); 0 HP once destroyed.
    pub fn nest_states(&self) -> Vec<[f32; 3]> {
        self.nest_spots
            .iter()
            .map(|p| {
                let hp = self
                    .nests
                    .iter()
                    .filter_map(|id| self.units.index_of(*id))
                    .find(|&i| self.units.pos[i].dist(*p) < 1.0)
                    .map_or(0.0, |i| {
                        (self.units.hp[i] / crate::kinds::UnitKind::Nest.stats().max_hp).max(0.0)
                    });
                [p.x, p.y, hp]
            })
            .collect()
    }

    /// Nests still standing.
    pub fn nests_left(&self) -> u32 {
        self.nests.len() as u32
    }

    /// Structures lost since the last ended wave, and whether ammunition
    /// made since then covers what was fired.
    pub fn stability_window(&self) -> (u32, bool) {
        let s = &self.stability;
        let made = self.prod.total[P_AMMO_MADE] - s.made_mark;
        let used = self.prod.total[P_AMMO_USED] - s.used_mark;
        (self.structures_lost - s.lost_mark, made >= used)
    }

    /// Drops destroyed nests and their spawn nodes, then checks conquest
    /// and stability. Serial, after deaths.
    pub(crate) fn victory_step(&mut self) {
        let mut k = 0;
        while k < self.nests.len() {
            let id: UnitId = self.nests[k];
            if self.units.index_of(id).is_none() {
                self.nests.remove(k);
                if k < self.spawner.nodes.len() {
                    let n = self.spawner.nodes.remove(k);
                    let y = self.terrain.height_at(n.pos);
                    self.events.push(Event::NestDestroyed {
                        at: [n.pos.x, y, n.pos.y],
                        left: self.nests.len() as u32,
                    });
                }
            } else {
                k += 1;
            }
        }
        if self.landed.is_none() || self.defeated || self.debug {
            return;
        }
        if self.nests_total > 0 && self.nests.is_empty() && self.victory == Victory::None {
            self.win(Victory::Conquest);
        }
        // Stability: look at each round that has ended since.
        while self.round_over(self.stability.round + 1) {
            self.stability.round += 1;
            if !self.sentry.take_round(self.stability.round) {
                // Nothing was launched.
                continue;
            }
            let (lost, ammo_ok) = self.stability_window();
            let held = lost <= crate::tuning::get().stable_losses && ammo_ok;
            let s = &mut self.stability;
            s.last_fail =
                u8::from(lost > crate::tuning::get().stable_losses) + 2 * u8::from(!ammo_ok);
            s.streak = if held { s.streak + 1 } else { 0 };
            s.lost_mark = self.structures_lost;
            s.made_mark = self.prod.total[P_AMMO_MADE];
            s.used_mark = self.prod.total[P_AMMO_USED];
            if s.streak >= crate::tuning::get().stable_waves && self.victory == Victory::None {
                self.win(Victory::Stability);
            }
        }
    }

    /// Whether every standing nest has launched its wave number `round` and
    /// all of those are over.
    fn round_over(&self, round: u32) -> bool {
        let nodes = &self.spawner.nodes;
        !nodes.is_empty()
            && nodes.iter().all(|n| n.waves_sent >= round)
            && !self.sentry.fighting(round)
    }

    /// Records the first victory; later ones do not replace it.
    pub(crate) fn win(&mut self, how: Victory) {
        if self.victory == Victory::None {
            self.victory = how;
        }
        self.won = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::Team;
    use crate::tick::step;
    use crate::TICK_HZ;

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
    fn landing_puts_a_nest_on_every_spawn_node() {
        let w = landed();
        assert!(w.nests_total >= 2);
        assert_eq!(w.nests.len(), w.spawner.nodes.len());
        for (id, n) in w.nests.iter().zip(&w.spawner.nodes) {
            let i = w.units.index_of(*id).unwrap();
            assert_eq!(w.units.kind[i], UnitKind::Nest);
            assert_eq!(w.units.team[i], Team::Hive);
            assert!(w.units.pos[i].dist(n.pos) < 0.5);
        }
    }

    #[test]
    fn nests_stand_still_and_killing_one_stops_its_node() {
        let mut w = landed();
        let first = w.nests[0];
        let i = w.units.index_of(first).unwrap();
        let at = w.units.pos[i];
        run(&mut w, 5.0);
        let i = w.units.index_of(first).unwrap();
        assert!(w.units.pos[i].dist(at) < 0.01);
        let nodes = w.spawner.nodes.len();
        let gone = w.spawner.nodes[0].pos;
        w.units.hp[i] = 0.0;
        run(&mut w, 0.1);
        assert_eq!(w.spawner.nodes.len(), nodes - 1);
        assert!(w.spawner.nodes.iter().all(|n| n.pos != gone));
        assert_eq!(w.nests.len(), nodes - 1);
        assert!(!w.won);
    }

    #[test]
    fn guns_in_range_shell_a_nest() {
        let mut w = landed();
        w.infinite_ammo = true;
        let id = w.nests[0];
        let i = w.units.index_of(id).unwrap();
        let nest = w.units.pos[i];
        let at = nest + (w.core_pos - nest).norm() * 40.0;
        let m = w
            .place_built(crate::structures::StructKind::Mortar, at, at, 0.0)
            .unwrap();
        assert!(w.structure(m).is_some());
        run(&mut w, 20.0);
        let i = w.units.index_of(id).unwrap();
        assert!(
            w.units.hp[i] < crate::kinds::UnitKind::Nest.stats().max_hp,
            "{}",
            w.units.hp[i]
        );
    }

    #[test]
    fn destroying_every_nest_wins_by_conquest() {
        let mut w = landed();
        for &id in &w.nests.clone() {
            let i = w.units.index_of(id).unwrap();
            w.units.hp[i] = 0.0;
        }
        run(&mut w, 0.1);
        assert!(w.won);
        assert_eq!(w.victory, Victory::Conquest);
        assert!(w.spawner.nodes.is_empty());
    }

    #[test]
    fn the_console_hive_kill_spares_nests() {
        let mut w = landed();
        let n = w.nests.len();
        w.apply(&Command::KillTeam(Team::Hive));
        run(&mut w, 0.1);
        assert_eq!(w.nests.len(), n);
        assert!(!w.won);
    }

    /// Ends one round: every nest's next wave is launched and over.
    fn end_round(w: &mut World) {
        for n in &mut w.spawner.nodes {
            n.waves_sent += 1;
            w.sentry.score_round(n.waves_sent);
        }
        run(w, 0.05);
    }

    #[test]
    fn the_nests_waves_count_together_as_one() {
        let mut w = landed();
        let nests = w.spawner.nodes.len();
        assert!(nests >= 2);
        for k in 0..nests {
            assert_eq!(w.stability.streak, 0);
            w.spawner.nodes[k].waves_sent = 1;
            w.sentry.score_round(1);
            run(&mut w, 0.05);
        }
        assert_eq!(w.stability.streak, 1);
        // Launched by every nest, but one wave is still being fought.
        for n in &mut w.spawner.nodes {
            n.waves_sent = 2;
        }
        w.sentry.score_round(2);
        let id = w.sentry.open(100.0, w.tick, 2);
        w.sentry.add_units(id, 1);
        run(&mut w, 0.05);
        assert_eq!(w.stability.streak, 1);
        w.sentry.unit_gone(id, 50.0);
        run(&mut w, 0.05);
        assert_eq!(w.stability.streak, 2);
    }

    #[test]
    fn five_held_waves_in_a_row_win_by_stability() {
        let mut w = landed();
        // Ammunition made keeps up; no losses.
        for k in 0..crate::tuning::get().stable_waves {
            w.prod.add(P_AMMO_MADE, 100.0);
            w.prod.add(P_AMMO_USED, 50.0);
            end_round(&mut w);
            assert_eq!(w.stability.streak, k + 1);
        }
        assert_eq!(w.victory, Victory::Stability);
    }

    #[test]
    fn losses_or_short_ammunition_reset_the_streak() {
        let mut w = landed();
        end_round(&mut w);
        end_round(&mut w);
        assert_eq!(w.stability.streak, 2);
        // More rounds fired than made.
        w.prod.add(P_AMMO_USED, 10.0);
        end_round(&mut w);
        assert_eq!(w.stability.streak, 0);
        assert_eq!(w.stability.last_fail, 2);
        // Too many structures lost.
        w.structures_lost += crate::tuning::get().stable_losses + 1;
        end_round(&mut w);
        assert_eq!(w.stability.streak, 0);
        assert_eq!(w.stability.last_fail, 1);
        w.structures_lost += crate::tuning::get().stable_losses;
        end_round(&mut w);
        assert_eq!(w.stability.streak, 1);
        assert!(!w.won);
    }
}
