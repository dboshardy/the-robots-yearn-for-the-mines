//! Enemy spawn nodes. Each node spawns a steady trickle and periodic waves.
//! Node count, positions and timing come from the session seed, so the same
//! seed replays the same battle.

use crate::kinds::UnitKind;
use crate::math::{mix64, Rng, V2};
use crate::terrain::Terrain;
use crate::TICK_HZ;

/// Spawn settings for one race. Rates are per node.
#[derive(Clone, Debug)]
pub struct SpawnConfig {
    pub nodes_min: u32,
    pub nodes_max: u32,
    /// Constant spawning, units per minute.
    pub trickle_per_min: f32,
    /// Seconds before the first wave.
    pub first_wave_s: f32,
    /// Seconds between waves.
    pub wave_interval_s: f32,
    /// Units in the first wave.
    pub wave_size: u32,
    /// Each wave is this factor larger than the one before.
    pub wave_growth: f32,
    /// Random spread of each interval, as a fraction (0.2 = +-20%).
    pub jitter: f32,
}

impl SpawnConfig {
    /// Hive: wave based, with a low constant trickle.
    pub fn hive() -> SpawnConfig {
        SpawnConfig {
            nodes_min: 2,
            nodes_max: 4,
            trickle_per_min: 12.0,
            first_wave_s: 90.0,
            wave_interval_s: 75.0,
            wave_size: 120,
            wave_growth: 1.25,
            jitter: 0.2,
        }
    }
}

#[derive(Clone, Debug)]
pub struct SpawnNode {
    pub pos: V2,
    pub kind: UnitKind,
    /// Tick of this node's next wave.
    pub next_wave: u64,
    pub waves_sent: u32,
    /// Fractional units owed by the trickle.
    trickle_acc: f32,
}

pub struct Spawner {
    pub config: SpawnConfig,
    pub nodes: Vec<SpawnNode>,
    /// Off until the battle turns it on (tests and the stress scene keep it off).
    pub enabled: bool,
    rng: Rng,
}

impl Spawner {
    /// Places nodes near the map edge on open ground, spread around the map.
    pub fn generate(seed: u64, terrain: &Terrain, config: SpawnConfig) -> Spawner {
        let mut rng = Rng::new(mix64(seed ^ 0x5a3e));
        let span = config.nodes_max.saturating_sub(config.nodes_min) + 1;
        let count = config.nodes_min + rng.below(span);
        let base = rng.range(0.0, std::f32::consts::TAU);
        let edge = terrain.half - 12.0;
        let mut nodes = Vec::new();
        for i in 0..count {
            // Even spacing with some wobble, so nodes never bunch up.
            let a = base + i as f32 * std::f32::consts::TAU / count as f32 + rng.range(-0.35, 0.35);
            let d = V2::from_angle(a);
            // Push out to the square's edge.
            let k = edge / d.x.abs().max(d.y.abs());
            let p = terrain.nearest_open(d * k).unwrap_or(d * k);
            let first = config.first_wave_s * (1.0 + rng.range(-config.jitter, config.jitter));
            nodes.push(SpawnNode {
                pos: p,
                kind: UnitKind::Drone,
                next_wave: (first * TICK_HZ as f32) as u64,
                waves_sent: 0,
                trickle_acc: 0.0,
            });
        }
        Spawner {
            config,
            nodes,
            enabled: false,
            rng,
        }
    }

    /// Units to spawn this tick as (kind, position, count, spread).
    pub fn tick(&mut self, tick: u64) -> Vec<(UnitKind, V2, u32, f32)> {
        let mut out = Vec::new();
        if !self.enabled {
            // The wave countdown pauses while spawning is off.
            for n in &mut self.nodes {
                n.next_wave += 1;
            }
            return out;
        }
        let per_tick = self.config.trickle_per_min / 60.0 / TICK_HZ as f32;
        for n in &mut self.nodes {
            n.trickle_acc += per_tick;
            if n.trickle_acc >= 1.0 {
                let k = n.trickle_acc.floor();
                n.trickle_acc -= k;
                out.push((n.kind, n.pos, k as u32, 3.0));
            }
            if tick >= n.next_wave {
                let size = self.config.wave_size as f32
                    * self.config.wave_growth.powi(n.waves_sent as i32);
                let count = size.round() as u32;
                out.push((n.kind, n.pos, count, wave_spread(count)));
                n.waves_sent += 1;
                let j = self.config.jitter;
                let gap = self.config.wave_interval_s * (1.0 + self.rng.range(-j, j));
                n.next_wave = tick + (gap * TICK_HZ as f32) as u64;
            }
        }
        out
    }

    /// Seconds until the next scheduled wave from any node.
    pub fn next_wave_in(&self, tick: u64) -> Option<f32> {
        self.nodes
            .iter()
            .map(|n| n.next_wave.saturating_sub(tick) as f32 / TICK_HZ as f32)
            .min_by(f32::total_cmp)
    }

    /// Launch a wave of `count` units split over all nodes now (admin
    /// command). Does not change the schedule.
    pub fn wave_now(&self, count: u32) -> Vec<(UnitKind, V2, u32, f32)> {
        let n = self.nodes.len().max(1) as u32;
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let share = count / n + u32::from((i as u32) < count % n);
                (node.kind, node.pos, share, wave_spread(share))
            })
            .collect()
    }
}

/// Radius a wave spawns over: grows with its size so drones do not start
/// packed on top of each other.
pub fn wave_spread(count: u32) -> f32 {
    10.0 + (count as f32).sqrt() * 0.9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_are_seeded_and_on_open_ground() {
        let t = Terrain::generate(11, 160.0, V2::ZERO);
        let a = Spawner::generate(11, &t, SpawnConfig::hive());
        let b = Spawner::generate(11, &t, SpawnConfig::hive());
        assert!((2..=4).contains(&a.nodes.len()));
        assert_eq!(a.nodes.len(), b.nodes.len());
        for (x, y) in a.nodes.iter().zip(&b.nodes) {
            assert_eq!(x.pos, y.pos);
            assert!(!t.is_blocked(x.pos));
            assert!(
                x.pos.len() > 100.0,
                "node too close to the base: {:?}",
                x.pos
            );
        }
    }

    #[test]
    fn trickle_and_waves_spawn_on_schedule() {
        let t = Terrain::flat(160.0);
        let mut s = Spawner::generate(3, &t, SpawnConfig::hive());
        s.enabled = true;
        let nodes = s.nodes.len() as u32;
        let mut trickle = 0;
        let mut waves = 0;
        // One minute, before any wave (first wave is at least 72 s).
        for tick in 0..(60 * TICK_HZ as u64) {
            for (_, _, count, spread) in s.tick(tick) {
                if spread < 5.0 {
                    trickle += count;
                } else {
                    waves += 1;
                }
            }
        }
        assert_eq!(waves, 0);
        let expect = (SpawnConfig::hive().trickle_per_min as u32) * nodes;
        assert!(
            trickle.abs_diff(expect) <= nodes,
            "trickle {trickle}, expected about {expect}"
        );
        // By 3 minutes every node has sent at least one wave.
        for tick in (60 * TICK_HZ as u64)..(180 * TICK_HZ as u64) {
            s.tick(tick);
        }
        assert!(s.nodes.iter().all(|n| n.waves_sent >= 1));
    }

    #[test]
    fn countdown_pauses_while_spawning_is_off() {
        let t = Terrain::flat(160.0);
        let mut s = Spawner::generate(4, &t, SpawnConfig::hive());
        let before = s.next_wave_in(0).unwrap();
        for tick in 0..(300 * TICK_HZ as u64) {
            assert!(s.tick(tick).is_empty());
        }
        let after = s.next_wave_in(300 * TICK_HZ as u64).unwrap();
        assert!((before - after).abs() < 0.1, "{before} vs {after}");
    }
}
