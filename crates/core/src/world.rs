//! The battle state and how commands change it.

use std::collections::HashMap;
use std::sync::Arc;

use crate::command::Command;
use crate::flow::FlowField;
use crate::grid::Grid;
use crate::kinds::Team;
use crate::math::{mix64, Rng, V2};
use crate::spawner::{SpawnConfig, Spawner};
use crate::terrain::Terrain;
use crate::units::{Order, Units};

/// Half the side length of the playable square, meters.
pub const MAP_HALF: f32 = 160.0;
/// Spatial grid cell size, meters. At least twice the largest separation
/// radius so a 3 x 3 cell query covers every neighbor.
pub const GRID_CELL: f32 = 4.0;
/// Hive units stop pressing toward the Core inside this radius.
pub const CORE_STANDOFF: f32 = 8.0;

pub struct World {
    pub seed: u64,
    pub tick: u64,
    pub units: Units,
    pub grid: Grid,
    pub terrain: Arc<Terrain>,
    /// Where the colony Core stands.
    pub core_pos: V2,
    /// Flow field toward the Core; every idle Hive unit follows it.
    pub core_field: Arc<FlowField>,
    /// Flow fields toward ordered points, keyed by goal cell. Built on the
    /// workers at the start of the tick after the order; dropped when no
    /// unit's order uses them any more.
    pub fields: HashMap<usize, Arc<FlowField>>,
    pub spawner: Spawner,
    /// Serial generator for spawning. Per-unit randomness inside parallel
    /// stages uses [`crate::math::hash_unit`] instead.
    rng: Rng,
}

impl World {
    /// A battle on terrain generated from `seed`.
    pub fn new(seed: u64) -> World {
        let terrain = Terrain::generate(seed, MAP_HALF, V2::ZERO);
        World::with_terrain(seed, terrain)
    }

    /// A battle on flat, open ground (tests).
    pub fn flat(seed: u64) -> World {
        World::with_terrain(seed, Terrain::flat(MAP_HALF))
    }

    pub fn with_terrain(seed: u64, terrain: Terrain) -> World {
        let core_pos = V2::ZERO;
        let core_field = Arc::new(FlowField::toward(&terrain, core_pos, CORE_STANDOFF));
        let spawner = Spawner::generate(seed, &terrain, SpawnConfig::hive());
        World {
            seed,
            tick: 0,
            units: Units::default(),
            grid: Grid::new(MAP_HALF, GRID_CELL),
            terrain: Arc::new(terrain),
            core_pos,
            core_field,
            fields: HashMap::new(),
            spawner,
            rng: Rng::new(seed),
        }
    }

    /// Goal cell for a point: the cell it is in, or the nearest open one.
    pub fn goal_cell(&self, p: V2) -> Option<usize> {
        let t = &self.terrain;
        match t.cell_of(p) {
            Some(c) if !t.blocked[c] => Some(c),
            _ => t.nearest_open(p).and_then(|q| t.cell_of(q)),
        }
    }

    /// Field toward the cell containing `p`, if built.
    pub fn field_for(&self, p: V2) -> Option<&FlowField> {
        let c = self.terrain.cell_of(p)?;
        self.fields.get(&c).map(|f| f.as_ref())
    }

    /// Moves a point off rock onto the nearest open cell center.
    fn open_point(&self, p: V2) -> V2 {
        let p = V2::new(
            p.x.clamp(-MAP_HALF, MAP_HALF),
            p.y.clamp(-MAP_HALF, MAP_HALF),
        );
        if self.terrain.is_blocked(p) {
            self.terrain.nearest_open(p).unwrap_or(p)
        } else {
            p
        }
    }

    pub fn spawn_group(
        &mut self,
        kind: crate::kinds::UnitKind,
        center: V2,
        count: u32,
        spread: f32,
    ) {
        for _ in 0..count {
            let p = center + self.rng.in_disc(spread);
            let p = self.open_point(p);
            let heading = self.rng.range(-std::f32::consts::PI, std::f32::consts::PI);
            self.units.spawn(kind, p, heading);
        }
    }

    pub fn apply(&mut self, cmd: &Command) {
        match cmd {
            Command::Spawn {
                kind,
                center,
                count,
                spread,
            } => self.spawn_group(*kind, *center, *count, *spread),
            Command::Order {
                units,
                order,
                queue,
            } => self.order(units, *order, *queue),
            Command::HoldHere { units, leash } => {
                for id in units {
                    if let Some(i) = self.units.index_of(*id) {
                        self.units.order[i] = Order::Hold {
                            anchor: self.units.pos[i],
                            leash: *leash,
                        };
                        self.units.waypoints[i].clear();
                    }
                }
            }
            Command::KillTeam(team) => {
                let team = *team;
                self.units.retain(|u, i| u.team[i] != team);
            }
            Command::SetSpawning(on) => self.spawner.enabled = *on,
            Command::Wave(count) => {
                for (kind, at, n, spread) in self.spawner.wave_now(*count) {
                    self.spawn_group(kind, at, n, spread);
                }
            }
        }
    }

    /// Gives an order to a group. A Move spreads the group over a filled
    /// disc of slots around the target (nearest unit to the center slot), so
    /// a crowd can arrive instead of shoving over one point.
    fn order(&mut self, ids: &[crate::units::UnitId], order: Order, queue: bool) {
        let idx: Vec<usize> = ids
            .iter()
            .filter_map(|id| self.units.index_of(*id))
            .collect();
        let targets: Vec<Order> = match order {
            Order::Move(t) => {
                let spacing = idx
                    .iter()
                    .map(|&i| self.units.kind[i].stats().radius)
                    .fold(0.0f32, f32::max)
                    * 2.0
                    + 0.6;
                let u = &self.units;
                let mut by_dist: Vec<usize> = (0..idx.len()).collect();
                by_dist.sort_by(|&a, &b| {
                    let (a, b) = (idx[a], idx[b]);
                    let (da, db) = (u.pos[a].dist2(t), u.pos[b].dist2(t));
                    da.total_cmp(&db).then(u.id[a].cmp(&u.id[b]))
                });
                let mut slot_of = vec![V2::ZERO; idx.len()];
                for (k, &at) in by_dist.iter().enumerate() {
                    slot_of[at] = formation_slot(k, spacing);
                }
                slot_of
                    .into_iter()
                    .map(|o| Order::Move(self.open_point(t + o)))
                    .collect()
            }
            o => vec![o; idx.len()],
        };
        for (&i, o) in idx.iter().zip(targets) {
            match (o, queue, self.units.order[i]) {
                // Shift-click: add a waypoint after the current move.
                (Order::Move(t), true, Order::Move(_)) => self.units.waypoints[i].push(t),
                _ => {
                    self.units.order[i] = o;
                    self.units.waypoints[i].clear();
                }
            }
        }
    }

    /// Builds missing flow fields for every point a unit is ordered to, and
    /// drops fields no order uses. Field builds run in parallel.
    pub fn update_fields(&mut self) {
        use rayon::prelude::*;
        let mut needed: Vec<usize> = Vec::new();
        let u = &self.units;
        for i in 0..u.len() {
            let p = match u.order[i] {
                Order::Move(t) => Some(t),
                Order::Hold { anchor, .. } => Some(anchor),
                Order::Idle => None,
            };
            if let Some(c) = p.and_then(|p| self.terrain.cell_of(p)) {
                needed.push(c);
            }
            for w in &u.waypoints[i] {
                if let Some(c) = self.terrain.cell_of(*w) {
                    needed.push(c);
                }
            }
        }
        needed.sort_unstable();
        needed.dedup();
        self.fields.retain(|c, _| needed.binary_search(c).is_ok());
        let missing: Vec<usize> = needed
            .into_iter()
            .filter(|c| !self.fields.contains_key(c))
            .collect();
        if missing.is_empty() {
            return;
        }
        let t = self.terrain.clone();
        let built: Vec<(usize, FlowField)> = missing
            .par_iter()
            .map(|&c| (c, FlowField::build(&t, &[c])))
            .collect();
        for (c, f) in built {
            self.fields.insert(c, Arc::new(f));
        }
    }

    /// Serial end-of-tick work: scheduled spawns.
    pub fn run_spawner(&mut self) {
        let tick = self.tick;
        for (kind, at, n, spread) in self.spawner.tick(tick) {
            self.spawn_group(kind, at, n, spread);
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
                u.waypoints[i].len() as u64,
            ] {
                h = mix64(h ^ v);
            }
        }
        h
    }
}

/// Offset of slot `k` in a group formation: a sunflower spiral, so any count
/// fills a roughly round patch with about `spacing` between slots.
pub fn formation_slot(k: usize, spacing: f32) -> V2 {
    if k == 0 {
        return V2::ZERO;
    }
    let golden = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    V2::from_angle(k as f32 * golden) * (spacing * 0.6 * (k as f32).sqrt())
}
