//! How a battle is won: every Hive nest (or Ascendant gate) destroyed and the
//! map's ore quota held in the Core's store at the same moment, in either
//! order. A won battle goes on until the player leaves ([`World::leave`]) or
//! the Core falls. On leaving, the landlord takes the quota from the Core's
//! store and the player keeps the rest.
//!
//! Nests are enemy units of kind `Nest` (Hive) or `Gate` (Ascendant) placed
//! on the spawn nodes at landing. A destroyed nest's node stops spawning.

use crate::units::UnitId;
use crate::world::{Event, World};

/// What became of the ore in the Core's store when the player left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settlement {
    /// Ore the landlord took: the quota, or all there was if less.
    pub delivered: f32,
    /// Ore left for the player.
    pub kept: f32,
}

impl World {
    /// Ore this map has to deliver.
    pub fn quota(&self) -> f32 {
        self.mission
            .quota
            .unwrap_or_else(|| crate::tuning::get().map[self.mission.size as usize].quota)
    }

    /// Whether the player may leave now: any time after the battle is won.
    /// Ore can be spent after the quota was met, so the store may hold less.
    pub fn can_leave(&self) -> bool {
        self.won && !self.defeated && self.settled.is_none()
    }

    /// Ends a won battle and settles the ore. The world stands still from
    /// then on.
    pub(crate) fn leave(&mut self) {
        if !self.can_leave() {
            return;
        }
        let delivered = self.bank.ore.min(self.quota());
        self.settled = Some(Settlement {
            delivered,
            kept: self.bank.ore - delivered,
        });
        // The last sample and the end time.
        self.report_step();
    }

    /// Puts a nest on every spawn node (at landing).
    pub(crate) fn place_nests(&mut self) {
        self.nests.clear();
        let spots: Vec<_> = self.spawner.nodes.iter().map(|n| n.pos).collect();
        for p in spots {
            let before = self.units.len();
            self.spawn_group(self.spawner.config.race.nest(), p, 1, 0.0);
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
                        (self.units.hp[i] / self.units.kind[i].stats().max_hp).max(0.0)
                    });
                [p.x, p.y, hp]
            })
            .collect()
    }

    /// Nests still standing.
    pub fn nests_left(&self) -> u32 {
        self.nests.len() as u32
    }

    /// Drops destroyed nests and their spawn nodes. Serial, after deaths.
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
    }

    /// Wins once no nest stands and the store holds the quota. Runs before
    /// anything is spent in a tick.
    pub(crate) fn check_win(&mut self) {
        if self.landed.is_some()
            && !self.defeated
            && !self.debug
            && self.nests.is_empty()
            && self.bank.ore >= self.quota()
        {
            self.won = true;
        }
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

    fn raze_nests(w: &mut World) {
        for &id in &w.nests.clone() {
            let i = w.units.index_of(id).unwrap();
            w.units.hp[i] = 0.0;
        }
    }

    #[test]
    fn leaving_takes_the_quota_and_keeps_the_rest() {
        let mut w = landed();
        w.mission.quota = Some(5_000.0);
        w.bank.ore = 5_200.0;
        raze_nests(&mut w);
        w.apply(&Command::Leave);
        assert_eq!(w.settled, None, "not won yet");
        run(&mut w, 0.1);
        assert!(w.won);
        assert_eq!(w.report.end_tick, None, "still playing");
        w.bank.ore = 7_500.0;
        w.apply(&Command::Leave);
        let done = Settlement {
            delivered: 5_000.0,
            kept: 2_500.0,
        };
        assert_eq!(w.settled, Some(done));
        assert!(w.report.end_tick.is_some());
        // Nothing moves any more.
        let end = w.report.end_tick;
        run(&mut w, 1.0);
        w.apply(&Command::Leave);
        assert_eq!((w.bank.ore, w.settled), (7_500.0, Some(done)));
        assert_eq!(w.report.end_tick, end);
    }

    #[test]
    fn leaving_short_of_the_quota_keeps_nothing() {
        let mut w = landed();
        w.won = true;
        w.bank.ore = 300.0;
        w.apply(&Command::Leave);
        let s = w.settled.unwrap();
        assert_eq!((s.delivered, s.kept), (300.0, 0.0));
    }

    #[test]
    fn a_core_lost_after_the_quota_is_a_defeat() {
        let mut w = landed();
        w.bank.ore = w.quota();
        raze_nests(&mut w);
        run(&mut w, 0.1);
        assert!(w.can_leave());
        let core = w.core_id.unwrap();
        w.structures[core as usize].as_mut().unwrap().hp = 0.0;
        run(&mut w, 0.1);
        assert!(w.defeated && !w.can_leave());
        assert!(w.report.end_tick.is_some());
    }

    #[test]
    fn landing_puts_a_nest_on_every_spawn_node() {
        let w = landed();
        assert!(w.nests_total >= 2);
        assert_eq!(w.nests.len(), w.spawner.nodes.len());
        for (id, n) in w.nests.iter().zip(&w.spawner.nodes) {
            let i = w.units.index_of(*id).unwrap();
            assert_eq!(w.units.kind[i], crate::kinds::UnitKind::Nest);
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
    fn winning_takes_the_quota_and_every_nest_in_either_order() {
        // Nests first.
        let mut w = landed();
        raze_nests(&mut w);
        run(&mut w, 0.2);
        assert!(w.spawner.nodes.is_empty());
        assert!(!w.won, "the quota is still to meet");
        w.bank.ore = w.quota();
        run(&mut w, 0.1);
        assert!(w.won);
        // Quota first, one nest left standing at first.
        let mut w = landed();
        w.bank.ore = w.quota() * 2.0;
        run(&mut w, 0.1);
        assert!(!w.won, "the nests still stand");
        let last = *w.nests.last().unwrap();
        raze_nests(&mut w);
        let i = w.units.index_of(last).unwrap();
        w.units.hp[i] = 100.0;
        run(&mut w, 0.2);
        assert_eq!(w.nests.len(), 1);
        assert!(!w.won);
        raze_nests(&mut w);
        run(&mut w, 0.2);
        assert!(w.won);
        // Ore spent again before the last nest falls does not count.
        let mut w = landed();
        w.bank.ore = w.quota();
        run(&mut w, 0.1);
        w.bank.ore = 0.0;
        raze_nests(&mut w);
        run(&mut w, 0.2);
        assert!(!w.won);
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

    #[test]
    fn holding_out_against_the_hive_does_not_win() {
        let mut w = landed();
        // Twenty waves from every nest beaten: no losses, ammunition to spare.
        for _ in 0..20 {
            for k in 0..w.spawner.nodes.len() {
                w.spawner.nodes[k].waves_sent += 1;
                let id = w.sentry.open(100.0, w.tick);
                w.sentry.add_units(id, 1);
                w.sentry.unit_gone(id, 90.0);
            }
            w.prod.add(crate::economy::P_AMMO_MADE, 100.0);
            run(&mut w, 0.1);
        }
        assert!(w.sentry.scored >= 20);
        assert!(!w.won);
    }
}
