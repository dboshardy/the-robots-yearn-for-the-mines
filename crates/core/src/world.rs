//! The battle state and how commands change it.

use std::collections::HashMap;
use std::sync::Arc;

use crate::command::Command;
use crate::economy::{deposit_for, magazine, plan_belt, plan_route, Bank, Link, START_ORE};
use crate::flow::FlowField;
use crate::grid::Grid;
use crate::kinds::{Race, Team, UnitKind};
use crate::map::{Deposit, MapInfo, MapPlan};
use crate::math::{mix64, Rng, V2};
use crate::miners::{foe_structure, structure_target, Base, Mark, PLAYER};
use crate::snapshot::StructView;
use crate::spawner::{SpawnConfig, Spawner};
use crate::structures::{
    field_cells, field_mines, field_rect, footprint_cells, wall_cells, PlaceError, StructKind,
    Structure, FIELD_MAX, FIELD_MIN, MINE_SPACING, MINE_SPACING_MAX, MINE_SPACING_MIN, WALL_MAX,
    WALL_MIN,
};
use crate::tactics::LANE_KEEP;
use crate::terrain::Terrain;
use crate::units::{Order, Units};
use crate::weapons::{Projectile, WeaponKind};

/// Half the side length of the playable square, meters.
pub const MAP_HALF: f32 = crate::map::MapSize::Small.default_stats().width / 2.0;
/// Spatial grid cell size, meters. At least twice the largest separation
/// radius so a 3 x 3 cell query covers every neighbor.
pub const GRID_CELL: f32 = 2.0;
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
        /// Loaded ammunition (standard for all but guns that take others).
        ammo: crate::weapons::Ammo,
    },
    /// A round landed.
    Impact { weapon: WeaponKind, at: [f32; 3] },
    /// A unit died; `weapon` is what dealt the last hit, `side` whose it
    /// was (see `Units::side`).
    UnitDied {
        kind: crate::kinds::UnitKind,
        side: u8,
        at: [f32; 3],
        heading: f32,
        weapon: WeaponKind,
    },
    /// A structure was destroyed.
    StructureDied {
        id: u32,
        kind: StructKind,
        side: u8,
        at: [f32; 3],
    },
    /// A drone struck something.
    Melee { at: [f32; 3] },
    /// A scout's flare lit up.
    Flare { at: [f32; 3] },
    /// A unit used an ability.
    Ability {
        ability: crate::abilities::Ability,
        at: [f32; 3],
    },
    /// A spawn node launched a wave of `count`.
    WaveLaunched {
        at: [f32; 3],
        count: u32,
        /// The side it goes for.
        prey: u8,
    },
    /// The Hive changed its attack (see `tactics`); `at` is a nest, `size`
    /// the factor on the next waves' size.
    HiveTactic {
        tactic: crate::tactics::Tactic,
        at: [f32; 3],
        size: f32,
    },
    /// The player found another miner's base.
    MinerFound { at: [f32; 3] },
    /// The player sees a party of `count` units another miner sent at them.
    MinerRaid { at: [f32; 3], count: u32 },
    /// Another miner's Core fell: what was left of the base, `structures`
    /// of it, is the player's now.
    MinerFallen { at: [f32; 3], structures: u32 },
    /// A Hive nest fell; `left` nests remain.
    NestDestroyed { at: [f32; 3], left: u32 },
    /// An Ascendant shield took a hit (`down` false) or went down (`down`
    /// true); `radius` is the unit's, `frac` the shield left (0 to 1).
    Shield {
        at: [f32; 3],
        radius: f32,
        frac: f32,
        down: bool,
    },
    /// Hive units on fire this tick (sent every few ticks, at most
    /// `fire::MAX_FLAME_EVENTS`); `size` is the unit's radius.
    Burning { at: [f32; 3], size: f32 },
    /// A Tunneler went underground.
    Burrowed { at: [f32; 3] },
    /// A seismic sensor picked up a dig; `at` is the predicted exit.
    TunnelDetected { at: [f32; 3], eta: f32 },
    /// A tunnel opened: `count` Hive units came out.
    TunnelSurfaced { at: [f32; 3], count: u32 },
    /// Rounds on the exit collapsed a tunnel with `count` units in it.
    TunnelCollapsed { at: [f32; 3], count: u32 },
    /// The Hive struck a structure that had not been struck for a while
    /// (see `threats::ATTACK_ALERT_GAP_S`).
    UnderAttack {
        id: u32,
        kind: StructKind,
        at: [f32; 3],
    },
}

pub struct World {
    /// The side whose Core, store, power and research stand in the fields
    /// below: the player's, except inside `with_side` (see `miners`).
    pub side: u8,
    /// The other miners' bases; side `k` is at `k - 1`.
    pub bases: Vec<Base>,
    /// Structures that can be shot by another miner, this tick.
    pub(crate) marks: Vec<Mark>,
    pub seed: u64,
    pub tick: u64,
    pub units: Units,
    pub grid: Grid,
    pub terrain: Arc<Terrain>,
    /// Where the colony Core stands.
    pub core_pos: V2,
    /// Flow field toward the Core; every idle Hive unit follows it.
    pub core_field: Arc<FlowField>,
    /// Flow field toward the nearest wall cell, for Breachers; `None`
    /// without walls.
    pub wall_field: Option<Arc<FlowField>>,
    /// The same for each other miner's base.
    pub ways: Vec<crate::prey::Ways>,
    /// The one whose turn it is to be rebuilt.
    pub(crate) ways_turn: usize,
    /// Digs in progress.
    pub tunnels: Vec<crate::hive::Tunnel>,
    /// Adjusts wave sizes to how the player holds (see `sentry`).
    pub sentry: crate::sentry::Sentry,
    /// How the Hive attacks: routes and responses (see `tactics`).
    pub tactics: crate::tactics::Tactics,
    next_pack: u32,
    pub next_tunnel: u32,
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
    /// Events from commands, added to the next tick's events.
    pub queued_events: Vec<Event>,
    /// Per structure id: joined to the Core by conveyor (see `source_for`).
    pub on_net: Vec<bool>,
    /// Fog of war.
    pub fog: crate::fog::Fog,
    /// The Core was destroyed.
    pub defeated: bool,
    /// The quota was met or every nest destroyed; the battle goes on until
    /// the player leaves or the Core falls.
    pub won: bool,
    /// Set once the player has left.
    pub settled: Option<crate::victory::Settlement>,
    /// Hive nests standing, in spawn node order, and how many there were.
    pub nests: Vec<crate::units::UnitId>,
    pub nests_total: u32,
    /// Where every nest stood at landing.
    pub nest_spots: Vec<V2>,
    /// Structures destroyed by the Hive (conveyors not counted).
    pub structures_lost: u32,
    /// The battle report (see `report`).
    pub report: crate::report::Report,
    /// What this battle was started from (see [`crate::mission`]).
    pub mission: crate::mission::Mission,
    /// Production over the last minute.
    pub prod: crate::economy::Prod,
    /// Colony research.
    pub research: crate::upgrades::ResearchState,
    /// Upgrades or research changed: stat multipliers need a refresh.
    pub mods_dirty: bool,
    /// Wall add-ons changed: wire and obstacle cells need a rebuild.
    pub traps_dirty: bool,
    /// Per navigation cell: 1 wire, 2 obstacles, 0 neither.
    pub slow: Arc<Vec<u8>>,
    /// Cells with trees now (starts as the terrain's; building clears them).
    pub trees: Arc<Vec<bool>>,
    pub any_wire: bool,
    pub core_id: Option<u32>,
    /// Ore and crystals in the Core's store.
    pub bank: Bank,
    /// Power supply, load and shortages.
    pub power: crate::power::Power,
    /// Debug mode: endless resources, instant construction.
    pub debug: bool,
    /// Guns never run dry (tests and the fortress scene).
    pub infinite_ammo: bool,
    /// The conveyor network changed; demand masks need a rebuild.
    pub links_dirty: bool,
    /// Conveyor id + 1 per navigation cell (the last one laid), 0 for none.
    pub belt_occ: Arc<Vec<u32>>,
    /// Landing sites and the Hive area, fixed for the battle.
    pub map: Arc<MapInfo>,
    /// Deposits with what is left in them.
    pub deposits: Vec<Deposit>,
    /// Site the colony landed at.
    pub landed: Option<usize>,
    /// Serial generator for spawning. Per-unit randomness inside parallel
    /// stages uses [`crate::math::hash_unit`] instead.
    rng: Rng,
}

/// Mine spacing of a new field from a placement's `yaw` (meters; 0 for the
/// default).
fn field_spacing(yaw: f32) -> f32 {
    if yaw > 0.0 {
        yaw.clamp(MINE_SPACING_MIN, MINE_SPACING_MAX)
    } else {
        MINE_SPACING
    }
}

impl World {
    /// A battle on terrain generated from `seed`.
    pub fn new(seed: u64) -> World {
        World::from_mission(&crate::mission::Mission::seeded(seed))
    }

    /// The battle a mission file describes (see [`crate::mission`]).
    pub fn from_mission(m: &crate::mission::Mission) -> World {
        let t = crate::tuning::get();
        let size = &t.map[m.size as usize];
        let quota = m.quota.unwrap_or(size.quota);
        let vein = quota * t.site_vein;
        let miners = 1 + m.other_miners() as usize;
        let (map, terrain) = MapInfo::generate_plan(
            m.seed,
            &MapPlan {
                half: size.half(),
                sites: size.sites,
                vein,
                ore: quota * t.ore_per_miner * miners as f32,
                miners,
                field_max: crate::map::field_max(vein),
                biome: m.biome,
                craters: m.craters,
                water: m.water,
            },
        );
        let waves = match m.race() {
            Race::Ascendant => &m.ascendant,
            _ => &m.hive,
        };
        let mut w = World::with_map(m.seed, terrain, map);
        w.spawner = Spawner::generate(
            m.seed,
            &w.terrain,
            waves.clone(),
            w.map.hive_center,
            w.map.hive_radius,
        );
        for (node, p) in w.spawner.nodes.iter_mut().zip(&m.nests) {
            node.pos = w.terrain.nearest_open(*p).unwrap_or(*p);
        }
        w.bank.ore = m.start_ore;
        w.mission = m.clone();
        w
    }

    /// A battle on flat, open ground (tests).
    pub fn flat(seed: u64) -> World {
        World::with_terrain(seed, Terrain::flat(MAP_HALF))
    }

    /// One landing site at the origin on the given terrain.
    pub fn with_terrain(seed: u64, terrain: Terrain) -> World {
        World::with_map(seed, terrain, MapInfo::flat(MAP_HALF, V2::ZERO))
    }

    pub fn with_map(seed: u64, terrain: Terrain, map: MapInfo) -> World {
        let core_pos = map.sites.first().map_or(V2::ZERO, |s| s.pos);
        let core_field = Arc::new(FlowField::toward(&terrain, core_pos, CORE_STANDOFF));
        let spawner = Spawner::generate(
            seed,
            &terrain,
            SpawnConfig::hive(),
            map.hive_center,
            map.hive_radius,
        );
        let cells = terrain.n * terrain.n;
        World {
            side: PLAYER,
            bases: Vec::new(),
            marks: Vec::new(),
            bank: Bank {
                ore: START_ORE,
                crystals: 0.0,
            },
            power: Default::default(),
            debug: false,
            infinite_ammo: false,
            links_dirty: false,
            belt_occ: Arc::new(vec![0; cells]),
            deposits: map.deposits.clone(),
            map: Arc::new(map),
            landed: None,
            structures: Vec::new(),
            occupant: vec![0; cells],
            cell_kind: Arc::new(vec![NO_STRUCT; cells]),
            hive_cost: vec![0.0; cells],
            colony_cost: Arc::new(vec![0.0; cells]),
            fields_dirty: false,
            projectiles: Vec::new(),
            events: Vec::new(),
            queued_events: Vec::new(),
            fog: crate::fog::Fog::new(terrain.half),
            on_net: Vec::new(),
            defeated: false,
            won: false,
            settled: None,
            nests: Vec::new(),
            nests_total: 0,
            nest_spots: Vec::new(),
            structures_lost: 0,
            report: Default::default(),
            mission: crate::mission::Mission::seeded(seed),
            prod: Default::default(),
            research: Default::default(),
            mods_dirty: false,
            traps_dirty: false,
            slow: Arc::new(vec![0; cells]),
            trees: Arc::new(terrain.trees.clone()),
            any_wire: false,
            core_id: None,
            seed,
            tick: 0,
            units: Units::default(),
            grid: Grid::new(terrain.half, GRID_CELL),
            terrain: Arc::new(terrain),
            core_pos,
            core_field,
            wall_field: None,
            ways: Vec::new(),
            ways_turn: 0,
            tunnels: Vec::new(),
            sentry: Default::default(),
            tactics: Default::default(),
            next_pack: 0,
            next_tunnel: 0,
            fields: HashMap::new(),
            spawner,
            rng: Rng::new(seed),
        }
    }

    /// The map's enemy race.
    pub fn race(&self) -> Race {
        self.spawner.config.race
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
    pub(crate) fn open_point(&self, p: V2) -> V2 {
        let half = self.terrain.half;
        let p = V2::new(p.x.clamp(-half, half), p.y.clamp(-half, half));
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
        self.spawn_group_tagged(kind, center, count, spread, 0);
    }

    /// Spawns a group whose units belong to sentry wave `wave` (0: none).
    pub fn spawn_group_tagged(
        &mut self,
        kind: crate::kinds::UnitKind,
        center: V2,
        count: u32,
        spread: f32,
        wave: u32,
    ) {
        // Everything one nest launches at once marches together.
        let pack = if wave != 0 {
            wave
        } else {
            self.next_pack += 1;
            self.next_pack | 1 << 31
        };
        for _ in 0..count {
            let p = center + self.rng.in_disc(spread);
            let p = self.open_point(p);
            let heading = self.rng.range(-std::f32::consts::PI, std::f32::consts::PI);
            let id = self.units.spawn(kind, p, heading);
            if let Some(i) = self.units.index_of(id) {
                self.units.wave[i] = wave;
                if self.units.team[i] == Team::Hive && !kind.is_nest() {
                    self.units.pack[i] = pack;
                    self.units.lane[i] = (p - center).clamp_len(spread) * LANE_KEEP;
                }
            }
        }
        if wave != 0 {
            self.sentry.add_units(wave, count);
        }
    }

    pub fn apply(&mut self, cmd: &Command) {
        if self.settled.is_some() {
            return;
        }
        if let Some(id) = cmd.structure() {
            if self.structure(id).is_some_and(|s| s.side != self.side) {
                return;
            }
        }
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
                    if let Some(i) = self.own_unit(*id) {
                        self.units.order[i] = Order::Hold {
                            anchor: self.units.pos[i],
                            leash: *leash,
                        };
                        self.units.waypoints[i].clear();
                    }
                }
            }
            Command::FireOrder { id, order } => self.set_fire_order(*id, order.clone()),
            Command::FocusAt { id, at } => {
                let u = &self.units;
                let j = (0..u.len())
                    .filter(|&j| u.side[j] != PLAYER && u.pos[j].dist(*at) <= 6.0)
                    .min_by(|&a, &b| u.pos[a].dist2(*at).total_cmp(&u.pos[b].dist2(*at)));
                if let Some(j) = j {
                    let bits = u.id[j].to_bits();
                    self.set_fire_order(*id, crate::structures::FireOrder::Focus(bits));
                } else if let Some(t) = self.foe_structure_near(*at, 6.0) {
                    let bits = structure_target(t);
                    self.set_fire_order(*id, crate::structures::FireOrder::Focus(bits));
                }
            }
            Command::HubRule {
                id,
                filter,
                priority,
            } => {
                if let Some(Some(st)) = self.structures.get_mut(*id as usize) {
                    if st.kind == StructKind::Hub {
                        st.eco.block = !*filter & crate::economy::ALL_ITEMS;
                        st.eco.priority = *priority;
                        self.links_dirty = true;
                    }
                }
            }
            Command::BeltFilter { id, filter } => {
                if let Some(Some(st)) = self.structures.get_mut(*id as usize) {
                    if st.kind == StructKind::Conveyor {
                        st.eco.block = !*filter & crate::economy::ALL_ITEMS;
                        self.links_dirty = true;
                    }
                }
            }
            Command::DepotTarget { id, ore, ammo } => {
                if let Some(Some(st)) = self.structures.get_mut(*id as usize) {
                    if st.kind == StructKind::Depot {
                        st.eco.target[crate::economy::Item::Ore as usize] = *ore;
                        st.eco.target[crate::economy::Item::Ammo as usize] = *ammo;
                        self.links_dirty = true;
                    }
                }
            }
            Command::Research(r) => self.start_research(*r),
            Command::CancelResearch => self.cancel_research(),
            Command::Upgrade { id, what } => self.order_upgrade(*id, *what),
            Command::CancelUpgrade(id) => self.cancel_upgrade(*id),
            Command::SetAmmo { id, ammo } => {
                if let Some(Some(s)) = self.structures.get_mut(*id as usize) {
                    if s.kind.weapon().is_some_and(crate::weapons::Ammo::fits) {
                        s.ammo = *ammo;
                    }
                }
            }
            Command::Ability(units) => self.use_ability(units),
            Command::Barrage { id, at } => self.order_barrage(*id, *at),
            Command::Flare { unit, at } => self.flare(*unit, *at),
            Command::Retreat(units) => {
                let home = self.retreat_point();
                self.order(units, Order::Move(home), false);
            }
            Command::KillTeam(team) => {
                let team = *team;
                // Nests stay: they fall to weapons only.
                self.units.retain(|u, i| {
                    u.team[i] != team
                        || u.kind[i].is_nest()
                        || team == Team::Colony && u.side[i] != PLAYER
                });
            }
            Command::Place { kind, a, b, yaw } => {
                let _ = self.place(*kind, *a, *b, *yaw);
            }
            Command::Stamp { pieces, at, turns } => {
                self.stamp(pieces, *at, *turns);
            }
            Command::Demolish(id) => {
                if Some(*id) != self.core_id {
                    self.remove_structure(*id, false);
                }
            }
            Command::Fortress => self.build_fortress(),
            Command::TestLine(energy) => self.build_test_line(*energy),
            Command::TestGun(kind, ammo) => {
                self.build_test_gun(*kind, *ammo);
            }
            Command::Leave => self.leave(),
            Command::Land(site) => self.land(*site),
            Command::Debug(on) => {
                self.debug = *on;
                if !on {
                    self.bank.ore = self.bank.ore.min(START_ORE * 4.0);
                    self.bank.crystals = self.bank.crystals.min(1000.0);
                }
            }
            Command::QueueUnit { factory, kind } => self.queue_unit(*factory, *kind),
            Command::CancelUnit(factory) => self.cancel_unit(*factory),
            Command::SetSpawning(on) => self.spawner.enabled = *on,
            Command::WavePlan(plan) => self.spawner.plan = plan.clone(),
            Command::Difficulty(d) => self.sentry.set_difficulty(*d),
            Command::Tactic(t) => self.respond(*t),
            Command::Escalation { every_s, factor } => {
                self.spawner.config.escalate_every_s = every_s.max(0.0);
                self.spawner.config.escalate_factor = factor.max(0.0);
            }
            Command::WaveIn(secs) => {
                let at = self.tick + (secs.max(0.0) * crate::TICK_HZ as f32) as u64;
                for n in &mut self.spawner.nodes {
                    n.next_wave = at;
                }
            }
            Command::Wave(count) => {
                for (kind, at, n, spread) in self.spawner.wave_now(*count) {
                    let prey = self.prey_from(at);
                    let from = self.units.len();
                    self.spawn_group(kind, at, n, spread);
                    self.units.prey[from..].fill(prey);
                    self.take_route(from);
                    // Commands run before the tick clears its events.
                    let y = self.terrain.height_at(at);
                    self.queued_events.push(Event::WaveLaunched {
                        at: [at.x, y, at.y],
                        count: n,
                        prey,
                    });
                }
            }
        }
    }

    /// Gives an order to a group. A Move spreads the group over a filled
    /// disc of slots around the target (nearest unit to the center slot), so
    /// a crowd can arrive instead of shoving over one point.
    fn order(&mut self, ids: &[crate::units::UnitId], order: Order, queue: bool) {
        let idx: Vec<usize> = ids.iter().filter_map(|id| self.own_unit(*id)).collect();
        // Moves, patrols and guards spread the group over slots around
        // their point.
        let center = match order {
            Order::Move(t) => Some(t),
            Order::Patrol { b, .. } => Some(b),
            Order::Guard { id, .. } => self.structure(id).map(|s| s.pos),
            Order::Attack { id, .. } => match self.structure(id) {
                Some(s) if s.side != self.side => Some(s.pos),
                _ => return,
            },
            _ => None,
        };
        let targets: Vec<Order> = match center {
            Some(t) => {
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
                // Guards stand around the structure, clear of its footprint;
                // attackers a little inside their weapon's range.
                let ring = match order {
                    Order::Guard { id, .. } => self.structure(id).map_or(0.0, |s| {
                        s.kind.footprint() as f32 * 0.5 * crate::terrain::NAV_CELL + 3.0
                    }),
                    _ => 0.0,
                };
                slot_of
                    .into_iter()
                    .zip(&idx)
                    .map(|(o, &i)| {
                        let ring = match order {
                            Order::Attack { .. } => self.units.kind[i]
                                .weapon()
                                .map_or(12.0, |w| w.stats().range * 0.8),
                            _ => ring,
                        };
                        let off = if ring > 0.0 {
                            let d = (self.units.pos[i] - t).norm();
                            let d = if d == V2::ZERO { V2::new(1.0, 0.0) } else { d };
                            d * ring + o
                        } else {
                            o
                        };
                        let p = self.open_point(t + off);
                        match order {
                            Order::Patrol { .. } => Order::Patrol {
                                a: self.units.pos[i],
                                b: p,
                                back: false,
                            },
                            Order::Guard { id, .. } => Order::Guard { id, at: p },
                            Order::Attack { id, .. } => Order::Attack { id, at: p },
                            _ => Order::Move(p),
                        }
                    })
                    .collect()
            }
            None => vec![order; idx.len()],
        };
        for (&i, o) in idx.iter().zip(targets) {
            if self.units.job[i] != 0 {
                let j = self.units.job[i] - 1;
                self.units.job[i] = 0;
                if let Some(Some(s)) = self.structures.get_mut(j as usize) {
                    s.eco.claimed = 0;
                }
            }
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

    /// Sets a gun's fire order. Fire at spot is for mortars only; a focus
    /// target must be a live enemy unit or another miner's structure.
    pub fn set_fire_order(&mut self, id: u32, order: crate::structures::FireOrder) {
        use crate::structures::FireOrder;
        let ok_target = match &order {
            FireOrder::Focus(bits) => {
                self.units
                    .index_of(crate::units::UnitId::from_bits(*bits))
                    .is_some_and(|j| self.units.side[j] != PLAYER)
                    || foe_structure(*bits)
                        .and_then(|id| self.structure(id))
                        .is_some_and(|s| s.side != PLAYER)
            }
            _ => true,
        };
        let Some(Some(st)) = self.structures.get_mut(id as usize) else {
            return;
        };
        if st.kind.weapon().is_none() || !ok_target {
            return;
        }
        if matches!(order, FireOrder::Spot { ref points, .. } if points.is_empty() || st.kind != StructKind::Mortar)
        {
            return;
        }
        st.fire = order;
        st.target = 0;
    }

    /// Where retreating units go: beside the Core, or the map center
    /// without one.
    pub fn retreat_point(&self) -> V2 {
        match self.core_id {
            Some(_) => self.core_pos + V2::new(0.0, 9.0),
            None => self.core_pos,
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
        check_place(
            &self.terrain,
            &self.cell_kind,
            &self.belt_occ,
            &self.deposits,
            kind,
            a,
            b,
        )
    }

    /// The structures of the side being stepped, as the front end sees them.
    pub fn own_views(&self) -> Vec<StructView> {
        self.views(|s| s.side == self.side)
    }

    /// The structures `pick` takes, as the front end sees them.
    pub fn views(&self, pick: impl Fn(&Structure) -> bool) -> Vec<StructView> {
        self.structures
            .iter()
            .flatten()
            .filter(|s| pick(s))
            .map(|s| {
                let mut v = StructView::of(s, &self.terrain);
                v.on_net = self.on_net(s.id);
                v
            })
            .collect()
    }

    /// Guns standing on the ground where a new wall runs into them go up
    /// onto a tower of wall height, so the wall joins them.
    fn raise_joined_guns(&mut self, a: V2, b: V2) {
        for c in crate::structures::wall_cells(&self.terrain, a, b) {
            let Some(&occ) = self.occupant.get(c) else {
                continue;
            };
            if occ == 0 {
                continue;
            }
            if let Some(Some(g)) = self.structures.get_mut(occ as usize - 1) {
                if g.side == self.side && g.kind.weapon().is_some() && !g.on_wall {
                    g.on_wall = true;
                    g.tower = true;
                }
            }
        }
    }

    /// Places a construction site if the spot is valid. Guns placed over
    /// wall cells take those cells over and stand on the wall. Conveyors
    /// link into the network at their ends.
    pub fn place(&mut self, kind: StructKind, a: V2, b: V2, yaw: f32) -> Result<u32, PlaceError> {
        if kind == StructKind::Conveyor {
            // Square into every port: up to three chained conveyors.
            let plans = plan_route(&self.terrain, &self.cell_kind, &self.own_views(), a, b)?;
            let mut laid: Option<(u32, u32)> = None;
            for mut plan in plans {
                if let Some((_, end)) = laid {
                    plan.from = Link::Belt(end);
                }
                let (a, b) = self.lay_belt(plan);
                self.clear_trees(a);
                self.clear_trees(b);
                laid = Some((a, b));
            }
            return Ok(laid.expect("a route has a conveyor").0);
        }
        let id = self.place_site(kind, a, b, yaw)?;
        self.clear_trees(id);
        Ok(id)
    }

    /// Building clears the trees under it (a conveyor: along its line).
    fn clear_trees(&mut self, id: u32) {
        let Some(s) = self.structure(id) else {
            return;
        };
        let mut cells = s.cells.clone();
        if s.kind == StructKind::Conveyor {
            cells = crate::structures::wall_cells(&self.terrain, s.a, s.b);
        }
        if cells.iter().any(|&c| self.trees.get(c) == Some(&true)) {
            let t = Arc::make_mut(&mut self.trees);
            for c in cells {
                if let Some(v) = t.get_mut(c) {
                    *v = false;
                }
            }
        }
    }

    fn place_site(&mut self, kind: StructKind, a: V2, b: V2, yaw: f32) -> Result<u32, PlaceError> {
        if kind == StructKind::Conveyor {
            let plan = plan_belt(&self.terrain, &self.cell_kind, &self.own_views(), a, b)?;
            return Ok(self.lay_belt(plan).0);
        }
        if kind == StructKind::Core && self.core_id.is_some() {
            return Err(PlaceError::Occupied);
        }
        let (center, cells) = self.check_place(kind, a, b)?;
        // No gun goes onto another miner's wall.
        for &c in &cells {
            let occ = self.occupant[c];
            if occ != 0 && self.structure(occ - 1).is_some_and(|s| s.side != self.side) {
                return Err(PlaceError::Occupied);
            }
        }
        if !self.free_power() {
            if kind.is_generator() && self.site_generator().is_some_and(|g| g != kind) {
                return Err(PlaceError::WrongSite);
            }
            let mines = if kind.is_field() {
                let (lo, hi) = field_rect(&self.terrain, a, b);
                field_mines(lo, hi, field_spacing(yaw)).len()
            } else {
                0
            };
            let mw = crate::power::load_of(kind, 0.0, 1, crate::upgrades::Addon::None, mines);
            self.count_power();
            if !self.power.fits(mw) {
                return Err(PlaceError::NoPower);
            }
        }
        if kind.on_ground() {
            return Ok(self.dig(kind, a, b, yaw, center, cells));
        }
        let crystals = kind.crystal_cost();
        if crystals > 0.0 && !self.debug {
            if self.bank.crystals < crystals {
                return Err(PlaceError::NoCrystals);
            }
            self.bank.crystals -= crystals;
        }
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
        let wall = kind == StructKind::Wall;
        let (a, b) = if wall { (a, b) } else { (center, center) };
        let pos = if wall { a.lerp(b, 0.5) } else { center };
        let mut s = Structure::new(id, kind, pos, a, b, yaw, cells.clone());
        s.side = self.side;
        s.on_wall = on_wall;
        if wall {
            s.eco.cost = (a.dist(b) * crate::tuning::get().wall_ore_per_m).ceil();
        }
        s.eco.deposit = deposit_for(&self.deposits, kind, center);
        if kind == StructKind::Core {
            s.finish();
        }
        self.set_cells(&cells, id + 1, kind as u8, kind.breach_cost());
        self.structures.push(Some(s));
        if wall {
            self.raise_joined_guns(a, b);
        }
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
        self.links_dirty = true;
        self.mods_dirty = true;
        Ok(id)
    }

    /// Places a trench or a mine field site. Mine fields take their mine
    /// spacing in `yaw` (meters; 0 for the default).
    fn dig(
        &mut self,
        kind: StructKind,
        a: V2,
        b: V2,
        yaw: f32,
        center: V2,
        cells: Vec<usize>,
    ) -> u32 {
        let id = self.structures.len() as u32;
        let (a, b) = if kind.is_field() {
            field_rect(&self.terrain, a, b)
        } else {
            (a, b)
        };
        let face = if kind == StructKind::Trench {
            (b - a).angle()
        } else {
            0.0
        };
        let mut s = Structure::new(id, kind, center, a, b, face, cells.clone());
        s.side = self.side;
        if kind == StructKind::Trench {
            s.eco.cost = (a.dist(b) * crate::tuning::get().trench_ore_per_m).ceil();
        } else {
            s.spacing = field_spacing(yaw);
            s.eco.cost = field_mines(a, b, s.spacing).len() as f32 * kind.mine_ore();
        }
        let ck = Arc::make_mut(&mut self.cell_kind);
        for &c in &cells {
            ck[c] = kind as u8;
        }
        self.structures.push(Some(s));
        self.traps_dirty = true;
        id
    }

    /// Places a structure already built, guns with full magazines
    /// (starting bases and tests).
    pub fn place_built(&mut self, kind: StructKind, a: V2, b: V2, yaw: f32) -> Option<u32> {
        // Already built: no crystals are charged.
        let debug = std::mem::replace(&mut self.debug, true);
        let placed = self.place(kind, a, b, yaw);
        self.debug = debug;
        let id = placed.ok()?;
        let s = self.structures[id as usize].as_mut()?;
        s.finish();
        if let Some(w) = kind.weapon() {
            s.eco.mag = magazine(w);
        }
        self.links_dirty = true;
        Some(id)
    }

    pub(crate) fn set_cells(&mut self, cells: &[usize], occ: u32, kind: u8, breach: f32) {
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
    /// event (and defeat for the Core); otherwise (demolished) half the ore
    /// spent on it comes back.
    pub fn remove_structure(&mut self, id: u32, destroyed: bool) {
        let Some(s) = self.structures.get_mut(id as usize).and_then(|s| s.take()) else {
            return;
        };
        self.unlink(&s);
        if s.kind.on_ground() {
            let ck = Arc::make_mut(&mut self.cell_kind);
            for &c in &s.cells {
                ck[c] = NO_STRUCT;
            }
            self.traps_dirty = true;
        } else if s.kind != StructKind::Conveyor {
            self.set_cells(&s.cells, 0, NO_STRUCT, 0.0);
            self.fields_dirty = true;
        }
        if destroyed {
            if s.side == PLAYER {
                if s.kind != StructKind::Conveyor {
                    self.structures_lost += 1;
                }
                self.report_lost(s.kind, s.pos);
            }
            if s.side == PLAYER || self.fog.visible(s.pos) {
                let y = self.terrain.height_at(s.pos);
                self.events.push(Event::StructureDied {
                    id,
                    kind: s.kind,
                    side: s.side,
                    at: [s.pos.x, y, s.pos.y],
                });
            }
        } else {
            self.bank.ore += s.eco.paid * 0.5;
            self.bank.crystals += s.kind.crystal_cost() * 0.5;
        }
        if s.kind == StructKind::Wall && s.addon != crate::upgrades::Addon::None {
            self.traps_dirty = true;
        }
        if Some(id) == self.core_id {
            self.core_id = None;
            if destroyed {
                self.defeated = true;
            }
        } else if s.kind == StructKind::Core && s.side != PLAYER {
            self.miner_falls(s.side, s.pos);
        }
    }

    /// Links two structures with a built conveyor (starting bases).
    pub(crate) fn belt_built(&mut self, from: u32, to: u32) -> Option<u32> {
        let a = self.structure(from)?.pos;
        let b = self.structure(to)?.pos;
        let plan = plan_belt(&self.terrain, &self.cell_kind, &self.own_views(), a, b).ok()?;
        Some(self.add_belt(plan, true))
    }

    /// Lands the colony at a site: the Core, a nuclear reactor, a large drill
    /// on the site's deposit, a munitions plant, a small factory, two machine guns, the
    /// conveyors between them, and the crew. Starts the Hive's countdown.
    pub fn land(&mut self, site: usize) {
        if self.landed.is_some() || self.core_id.is_some() {
            return;
        }
        let Some(st) = self.map.sites.get(site).cloned() else {
            return;
        };
        self.landed = Some(site);
        let taken = self.pick_miner_sites(site);
        self.deposits = self.map.share_ore(&taken);
        let c = st.pos;
        let dep = self.deposits[st.deposit].pos;
        let fwd = (self.map.hive_center - c).norm();
        let side = (dep - c).norm();
        let face = fwd.angle();
        let core = self.place_built(StructKind::Core, c, c, 0.0);
        let drill = self.place_built(StructKind::DrillLarge, dep, dep, side.angle());
        let plant_at = c - side * 16.0;
        let plant = self.place_built(StructKind::MunitionsPlant, plant_at, plant_at, face);
        let fac_at = c - fwd * 18.0;
        let _ = self.place_built(StructKind::Factory, fac_at, fac_at, (-fwd).angle());
        let g1 = c + fwd * 16.0 - side * 7.0;
        let g2 = c + fwd * 16.0 + side * 7.0;
        let mg1 = self.place_built(StructKind::MachineGun, g1, g1, face);
        let mg2 = self.place_built(StructKind::MachineGun, g2, g2, face);
        let re_at = c - fwd * 31.0;
        let _ = self.place_built(StructKind::Reactor, re_at, re_at, face);
        self.power.metered = true;
        if let (Some(core), Some(drill), Some(plant), Some(mg1), Some(mg2)) =
            (core, drill, plant, mg1, mg2)
        {
            self.belt_built(drill, core);
            self.belt_built(core, plant);
            self.belt_built(plant, mg1);
            self.belt_built(mg1, mg2);
        }
        self.recompute_links();
        let (crew, walkers) = (self.mission.start_crew, self.mission.start_walkers);
        if crew > 0 {
            self.spawn_group(UnitKind::Crew, c - fwd * 9.0, crew, 3.0);
        }
        if walkers > 0 {
            self.spawn_group(UnitKind::Walker, c + fwd * 9.0, walkers, 4.0);
        }
        self.spawner.start(self.tick);
        self.place_nests();
        self.land_miners(&taken[1..]);
        self.measure_reach();
        self.fields_dirty = true;
    }

    /// The milestone 2 test base: Core, buildings, and a wall ring with
    /// four gaps, guns on the wall and mortars behind it, all built. Guns
    /// never run dry here.
    pub fn build_fortress(&mut self) {
        use std::f32::consts::{FRAC_PI_2, TAU};
        self.infinite_ammo = true;
        self.power.metered = false;
        if self.landed.is_none() && !self.map.sites.is_empty() {
            self.landed = Some(0);
        }
        // Gaps face east, south, west and north.
        let c = self.core_pos;
        let at = |x: f32, z: f32| c + V2::new(x, z);
        let _ = self.place_built(StructKind::Core, at(0.0, 0.0), at(0.0, 0.0), 0.0);
        let _ = self.place_built(StructKind::DrillLarge, at(18.0, -6.0), at(18.0, -6.0), 0.0);
        let _ = self.place_built(
            StructKind::MunitionsPlant,
            at(-17.0, -5.0),
            at(-17.0, -5.0),
            0.0,
        );
        let _ = self.place_built(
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
                let _ = self.place_built(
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
                let _ = self.place_built(kind, p, p, a);
            }
        }
        for k in 0..6 {
            let a = TAU * (k as f32 + 0.5) / 6.0;
            let p = c + V2::from_angle(a) * 26.0;
            let _ = self.place_built(StructKind::Mortar, p, p, a);
        }
        self.recompute_links();
    }

    /// Direction from the Core to the nearest nest (+x without one).
    fn toward_nest(&self) -> V2 {
        let c = self.core_pos;
        let u = &self.units;
        (0..u.len())
            .filter(|&i| u.kind[i].is_nest())
            .map(|i| u.pos[i])
            .min_by(|a, b| a.dist(c).total_cmp(&b.dist(c)))
            .map_or(V2::new(1.0, 0.0), |p| (p - c).norm())
    }

    /// The milestone 7 test gun (see [`Command::TestGun`]). Returns its id.
    pub fn build_test_gun(&mut self, kind: StructKind, ammo: crate::weapons::Ammo) -> Option<u32> {
        kind.weapon()?;
        self.power.metered = false;
        self.infinite_ammo = true;
        let f = self.toward_nest();
        let c = self.core_pos;
        for k in 0..10 {
            let p = c + f * (20.0 + 2.0 * k as f32);
            if let Some(id) = self.place_built(kind, p, p, f.angle()) {
                if let Some(Some(s)) = self.structures.get_mut(id as usize) {
                    if kind.weapon().is_some_and(crate::weapons::Ammo::fits) {
                        s.ammo = ammo;
                    }
                }
                self.recompute_links();
                return Some(id);
            }
        }
        None
    }

    /// The milestone 6 test line (see [`Command::TestLine`]): five machine
    /// guns about 24 m out from the Core toward the nearest nest; with
    /// `energy`, two lancers, a heavy cannon and two arc projectors in the
    /// same line. Each gun takes the first free spot inward from its planned
    /// one.
    pub fn build_test_line(&mut self, energy: bool) {
        self.power.metered = false;
        self.infinite_ammo = true;
        let c = self.core_pos;
        let f = self.toward_nest().angle();
        let mut plan = Vec::new();
        if energy {
            plan.extend([
                (StructKind::HeavyCannon, 0.0, 22.0),
                (StructKind::Lancer, -0.27, 24.0),
                (StructKind::Lancer, 0.27, 24.0),
                (StructKind::ArcProjector, -0.6, 25.0),
                (StructKind::ArcProjector, 0.6, 25.0),
            ]);
        }
        for k in 0..5 {
            plan.push((StructKind::MachineGun, (k as f32 - 2.0) * 0.18, 27.0));
        }
        for (kind, da, r) in plan {
            for k in 0..8 {
                let p = c + V2::from_angle(f + da) * (r - 2.0 * k as f32);
                if self.place_built(kind, p, p, f).is_some() {
                    break;
                }
            }
        }
        self.recompute_links();
    }

    /// Builds missing flow fields for every point a unit is ordered to, and
    /// drops fields no order uses. Field builds run in parallel. After a
    /// structure change, rebuilds the Core field and drops the rest.
    pub fn update_fields(&mut self) {
        use rayon::prelude::*;
        let changed = std::mem::take(&mut self.fields_dirty);
        if changed {
            self.fields.clear();
        }
        self.update_ways(changed);
        if changed {
            self.update_routes();
        }
        let mut needed: Vec<usize> = Vec::new();
        let u = &self.units;
        for i in 0..u.len() {
            // Other miners' garrisons never leave the sight of their post.
            if u.side[i] != PLAYER && matches!(u.order[i], Order::Hold { .. }) {
                continue;
            }
            if let Some(c) = u.order[i].goal().and_then(|p| self.terrain.cell_of(p)) {
                needed.push(c);
            }
            // Patrols need both ends.
            if let Order::Patrol { a, b, .. } = u.order[i] {
                for p in [a, b] {
                    if let Some(c) = self.terrain.cell_of(p) {
                        needed.push(c);
                    }
                }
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
        // Each node's wave this tick is one sentry wave.
        let mut waves: Vec<(V2, u32)> = Vec::new();
        for (kind, at, n, spread) in self.spawner.tick(tick) {
            let prey = self.prey_from(at);
            let id = if prey != PLAYER || spread == crate::spawner::TRICKLE_SPREAD {
                0
            } else if let Some(&(_, id)) = waves.iter().find(|(p, _)| *p == at) {
                id
            } else {
                let id = self.sentry.open(at.dist(self.core_pos), tick);
                self.sentry.extend(id, self.route_ticks());
                waves.push((at, id));
                id
            };
            let from = self.units.len();
            self.spawn_group_tagged(kind, at, n, spread, id);
            self.units.prey[from..].fill(prey);
            // The trickle always takes the shortest path.
            if id != 0 {
                self.take_route(from);
            }
        }
        for (at, count) in std::mem::take(&mut self.spawner.launched) {
            let y = self.terrain.height_at(at);
            self.events.push(Event::WaveLaunched {
                at: [at.x, y, at.y],
                count,
                prey: self.prey_from(at),
            });
        }
    }

    /// Units of a team, nests and other miners' not counted.
    pub fn count_team(&self, team: Team) -> usize {
        let u = &self.units;
        (0..u.len())
            .filter(|&i| u.team[i] == team && !u.kind[i].is_nest())
            .filter(|&i| team == Team::Hive || u.side[i] == PLAYER)
            .count()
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
                Order::Patrol { .. } => 3,
                Order::Guard { .. } => 4,
                Order::Attack { .. } => 5,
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

/// Placement check shared by the core and the front end (which holds
/// copies of `cell_kind` and `belt_occ` from the snapshot). Conveyors are
/// checked by [`crate::economy::plan_belt`].
pub fn check_place(
    t: &Terrain,
    cell_kind: &[u8],
    belt_occ: &[u32],
    deposits: &[Deposit],
    kind: StructKind,
    a: V2,
    b: V2,
) -> Result<(V2, Vec<usize>), PlaceError> {
    let gun = kind.weapon().is_some();
    if kind.on_ground() {
        let (center, cells) = if kind == StructKind::Trench {
            let len = a.dist(b);
            if len < WALL_MIN {
                return Err(PlaceError::TooShort);
            }
            if len > WALL_MAX {
                return Err(PlaceError::TooLong);
            }
            (a.lerp(b, 0.5), wall_cells(t, a, b))
        } else {
            let (lo, hi) = field_rect(t, a, b);
            let (w, h) = (hi.x - lo.x, hi.y - lo.y);
            if w.max(h) < FIELD_MIN {
                return Err(PlaceError::TooShort);
            }
            if w.max(h) > FIELD_MAX {
                return Err(PlaceError::TooLong);
            }
            (lo.lerp(hi, 0.5), field_cells(t, lo, hi))
        };
        if cells.contains(&usize::MAX) {
            return Err(PlaceError::OffMap);
        }
        if cells.iter().any(|&c| t.wet[c]) {
            return Err(PlaceError::Water);
        }
        if cells.iter().any(|&c| t.blocked[c]) {
            return Err(PlaceError::Rock);
        }
        if cells.iter().any(|&c| cell_kind[c] != NO_STRUCT) {
            return Err(PlaceError::Occupied);
        }
        if cells
            .iter()
            .any(|&c| belt_occ.get(c).is_some_and(|&b| b != 0))
        {
            return Err(PlaceError::OnConveyor);
        }
        return Ok((center, cells));
    }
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
        if cells.iter().any(|&c| t.wet[c]) {
            return Err(PlaceError::Water);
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
    if cells.iter().any(|&c| t.wet[c]) {
        return Err(PlaceError::Water);
    }
    if cells.iter().any(|&c| t.blocked[c]) {
        return Err(PlaceError::Rock);
    }
    for &c in &cells {
        let k = cell_kind[c];
        if k == NO_STRUCT {
            if belt_occ.get(c).is_some_and(|&b| b != 0) {
                return Err(PlaceError::OnConveyor);
            }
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
    if kind.mines().is_some() && deposit_for(deposits, kind, center).is_none() {
        return Err(PlaceError::NoDeposit);
    }
    Ok((center, cells))
}
