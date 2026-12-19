//! The battle state and how commands change it.

use crate::command::Command;
use crate::grid::Grid;
use crate::kinds::Team;
use crate::math::{mix64, Rng, V2};
use crate::units::{Order, Units};

/// Half the side length of the playable square, meters.
pub const MAP_HALF: f32 = 160.0;
/// Spatial grid cell size, meters. At least twice the largest separation
/// radius so a 3 x 3 cell query covers every neighbor.
pub const GRID_CELL: f32 = 4.0;

pub struct World {
    pub seed: u64,
    pub tick: u64,
    pub units: Units,
    pub grid: Grid,
    /// Where the colony Core stands. Hive units walk here until milestone 1
    /// replaces this with flow fields.
    pub core_pos: V2,
    /// Serial generator for spawning. Per-unit randomness inside parallel
    /// stages uses [`crate::math::hash_unit`] instead.
    rng: Rng,
}

impl World {
    pub fn new(seed: u64) -> World {
        World {
            seed,
            tick: 0,
            units: Units::default(),
            grid: Grid::new(MAP_HALF, GRID_CELL),
            core_pos: V2::ZERO,
            rng: Rng::new(seed),
        }
    }

    pub fn apply(&mut self, cmd: &Command) {
        match cmd {
            Command::Spawn {
                kind,
                center,
                count,
                spread,
            } => {
                for _ in 0..*count {
                    let p = *center + self.rng.in_disc(*spread);
                    let p = V2::new(
                        p.x.clamp(-MAP_HALF, MAP_HALF),
                        p.y.clamp(-MAP_HALF, MAP_HALF),
                    );
                    let heading = self.rng.range(-std::f32::consts::PI, std::f32::consts::PI);
                    self.units.spawn(*kind, p, heading);
                }
            }
            Command::Order { units, order } => {
                for id in units {
                    if let Some(i) = self.units.index_of(*id) {
                        self.units.order[i] = *order;
                    }
                }
            }
            Command::KillTeam(team) => {
                let team = *team;
                self.units.retain(|u, i| u.team[i] != team);
            }
        }
    }

    pub fn count_team(&self, team: Team) -> usize {
        self.units.team.iter().filter(|t| **t == team).count()
    }

    /// Hash of the full unit state in id order. Equal checksums mean equal
    /// battles; used to check that thread count does not change results.
    pub fn checksum(&self) -> u64 {
        let u = &self.units;
        let mut order: Vec<usize> = (0..u.len()).collect();
        order.sort_by_key(|&i| u.id[i]);
        let mut h = mix64(self.tick);
        for i in order {
            let o = match u.order[i] {
                Order::Idle => 0,
                Order::Move(_) => 1,
                Order::Hold { .. } => 2,
            };
            for v in [
                u.id[i].to_bits(),
                u.pos[i].x.to_bits() as u64,
                u.pos[i].y.to_bits() as u64,
                u.vel[i].x.to_bits() as u64,
                u.vel[i].y.to_bits() as u64,
                u.heading[i].to_bits() as u64,
                u.hp[i].to_bits() as u64,
                o,
            ] {
                h = mix64(h ^ v);
            }
        }
        h
    }
}
