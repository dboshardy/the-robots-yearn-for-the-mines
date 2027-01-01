//! Threat awareness: where waves come from and where seen Hive groups are,
//! for the minimap, threat arcs, screen-edge arrows and alerts.

use crate::kinds::Team;
use crate::math::V2;
use crate::world::World;

/// Seconds before a wave launches that its warning shows.
pub const WARN_S: f32 = 30.0;
/// Half-width of a threat arc from a spawn node never seen, radians.
pub const ARC_UNSEEN: f32 = 0.5;
/// Seconds between "under attack" alerts for one structure.
pub const ATTACK_ALERT_GAP_S: f32 = 10.0;
/// Seen Hive units are grouped by cells of this size, meters.
pub const GROUP_CELL: f32 = 32.0;

/// One spawn node as the player knows it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Threat {
    /// The node's position; only shown exactly once `seen`.
    pub pos: [f32; 2],
    /// Bearing from the Core, radians (atan2 of z, x).
    pub bearing: f32,
    /// Half-width of the arc it may come from: 0 once seen.
    pub spread: f32,
    pub seen: bool,
    /// Seconds to its next wave, and that wave's size.
    pub next_wave_s: f32,
    pub next_size: u32,
    /// Its waves go for the player's base, not another miner's.
    pub at_player: bool,
}

/// A group of Hive units in sight: center and count.
#[derive(Clone, Copy, Debug, Default)]
pub struct Group {
    pub at: [f32; 2],
    pub count: u32,
}

impl World {
    /// Spawn nodes with what the colony knows of them. A node counts as
    /// seen once its ground has been explored (fog off: always).
    pub fn threats(&self) -> Vec<Threat> {
        let tick = self.tick;
        self.spawner
            .nodes
            .iter()
            .enumerate()
            .map(|(k, n)| {
                let seen = self.fog.off || self.fog.explored(n.pos);
                let d = n.pos - self.core_pos;
                Threat {
                    pos: [n.pos.x, n.pos.y],
                    bearing: d.y.atan2(d.x),
                    spread: if seen { 0.0 } else { ARC_UNSEEN },
                    seen,
                    next_wave_s: n.next_wave.saturating_sub(tick) as f32 / crate::TICK_HZ as f32,
                    next_size: self.spawner.next_size(n, tick),
                    at_player: self.node_prey(k) == crate::miners::PLAYER,
                }
            })
            .collect()
    }

    /// Hive units in sight, grouped by `GROUP_CELL` cells: each group's mean
    /// position and count, largest first.
    pub fn seen_groups(&self) -> Vec<Group> {
        let u = &self.units;
        let mut cells: std::collections::HashMap<(i32, i32), (V2, u32)> =
            std::collections::HashMap::new();
        for i in 0..u.len() {
            if u.team[i] != Team::Hive || u.kind[i].is_nest() || !self.fog.visible(u.pos[i]) {
                continue;
            }
            let p = u.pos[i];
            let key = (
                (p.x / GROUP_CELL).floor() as i32,
                (p.y / GROUP_CELL).floor() as i32,
            );
            let e = cells.entry(key).or_insert((V2::ZERO, 0));
            e.0 += p;
            e.1 += 1;
        }
        let mut out: Vec<Group> = cells
            .into_values()
            .map(|(s, n)| {
                let c = s * (1.0 / n as f32);
                Group {
                    at: [c.x, c.y],
                    count: n,
                }
            })
            .collect();
        out.sort_by(|a, b| {
            b.count
                .cmp(&a.count)
                .then(a.at[0].total_cmp(&b.at[0]))
                .then(a.at[1].total_cmp(&b.at[1]))
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use crate::command::Command;
    use crate::kinds::UnitKind;
    use crate::math::V2;
    use crate::tick::step;
    use crate::world::{Event, World};

    fn landed() -> World {
        let mut w = World::flat(5);
        w.apply(&Command::Land(0));
        w
    }

    #[test]
    fn unseen_nodes_give_an_arc_and_seen_ones_a_point() {
        let mut w = landed();
        step(&mut w);
        let t = w.threats();
        assert!(!t.is_empty());
        assert!(t.iter().all(|t| !t.seen && t.spread > 0.0), "{t:?}");
        w.apply(&Command::Debug(true));
        step(&mut w);
        assert!(w.threats().iter().all(|t| t.seen && t.spread == 0.0));
    }

    #[test]
    fn a_wave_launch_raises_an_alert_event() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(true));
        for n in &mut w.spawner.nodes {
            n.next_wave = w.tick + 2;
        }
        let mut launched = 0;
        for _ in 0..4 {
            step(&mut w);
            launched += w
                .events
                .iter()
                .filter(|e| matches!(e, Event::WaveLaunched { .. }))
                .count();
        }
        assert_eq!(launched, w.spawner.nodes.len());
    }

    #[test]
    fn struck_structures_raise_one_alert_per_gap() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let core = w.core_pos;
        // Drones right at the Core strike it.
        w.spawn_group(UnitKind::Drone, core + V2::new(6.0, 0.0), 6, 2.0);
        let mut alerts = 0;
        for _ in 0..(crate::TICK_HZ * 4) {
            step(&mut w);
            alerts += w
                .events
                .iter()
                .filter(|e| matches!(e, Event::UnderAttack { .. }))
                .count();
        }
        assert!(alerts >= 1, "no alert");
        // Several structures may be struck, but not one alert per strike.
        assert!(alerts <= 6, "{alerts} alerts in 4 s");
    }

    #[test]
    fn seen_hive_units_are_grouped() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let c = w.core_pos;
        w.spawn_group(UnitKind::Drone, c + V2::new(100.0, 100.0), 20, 4.0);
        w.spawn_group(UnitKind::Drone, c + V2::new(-100.0, 100.0), 5, 4.0);
        let g = w.seen_groups();
        let total: u32 = g.iter().map(|g| g.count).sum();
        assert_eq!(total, 25);
        assert!(g[0].count >= g.last().unwrap().count);
    }
}
