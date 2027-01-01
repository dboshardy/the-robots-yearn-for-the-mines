//! Which base the aliens go for.
//!
//! A wave goes to the Core nearest its nest by walking distance over open
//! ground, structures not counted, so walls never turn a wave away. At least
//! one nest always sends at the player. A wave fights whatever it meets on the way. When that Core falls, the units still alive
//! go on to the nearest one left. Waves sent at other miners are not scored
//! by the sentry.

use std::sync::Arc;

use rayon::prelude::*;

use crate::flow::{FlowField, UNREACHABLE};
use crate::kinds::Team;
use crate::math::V2;
use crate::miners::PLAYER;
use crate::spawner::SpawnNode;
use crate::structures::StructKind;
use crate::world::{World, CORE_STANDOFF};

/// The ways to one base: toward its Core, and toward its nearest wall cell
/// for Breachers (`None` without walls).
#[derive(Clone, Default)]
pub struct Ways {
    pub core: Option<Arc<FlowField>>,
    pub walls: Option<Arc<FlowField>>,
    /// Structures changed since.
    stale: bool,
}

impl World {
    /// The Core of side `k`, and where it stands or stood.
    pub(crate) fn core_of(&self, k: u8) -> (V2, Option<u32>) {
        match self.slot(k) {
            None => (self.core_pos, self.core_id),
            Some(i) => (self.bases[i].core_pos, self.bases[i].core_id),
        }
    }

    /// The field toward side `k`'s Core.
    pub(crate) fn way_to_core(&self, k: u8) -> &FlowField {
        let way = match k {
            PLAYER => None,
            k => self.ways.get(k as usize - 1).and_then(|w| w.core.as_ref()),
        };
        way.unwrap_or(&self.core_field)
    }

    /// The field toward side `k`'s walls, if it has any.
    pub(crate) fn way_to_walls(&self, k: u8) -> Option<&FlowField> {
        match k {
            PLAYER => self.wall_field.as_deref(),
            k => self.ways.get(k as usize - 1)?.walls.as_deref(),
        }
    }

    /// The field toward the wall cells of side `k`.
    pub(crate) fn wall_way(&self, k: u8) -> Option<Arc<FlowField>> {
        let walls: Vec<usize> = (0..self.cell_kind.len())
            .filter(|&c| self.cell_kind[c] == StructKind::Wall as u8)
            .filter(|&c| {
                let id = self.occupant[c].wrapping_sub(1);
                self.structure(id).map_or(PLAYER, |s| s.side) == k
            })
            .collect();
        (!walls.is_empty()).then(|| {
            Arc::new(FlowField::build_with(
                &self.terrain,
                &self.hive_cost,
                &walls,
            ))
        })
    }

    /// The ways to side `k`'s base as the structures stand now.
    fn ways_to(&self, k: u8) -> Ways {
        let (at, _) = self.core_of(k);
        let (core, walls) = rayon::join(
            || FlowField::toward_with(&self.terrain, &self.hive_cost, at, CORE_STANDOFF),
            || self.wall_way(k),
        );
        Ways {
            core: Some(Arc::new(core)),
            walls,
            stale: false,
        }
    }

    /// Keeps the ways to every base up to date; `changed`: structures did.
    /// A field takes long to build on a large map, so the other miners'
    /// take turns, one a tick, and only while aliens walk by them.
    pub(crate) fn update_ways(&mut self, changed: bool) {
        if changed {
            for w in &mut self.ways {
                w.stale = true;
            }
        }
        if self.ways.len() < self.bases.len() {
            self.ways = (0..self.bases.len())
                .into_par_iter()
                .map(|i| self.ways_to(i as u8 + 1))
                .collect();
        }
        let n = self.ways.len();
        let due = (0..n)
            .map(|k| (self.ways_turn + k) % n)
            .filter(|&k| self.ways[k].stale && !self.bases[k].fallen)
            .find(|&k| {
                let u = &self.units;
                (0..u.len()).any(|i| u.team[i] == Team::Hive && u.prey[i] == k as u8 + 1)
            });
        let (own, other) = rayon::join(
            || changed.then(|| self.ways_to(PLAYER)),
            || due.map(|k| self.ways_to(k as u8 + 1)),
        );
        if let Some(Ways {
            core: Some(core),
            walls,
            ..
        }) = own
        {
            self.core_field = core;
            self.wall_field = walls;
        }
        if let (Some(k), Some(ways)) = (due, other) {
            self.ways[k] = ways;
            self.ways_turn = (k + 1) % n;
        }
    }

    /// Measures the walk from each nest to each Core, at landing.
    pub(crate) fn measure_reach(&mut self) {
        if self.bases.is_empty() {
            return;
        }
        let cores = self.core_spots();
        let t = &self.terrain;
        let fields: Vec<FlowField> = cores
            .par_iter()
            .map(|c| FlowField::toward(t, *c, CORE_STANDOFF))
            .collect();
        for n in &mut self.spawner.nodes {
            n.reach = fields.iter().map(|f| f.dist_at(t, n.pos)).collect();
        }
    }

    /// Side whose Core is nearest by `dist`, of the ones that stand and can
    /// be reached; the player's if there is none.
    fn nearest_side(&self, dist: impl Fn(u8) -> f32) -> u8 {
        (0..=self.bases.len() as u8)
            .filter(|&k| k == PLAYER || !self.bases[k as usize - 1].fallen)
            .map(|k| (dist(k), k))
            .filter(|(d, _)| *d < UNREACHABLE)
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
            .map_or(PLAYER, |(_, k)| k)
    }

    /// The side that waves from nest `node` go for now.
    pub(crate) fn node_prey(&self, node: usize) -> u8 {
        let nodes = &self.spawner.nodes;
        let dist = |n: &SpawnNode, k: u8| n.reach.get(k as usize).copied().unwrap_or(UNREACHABLE);
        let near = |n: &SpawnNode| self.nearest_side(|k| dist(n, k));
        let Some(n) = nodes.get(node) else {
            return PLAYER;
        };
        let prey = near(n);
        if prey == PLAYER || nodes.iter().any(|n| near(n) == PLAYER) {
            return prey;
        }
        // None is nearest to the player: the one with the smallest detour
        // goes there, so the player always has one to hold off.
        let detour = |n: &SpawnNode| dist(n, PLAYER) - dist(n, near(n));
        let least = (0..nodes.len()).min_by(|&a, &b| {
            let (a, b) = (detour(&nodes[a]), detour(&nodes[b]));
            a.total_cmp(&b)
        });
        if least == Some(node) {
            PLAYER
        } else {
            prey
        }
    }

    /// The side that waves from the nest at `at` go for now.
    pub(crate) fn prey_from(&self, at: V2) -> u8 {
        let node = self.spawner.nodes.iter().position(|n| n.pos == at);
        node.map_or(PLAYER, |k| self.node_prey(k))
    }

    /// The side nearest to `p`, by the walk as the bases stand now.
    pub(crate) fn prey_near(&self, p: V2) -> u8 {
        self.nearest_side(|k| self.way_to_core(k).dist_at(&self.terrain, p))
    }

    /// Side `k`'s Core fell: whoever was after it goes on to the next one.
    pub(crate) fn turn_from(&mut self, k: u8) {
        for i in 0..self.units.len() {
            if self.units.team[i] == Team::Hive && self.units.prey[i] == k {
                self.units.prey[i] = self.prey_near(self.units.pos[i]);
                // The pack may split up.
                self.units.pack[i] = 0;
            }
        }
    }

    /// Whether the player notices what `side` does at `at`: aliens and other
    /// miners only in sight.
    pub(crate) fn noticed(&self, side: u8, at: V2) -> bool {
        side == PLAYER || self.bases.is_empty() || self.fog.visible(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::UnitKind;
    use crate::mission;
    use crate::tick::step;
    use crate::world::Event;
    use crate::TICK_HZ;

    fn landed(level: u8) -> World {
        let m = mission::parse(&format!(
            "[mission]\nseed = 7\nsize = \"small\"\naliens = \"hive\"\nminers = 1\nminer_level = {level}\n"
        ))
        .unwrap();
        let mut w = World::from_mission(&m);
        w.land(0);
        w.spawner.enabled = false;
        w
    }

    /// Every nest sends at side `k`.
    fn aim(w: &mut World, k: u8) {
        for n in &mut w.spawner.nodes {
            n.reach = vec![200.0, 200.0];
            n.reach[k as usize] = 100.0;
        }
    }

    #[test]
    fn a_nest_sends_at_the_nearest_core_that_stands() {
        let mut w = landed(0);
        let cores = w.core_spots();
        for k in 0..w.spawner.nodes.len() {
            let n = w.spawner.nodes[k].clone();
            assert_eq!(n.reach.len(), 2);
            if n.reach[0] <= n.reach[1] {
                assert_eq!(w.node_prey(k), 0);
            }
            for (d, c) in n.reach.iter().zip(&cores) {
                assert!(*d >= n.pos.dist(*c) - 30.0);
            }
        }
        // Walls do not turn a wave away.
        let before: Vec<u8> = (0..w.spawner.nodes.len()).map(|k| w.node_prey(k)).collect();
        w.apply(&crate::command::Command::Fortress);
        step(&mut w);
        let after: Vec<u8> = (0..w.spawner.nodes.len()).map(|k| w.node_prey(k)).collect();
        assert_eq!(before, after);
        // All nearer to the other Core: the one nearest the player's still
        // goes there.
        aim(&mut w, 1);
        w.spawner.nodes[1].reach[0] = 150.0;
        for k in 0..w.spawner.nodes.len() {
            assert_eq!(w.node_prey(k), (k != 1) as u8);
        }
        // Once the other Core is gone every wave is the player's.
        let core = w.bases[0].core_id.unwrap();
        w.structures[core as usize].as_mut().unwrap().hp = 0.0;
        step(&mut w);
        assert_eq!(w.node_prey(0), 0);
    }

    #[test]
    fn a_wave_destroys_the_other_base_then_turns_on_the_player() {
        let mut w = landed(0);
        aim(&mut w, 1);
        w.spawner.enabled = true;
        w.spawner.nodes[1].reach[0] = 150.0;
        for n in &mut w.spawner.nodes {
            n.next_wave = w.tick + 1000;
        }
        w.spawner.nodes[0].next_wave = w.tick + 1;
        step(&mut w);
        step(&mut w);
        w.spawner.enabled = false;
        let hive: Vec<usize> = (0..w.units.len())
            .filter(|&i| w.units.kind[i] == UnitKind::Drone)
            .collect();
        assert!(!hive.is_empty());
        for &i in &hive {
            assert_eq!((w.units.prey[i], w.units.wave[i]), (1, 0));
        }
        // More of them, next to the other Core, which is nearly gone.
        let at = w.bases[0].core_pos;
        let core = w.bases[0].core_id.unwrap();
        w.structures[core as usize].as_mut().unwrap().hp = 300.0;
        let n = w.units.len();
        w.spawn_group(UnitKind::Drone, at + V2::new(40.0, 0.0), 300, 8.0);
        for p in &mut w.units.prey[n..] {
            *p = 1;
        }
        let full = w.structure(w.core_id.unwrap()).unwrap().hp;
        for _ in 0..60 * TICK_HZ {
            step(&mut w);
            if w.bases[0].fallen {
                break;
            }
        }
        assert!(w.bases[0].fallen, "the base stands");
        assert_eq!(w.structure(w.core_id.unwrap()).unwrap().hp, full);
        assert!(w.units.prey.iter().all(|k| *k == 0));
    }

    #[test]
    fn what_happens_out_of_sight_is_not_reported() {
        let mut w = landed(3);
        let at = w.bases[0].core_pos;
        let n = w.units.len();
        w.spawn_group(UnitKind::Drone, at + V2::new(70.0, 0.0), 60, 6.0);
        w.spawn_group(UnitKind::Warrior, at + V2::new(70.0, 0.0), 4, 6.0);
        for p in &mut w.units.prey[n..] {
            *p = 1;
        }
        let killed = |w: &World| w.report.hive_killed.iter().sum::<u32>();
        let mut died = 0;
        let before = w.count_team(Team::Hive);
        for _ in 0..40 * TICK_HZ {
            step(&mut w);
            for e in &w.events {
                match e {
                    Event::UnitDied { .. } => died += 1,
                    Event::Shot { from, .. } => {
                        let p = V2::new(from[0], from[2]);
                        assert!(w.noticed(1, p) || p.dist(w.core_pos) < 60.0, "{e:?}");
                    }
                    _ => {}
                }
            }
        }
        assert!(w.count_team(Team::Hive) < before, "its guns hit nothing");
        assert_eq!((died, killed(&w)), (0, 0));
    }

    #[test]
    fn tunnels_come_up_inside_the_base_they_were_sent_at() {
        let mut w = landed(2);
        let at = w.bases[0].core_pos;
        let from = w.open_point(at + (w.map.hive_center - at).norm() * 90.0);
        let id = w.units.spawn(UnitKind::Tunneler, from, 0.0);
        let i = w.units.index_of(id).unwrap();
        w.units.prey[i] = 1;
        step(&mut w);
        assert_eq!(w.tunnels.len(), 1);
        assert!(w.tunnels[0].exit.dist(at) < 50.0);
    }
}
