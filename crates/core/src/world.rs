//! The battle state and how commands change it.

use std::collections::HashMap;
use std::sync::Arc;

use crate::command::Command;
use crate::flow::FlowField;
use crate::grid::Grid;
use crate::kinds::Team;
use crate::math::{mix64, Rng, V2};
use crate::spawner::{SpawnConfig, Spawner};
use crate::structures::{
    footprint_cells, wall_cells, PlaceError, StructKind, Structure, WALL_MAX, WALL_MIN,
};
use crate::terrain::Terrain;
use crate::units::{Order, Units};
use crate::weapons::{Projectile, WeaponKind};

/// Half the side length of the playable square, meters.
pub const MAP_HALF: f32 = 160.0;
/// Spatial grid cell size, meters. At least twice the largest separation
/// radius so a 3 x 3 cell query covers every neighbor.
pub const GRID_CELL: f32 = 4.0;
/// The Hive's flow field ends on open cells this close to the Core's center;
/// from there drones walk straight in and attack it.
pub const CORE_STANDOFF: f32 = 10.0;
/// No structure in a cell (see `World::cell_kind`).
pub const NO_STRUCT: u8 = u8::MAX;

/// Something that happened this tick, for effects in the front end.
#[derive(Clone, Copy, Debug)]
pub enum Event {
    /// A round left a muzzle.
    Shot {
        weapon: WeaponKind,
        from: [f32; 3],
        to: [f32; 3],
    },
    /// A round landed.
    Impact { weapon: WeaponKind, at: [f32; 3] },
    /// A unit died; `weapon` is what dealt the last hit.
    UnitDied {
        kind: crate::kinds::UnitKind,
        at: [f32; 3],
        heading: f32,
        weapon: WeaponKind,
    },
    /// A structure was destroyed.
    StructureDied {
        id: u32,
        kind: StructKind,
        at: [f32; 3],
    },
    /// A drone struck something.
    Melee { at: [f32; 3] },
}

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
    /// Structures by id; destroyed ones are `None`. Ids are never reused.
    pub structures: Vec<Option<Structure>>,
    /// Structure id + 1 per navigation cell, 0 for none.
    pub occupant: Vec<u32>,
    /// Structure kind per navigation cell, or `NO_STRUCT`. Shared with the
    /// front end so it can check placements without asking the core.
    pub cell_kind: Arc<Vec<u8>>,
    /// Extra flow cost per cell for the Hive (breaching structures).
    pub hive_cost: Vec<f32>,
    /// Infinity on structure cells: Colony units walk around them.
    pub colony_cost: Arc<Vec<f32>>,
    /// Structures changed since the fields were built.
    pub fields_dirty: bool,
    pub projectiles: Vec<Projectile>,
    /// Events of the last tick.
    pub events: Vec<Event>,
    /// The Core was destroyed.
    pub defeated: bool,
    pub core_id: Option<u32>,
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
        let cells = terrain.n * terrain.n;
        World {
            structures: Vec::new(),
            occupant: vec![0; cells],
            cell_kind: Arc::new(vec![NO_STRUCT; cells]),
            hive_cost: vec![0.0; cells],
            colony_cost: Arc::new(vec![0.0; cells]),
            fields_dirty: false,
            projectiles: Vec::new(),
            events: Vec::new(),
            defeated: false,
            core_id: None,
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

    /// True where a unit may stand: open terrain with no structure.
    pub fn walkable(&self, p: V2) -> bool {
        match self.terrain.cell_of(p) {
            Some(c) => !self.terrain.blocked[c] && self.occupant[c] == 0,
            None => false,
        }
    }

    /// Moves a point off rock onto the nearest open cell center.
    fn open_point(&self, p: V2) -> V2 {
        let p = V2::new(
            p.x.clamp(-MAP_HALF, MAP_HALF),
            p.y.clamp(-MAP_HALF, MAP_HALF),
        );
        if self.walkable(p) {
            return p;
        }
        // Nearest cell center with neither rock nor a structure, ring by ring.
        let t = &self.terrain;
        let (cx, cz) = t.cell_xz(p);
        let n = t.n as i32;
        for r in 1..n {
            let mut best: Option<(f32, usize)> = None;
            for z in cz - r..=cz + r {
                for x in cx - r..=cx + r {
                    if (z - cz).abs() != r && (x - cx).abs() != r {
                        continue;
                    }
                    if x < 0 || z < 0 || x >= n || z >= n {
                        continue;
                    }
                    let c = z as usize * t.n + x as usize;
                    if !t.blocked[c] && self.occupant[c] == 0 {
                        let d = t.cell_center(c).dist2(p);
                        if best.is_none_or(|(bd, _)| d < bd) {
                            best = Some((d, c));
                        }
                    }
                }
            }
            if let Some((_, c)) = best {
                return t.cell_center(c);
            }
        }
        p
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
            Command::Place { kind, a, b, yaw } => {
                let _ = self.place(*kind, *a, *b, *yaw);
            }
            Command::Demolish(id) => self.remove_structure(*id, false),
            Command::StartingBase => self.build_starting_base(),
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

    pub fn structure(&self, id: u32) -> Option<&Structure> {
        self.structures.get(id as usize).and_then(|s| s.as_ref())
    }

    /// Checks a placement without changing anything. Returns the snapped
    /// center and the cells it would cover.
    pub fn check_place(
        &self,
        kind: StructKind,
        a: V2,
        b: V2,
    ) -> Result<(V2, Vec<usize>), PlaceError> {
        check_place(&self.terrain, &self.cell_kind, kind, a, b)
    }

    /// Builds a structure if the spot is valid. Guns placed over wall cells
    /// take those cells over and stand on the wall.
    pub fn place(&mut self, kind: StructKind, a: V2, b: V2, yaw: f32) -> Result<u32, PlaceError> {
        let (center, cells) = self.check_place(kind, a, b)?;
        let id = self.structures.len() as u32;
        let mut on_wall = false;
        for &c in &cells {
            let prev = self.occupant[c];
            if prev != 0 {
                // Only a gun over a wall gets here (see check_place).
                on_wall = true;
                if let Some(Some(w)) = self.structures.get_mut(prev as usize - 1) {
                    w.cells.retain(|&x| x != c);
                }
            }
        }
        let (a, b) = if kind == StructKind::Wall {
            (a, b)
        } else {
            (center, center)
        };
        let s = Structure {
            id,
            kind,
            pos: if kind == StructKind::Wall {
                a.lerp(b, 0.5)
            } else {
                center
            },
            a,
            b,
            yaw,
            aim: yaw,
            prev_aim: yaw,
            hp: kind.max_hp(),
            cells: cells.clone(),
            on_wall,
            cooldown: 0.0,
            target: 0,
        };
        self.set_cells(&cells, id + 1, kind as u8, kind.breach_cost());
        self.structures.push(Some(s));
        if kind == StructKind::Core {
            self.core_id = Some(id);
            self.core_pos = center;
        }
        // A wall whose every cell was taken by guns is gone.
        let empty: Vec<u32> = self
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == StructKind::Wall && s.cells.is_empty())
            .map(|s| s.id)
            .collect();
        for e in empty {
            self.structures[e as usize] = None;
        }
        self.fields_dirty = true;
        Ok(id)
    }

    fn set_cells(&mut self, cells: &[usize], occ: u32, kind: u8, breach: f32) {
        let ck = Arc::make_mut(&mut self.cell_kind);
        let cc = Arc::make_mut(&mut self.colony_cost);
        for &c in cells {
            self.occupant[c] = occ;
            ck[c] = kind;
            self.hive_cost[c] = breach;
            cc[c] = if occ == 0 { 0.0 } else { f32::INFINITY };
        }
    }

    /// Removes a structure, freeing its cells. `destroyed` records a death
    /// event (and defeat for the Core).
    pub fn remove_structure(&mut self, id: u32, destroyed: bool) {
        let Some(s) = self.structures.get_mut(id as usize).and_then(|s| s.take()) else {
            return;
        };
        self.set_cells(&s.cells, 0, NO_STRUCT, 0.0);
        self.fields_dirty = true;
        if destroyed {
            let y = self.terrain.height_at(s.pos);
            self.events.push(Event::StructureDied {
                id,
                kind: s.kind,
                at: [s.pos.x, y, s.pos.y],
            });
        }
        if Some(id) == self.core_id {
            self.core_id = None;
            if destroyed {
                self.defeated = true;
            }
        }
    }

    /// Core, production buildings, and a wall ring with four gaps, guns on
    /// the wall and mortars behind it.
    pub fn build_starting_base(&mut self) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        // Gaps face east, south, west and north.
        let c = self.core_pos;
        let at = |x: f32, z: f32| c + V2::new(x, z);
        let _ = self.place(StructKind::Core, at(0.0, 0.0), at(0.0, 0.0), 0.0);
        let _ = self.place(StructKind::Drill, at(18.0, -6.0), at(18.0, -6.0), 0.0);
        let _ = self.place(
            StructKind::MunitionsPlant,
            at(-17.0, -5.0),
            at(-17.0, -5.0),
            0.0,
        );
        let _ = self.place(
            StructKind::Factory,
            at(-10.0, 15.0),
            at(-10.0, 15.0),
            FRAC_PI_2,
        );
        // Four arcs of wall, each leaving a gap of about 8 m.
        let radius = 38.0;
        let gap = 8.0 / radius;
        for q in 0..4 {
            let a0 = q as f32 * TAU / 4.0 + gap * 0.5;
            let a1 = a0 + TAU / 4.0 - gap;
            let pieces = 6;
            for k in 0..pieces {
                let t0 = a0 + (a1 - a0) * k as f32 / pieces as f32;
                let t1 = a0 + (a1 - a0) * (k + 1) as f32 / pieces as f32;
                let _ = self.place(
                    StructKind::Wall,
                    c + V2::from_angle(t0) * radius,
                    c + V2::from_angle(t1) * radius,
                    0.0,
                );
            }
            // Guns on the wall near each end of the arc (covering the gaps),
            // and one autocannon in the middle.
            for (f, kind) in [
                (0.08, StructKind::MachineGun),
                (0.5, StructKind::Autocannon),
                (0.92, StructKind::MachineGun),
            ] {
                let a = a0 + (a1 - a0) * f;
                let p = c + V2::from_angle(a) * radius;
                let _ = self.place(kind, p, p, a);
            }
        }
        for k in 0..6 {
            let a = TAU * (k as f32 + 0.5) / 6.0;
            let p = c + V2::from_angle(a) * 26.0;
            let _ = self.place(StructKind::Mortar, p, p, a);
        }
    }

    /// Builds missing flow fields for every point a unit is ordered to, and
    /// drops fields no order uses. Field builds run in parallel. After a
    /// structure change, rebuilds the Core field and drops the rest.
    pub fn update_fields(&mut self) {
        use rayon::prelude::*;
        if self.fields_dirty {
            self.fields_dirty = false;
            self.fields.clear();
            let goal = self.core_pos;
            self.core_field = Arc::new(FlowField::toward_with(
                &self.terrain,
                &self.hive_cost,
                goal,
                CORE_STANDOFF,
            ));
        }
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
        let cost = self.colony_cost.clone();
        let built: Vec<(usize, FlowField)> = missing
            .par_iter()
            .map(|&c| (c, FlowField::build_with(&t, &cost, &[c])))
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

/// Placement check shared by the core and the front end (which holds a copy
/// of `cell_kind` from the snapshot).
pub fn check_place(
    t: &Terrain,
    cell_kind: &[u8],
    kind: StructKind,
    a: V2,
    b: V2,
) -> Result<(V2, Vec<usize>), PlaceError> {
    let gun = kind.weapon().is_some();
    if kind == StructKind::Wall {
        let len = a.dist(b);
        if len < WALL_MIN {
            return Err(PlaceError::TooShort);
        }
        if len > WALL_MAX {
            return Err(PlaceError::TooLong);
        }
        let mut cells = wall_cells(t, a, b);
        if cells.contains(&usize::MAX) {
            return Err(PlaceError::OffMap);
        }
        if cells.iter().any(|&c| t.blocked[c]) {
            return Err(PlaceError::Rock);
        }
        let joins = |k: u8| {
            k == StructKind::Wall as u8
                || StructKind::from_u8(k).is_some_and(|k| k.weapon().is_some())
        };
        if cells
            .iter()
            .any(|&c| cell_kind[c] != NO_STRUCT && !joins(cell_kind[c]))
        {
            return Err(PlaceError::Occupied);
        }
        // Cells already under a wall or gun are shared: the new wall joins.
        cells.retain(|&c| cell_kind[c] == NO_STRUCT);
        if cells.is_empty() {
            return Err(PlaceError::TooShort);
        }
        return Ok((a.lerp(b, 0.5), cells));
    }
    let (center, cells) = footprint_cells(t, a, kind.footprint());
    if cells.contains(&usize::MAX) {
        return Err(PlaceError::OffMap);
    }
    if cells.iter().any(|&c| t.blocked[c]) {
        return Err(PlaceError::Rock);
    }
    for &c in &cells {
        let k = cell_kind[c];
        if k == NO_STRUCT {
            continue;
        }
        if gun && k == StructKind::Wall as u8 {
            continue;
        }
        return Err(if gun {
            PlaceError::OnStructure
        } else {
            PlaceError::Occupied
        });
    }
    Ok((center, cells))
}
