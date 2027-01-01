//! What the front end reads after each tick.
//!
//! Render data is built on the worker pool in Godot's MultiMesh buffer layout
//! (3D transform, 12 floats, then custom data, 4 floats), so the main thread
//! only copies one buffer per unit kind to the renderer.

use crate::economy::{
    magazine, Item, Link, SiteStatus, Status, ALL_ITEMS, LINES, LINE_AMMO, LINE_OFFSET, PROD_STATS,
};
use crate::kinds::{Team, UnitKind};
use crate::miners::{ALIENS, PLAYER};
use crate::structures::FireOrder;
use crate::structures::{StructKind, Structure};
use crate::tick::StageTimes;
use crate::upgrades::{Addon, ResearchState, UpKind};
use crate::world::{Event, World};
use rayon::prelude::*;
use std::sync::Arc;

/// Floats per instance: 12 for the transform, 4 for custom data.
pub const INSTANCE_FLOATS: usize = 16;
/// Added to the wounds of another miner's units, for their color.
pub const OTHER_MINER: f32 = 512.0;

#[derive(Clone, Debug, Default)]
pub struct RenderBatch {
    pub kind: Option<UnitKind>,
    pub count: usize,
    /// `count * INSTANCE_FLOATS` floats. Custom data is
    /// (previous x - x, previous z - z, wounds, previous heading - heading)
    /// so a shader can interpolate between ticks and draw wounds (`Units::wounds`
    /// as a float, exact in half precision).
    pub buffer: Vec<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct ColonyUnit {
    pub id: u64,
    pub kind: UnitKind,
    pub pos: [f32; 3],
    pub prev: [f32; 3],
    /// 0 idle, 1 move, 2 hold, 3 patrol, 4 guard, 5 attack.
    pub order: u8,
    /// Ammunition carried, 0 to 1 (1 for units that never run dry).
    pub ammo: f32,
    /// Seconds until its ability is ready, and seconds left of its effect.
    pub ability_cd: f32,
    pub boost: f32,
    pub flare_cd: f32,
}

/// A structure as the front end draws it.
#[derive(Clone, Copy, Debug, Default)]
pub struct StructView {
    pub id: u32,
    pub kind: StructKind,
    pub pos: [f32; 3],
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub yaw: f32,
    pub aim: f32,
    pub prev_aim: f32,
    pub hp: f32,
    pub on_wall: bool,
    pub built: bool,
    /// Construction progress, 0 to 1.
    pub progress: f32,
    /// Conveyor sites: built from the end toward the start. Conveyor and
    /// hub sites: a worker stands by.
    pub from_end: bool,
    pub helped: bool,
    pub status: Status,
    /// Magazine fill, 0 to 1 (guns).
    pub mag: f32,
    /// Conveyors that can still join it.
    pub free_ports: u8,
    /// Conveyors: nothing feeds the start / the end leads nowhere.
    pub start_free: bool,
    pub end_free: bool,
    /// Joined to the Core by conveyor.
    pub on_net: bool,
    pub wants: u8,
    pub provides: u8,
    /// Item bits that can be had here (see `Eco::reach`).
    pub reach: u8,
    /// Factories: units queued and progress on the first.
    pub queue: u8,
    pub queue_t: f32,
    /// Conveyors: the most items per minute one line can carry; per line
    /// (ammunition, resources) the items per minute delivered, the share of
    /// time it was backed up, and which way it runs (see `Line`).
    pub max_rate: f32,
    pub rate: [f32; LINES],
    pub stall: [f32; LINES],
    pub flow: [i8; LINES],
    /// Guns: fire order code (see `FireOrder::code`).
    pub fire: u8,
    /// Core and depots: the state of their area.
    pub site: SiteStatus,
    /// Hubs and conveyors: item bits let through. Hubs: outputs in order.
    pub filter: u8,
    pub priority: bool,
    /// Depots: ore and crates in stock, and their targets.
    pub stock_ore: f32,
    pub stock_ammo: u16,
    pub target_ore: u16,
    pub target_ammo: u16,
    /// Upgrade levels and wall add-on (see `upgrades`).
    pub level: u8,
    pub speed_level: u8,
    pub addon: Addon,
    /// Mines armed, of all mines on the wall.
    pub mines_armed: u8,
    pub mines: u8,
    /// Mine fields: meters between mines, and which mines are armed (bit
    /// k of word k / 64).
    pub spacing: f32,
    pub mine_mask: [u64; 3],
    /// Loaded ammunition.
    pub ammo: crate::weapons::Ammo,
    /// Upgrade in progress: 0 none, 1 level, 2 speed, 3 add-on; the add-on
    /// it fits; progress 0 to 1 (0 until the kit arrives); kit in place.
    pub upgrading: u8,
    pub up_addon: Addon,
    pub up_progress: f32,
    pub up_kit: bool,
    /// Seconds until the gun's ability is ready; 1 while a barrage fires.
    pub ability_cd: f32,
    pub barrage: bool,
    /// MW it uses.
    pub mw: f32,
}

impl StructView {
    pub fn of(s: &Structure, t: &crate::terrain::Terrain) -> StructView {
        let e = &s.eco;
        let belt = e.belt.as_deref();
        let start_free = belt.is_some_and(|b| b.from == Link::None);
        let end_free = belt.is_some_and(|b| b.to == Link::None);
        let lines = |f: fn(&crate::economy::Line) -> f32| {
            belt.map_or([0.0; LINES], |b| [f(&b.lines[0]), f(&b.lines[1])])
        };
        StructView {
            on_net: false,
            id: s.id,
            kind: s.kind,
            pos: [s.pos.x, t.height_at(s.pos), s.pos.y],
            a: [s.a.x, s.a.y],
            b: [s.b.x, s.b.y],
            yaw: s.yaw,
            aim: s.aim,
            prev_aim: s.prev_aim,
            hp: (s.hp / s.max_hp()).clamp(0.0, 1.0),
            on_wall: s.on_wall,
            built: e.built,
            progress: e.progress(),
            from_end: e.from_end,
            helped: e.helped,
            status: e.status,
            mag: s.kind.weapon().map_or(0.0, |w| {
                if magazine(w) > 0.0 {
                    (e.mag / magazine(w)).clamp(0.0, 1.0)
                } else {
                    1.0
                }
            }),
            free_ports: s.ports().saturating_sub(e.ins.len() + e.outs.len()) as u8,
            start_free,
            end_free,
            wants: e.wants,
            provides: e.provides,
            reach: e.reach,
            queue: e.queue.len() as u8,
            queue_t: match e.queue.first() {
                Some(k) if e.queue_paid => e.queue_t / k.build_cost().2.max(0.1),
                _ => 0.0,
            },
            max_rate: belt.map_or(0.0, |b| b.max_rate()),
            rate: lines(|l| l.rate),
            stall: lines(|l| l.stall),
            flow: belt.map_or([0; LINES], |b| [b.lines[0].flow, b.lines[1].flow]),
            fire: s.fire.code(),
            site: e.site,
            filter: !e.block & ALL_ITEMS,
            priority: e.priority,
            stock_ore: e.ore,
            stock_ammo: e.store[Item::Ammo as usize],
            target_ore: e.target[Item::Ore as usize],
            target_ammo: e.target[Item::Ammo as usize],
            level: s.level,
            speed_level: s.speed_level,
            addon: s.addon,
            mines_armed: s.mines.iter().filter(|m| **m).count() as u8,
            mines: s.mines.len() as u8,
            spacing: s.spacing,
            ammo: s.ammo,
            mine_mask: {
                let mut m = [0u64; 3];
                for (k, &on) in s.mines.iter().enumerate().take(192) {
                    if on {
                        m[k / 64] |= 1 << (k % 64);
                    }
                }
                m
            },
            upgrading: match s.upgrade.map(|u| u.what) {
                None => 0,
                Some(UpKind::Level) => 1,
                Some(UpKind::Speed) => 2,
                Some(UpKind::Addon(_)) => 3,
                Some(UpKind::Tier) => 4,
            },
            up_addon: match s.upgrade.map(|u| u.what) {
                Some(UpKind::Addon(a)) => a,
                _ => Addon::None,
            },
            up_progress: s
                .upgrade
                .map_or(0.0, |u| (u.paid / u.cost.max(1.0)).clamp(0.0, 1.0)),
            up_kit: s.upgrade.is_some_and(|u| u.kit),
            ability_cd: s.ability_cd,
            barrage: s.barrage.is_some(),
            mw: crate::power::load(s),
        }
    }
}

/// Floats per item on a belt: x, y, z, previous x - x, previous z - z, kind.
pub const ITEM_FLOATS: usize = 6;

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub tick: u64,
    pub times: StageTimes,
    /// Milliseconds to build this snapshot.
    pub snapshot_ms: f32,
    pub threads: usize,
    pub colony_units: usize,
    pub hive_units: usize,
    /// One batch per [`UnitKind`], indexed by `kind as usize`.
    pub batches: Vec<RenderBatch>,
    /// Every Colony unit, for selection: id bits, kind, and position this
    /// tick and last tick as (x, ground height, z).
    pub colony: Vec<ColonyUnit>,
    pub structures: Vec<StructView>,
    /// The other miners' structures the player has seen, and their bases.
    pub miner_structures: Vec<StructView>,
    pub miners: Vec<crate::miners::MinerView>,
    /// Arcing shells in flight, (x, height, z).
    pub shells: Vec<[f32; 3]>,
    /// What happened this tick.
    pub events: Vec<Event>,
    /// Structure kind per navigation cell (see `World::cell_kind`).
    pub cell_kind: Arc<Vec<u8>>,
    /// Cells with trees (see `World::trees`).
    pub trees: Arc<Vec<bool>>,
    /// Core HP fraction; 0 once destroyed.
    pub core_hp: f32,
    pub defeated: bool,
    pub spawning: bool,
    /// Seconds to the next scheduled wave.
    pub next_wave_s: f32,
    /// Spawn escalation: current multiplier, seconds to the next step (0
    /// when off), and the settings.
    pub spawn_scale: f32,
    pub next_escalation_s: f32,
    pub escalate_every_s: f32,
    pub escalate_factor: f32,
    /// Wave plan: (curve index, seconds into it, holding its last bar,
    /// supply per wave now), when one is set.
    pub plan: Option<(usize, f32, bool, f32)>,
    /// Sentry: difficulty, multiplier on waves, last wave's score.
    pub difficulty: crate::sentry::Difficulty,
    pub sentry_mult: f32,
    pub sentry_score: Option<f32>,
    /// Hive tactics: whether it adapts, progress to its next change (0 to
    /// 1), how fast the wave score fell as a multiple of the designed rate,
    /// whether waves take a way around, surge waves still to come and their
    /// size factor.
    pub adapts: bool,
    pub adapt: f32,
    pub adapt_rate: f32,
    pub flanking: bool,
    pub surge_waves: u32,
    pub surge_size: f32,
    /// Conveyor per navigation cell (see `World::belt_occ`).
    pub belt_occ: Arc<Vec<u32>>,
    /// Items on belts, `ITEM_FLOATS` each.
    pub items: Vec<f32>,
    pub ore: f32,
    pub crystals: f32,
    pub power: crate::power::Power,
    /// Generator the landing site suits (see `World::site_generator`).
    pub generator: Option<StructKind>,
    /// Rounds in all magazines, and their capacity.
    pub ammo: f32,
    pub ammo_cap: f32,
    pub landed: Option<usize>,
    pub debug: bool,
    /// Most waves sent by any one node (the current wave number).
    pub waves_sent: u32,
    /// Guns with an order other than free fire.
    pub fire_orders: Vec<(u32, FireOrder)>,
    /// See `World::won`, `World::quota` and `World::can_leave`.
    pub won: bool,
    pub quota: f32,
    pub can_leave: bool,
    pub settled: Option<crate::victory::Settlement>,
    /// The battle report so far.
    pub report: crate::report::Report,
    /// Nest spots as (x, z, HP fraction, 0 once destroyed), and how many
    /// stand.
    pub nests: Vec<[f32; 3]>,
    pub nests_left: u32,
    /// Production over the last minute and since landing (see
    /// `economy::Prod`).
    pub prod_minute: [f32; PROD_STATS],
    pub prod_total: [f32; PROD_STATS],
    /// Per whole minute, oldest first, `PROD_STATS` floats each (see
    /// `Prod::minutes`).
    pub prod_history: Vec<f32>,
    /// See `World::ratios`.
    pub ratios: [f32; crate::economy::RATIOS],
    pub research: ResearchState,
    /// Fog of war per cell (see `fog`), and whether it is off.
    pub fog: Vec<u8>,
    /// Spawn nodes as the colony knows them, and Hive groups in sight.
    pub threats: Vec<crate::threats::Threat>,
    pub groups: Vec<crate::threats::Group>,
    pub fog_off: bool,
    /// Tunnels the colony knows about (see `hive::TunnelView`).
    pub tunnels: Vec<crate::hive::TunnelView>,
}

/// Model forward is -Z (Godot convention). Our heading `a` points along
/// (cos a, sin a) in the XZ plane, so the yaw about +Y is `-a - PI/2`.
#[inline]
fn yaw(heading: f32) -> f32 {
    -heading - std::f32::consts::FRAC_PI_2
}

impl Snapshot {
    pub fn build(world: &World, times: StageTimes, threads: usize) -> Snapshot {
        let start = std::time::Instant::now();
        let u = &world.units;
        let mut per_kind: Vec<Vec<u32>> = vec![Vec::new(); UnitKind::COUNT];
        // Hive units outside the Colony's sight are not drawn.
        for (i, k) in u.kind.iter().enumerate() {
            if u.side[i] != PLAYER && !world.fog.visible(u.pos[i]) {
                continue;
            }
            per_kind[*k as usize].push(i as u32);
        }
        let batches = UnitKind::ALL
            .iter()
            .map(|&kind| {
                let idx = &per_kind[kind as usize];
                let mut buffer = vec![0.0f32; idx.len() * INSTANCE_FLOATS];
                buffer
                    .par_chunks_mut(INSTANCE_FLOATS)
                    .zip(idx.par_iter())
                    .with_min_len(1024)
                    .for_each(|(out, &i)| {
                        let i = i as usize;
                        let p = u.pos[i];
                        let pp = u.prev_pos[i];
                        let y = world.terrain.height_at(p);
                        let (s, c) = yaw(u.heading[i]).sin_cos();
                        out.copy_from_slice(&[
                            c,
                            0.0,
                            s,
                            p.x,
                            0.0,
                            1.0,
                            0.0,
                            y,
                            -s,
                            0.0,
                            c,
                            p.y,
                            pp.x - p.x,
                            pp.y - p.y,
                            // Another miner's unit: drawn in their color.
                            u.wounds[i] as f32
                                + if u.side[i] == PLAYER || u.side[i] == ALIENS {
                                    0.0
                                } else {
                                    OTHER_MINER
                                },
                            crate::math::angle_diff(u.prev_heading[i], u.heading[i]),
                        ]);
                    });
                RenderBatch {
                    kind: Some(kind),
                    count: idx.len(),
                    buffer,
                }
            })
            .collect();
        let colony = (0..u.len())
            .filter(|&i| u.side[i] == PLAYER)
            .map(|i| {
                let at = |p: crate::math::V2| [p.x, world.terrain.height_at(p), p.y];
                ColonyUnit {
                    id: u.id[i].to_bits(),
                    kind: u.kind[i],
                    pos: at(u.pos[i]),
                    prev: at(u.prev_pos[i]),
                    ammo: u.kind[i]
                        .magazine()
                        .map_or(1.0, |m| (u.ammo[i] / m).clamp(0.0, 1.0)),
                    ability_cd: u.ability_cd[i],
                    boost: u.boost[i],
                    flare_cd: u.flare_cd[i],
                    order: match u.order[i] {
                        crate::units::Order::Idle => 0,
                        crate::units::Order::Move(_) => 1,
                        crate::units::Order::Hold { .. } => 2,
                        crate::units::Order::Patrol { .. } => 3,
                        crate::units::Order::Guard { .. } => 4,
                        crate::units::Order::Attack { .. } => 5,
                    },
                }
            })
            .collect();
        let (ammo, ammo_cap) = world.ammo_totals();
        Snapshot {
            tick: world.tick,
            times,
            snapshot_ms: start.elapsed().as_secs_f32() * 1000.0,
            threads,
            colony_units: world.count_team(Team::Colony),
            hive_units: world.count_team(Team::Hive),
            batches,
            colony,
            structures: world.own_views(),
            miner_structures: world.views(|s| world.shows(s)),
            miners: world.miner_views(),
            shells: world
                .projectiles
                .iter()
                .filter(|p| p.weapon.stats().speed == 0.0)
                .map(|p| p.at(world.terrain.height_at(p.to)))
                .collect(),
            events: world.events.clone(),
            cell_kind: world.cell_kind.clone(),
            trees: world.trees.clone(),
            core_hp: world
                .core_id
                .and_then(|id| world.structure(id))
                .map_or(0.0, |c| c.hp / c.max_hp()),
            defeated: world.defeated,
            spawning: world.spawner.enabled,
            next_wave_s: world.spawner.next_wave_in(world.tick).unwrap_or(0.0),
            spawn_scale: world.spawner.scale(),
            next_escalation_s: world.spawner.next_escalation_in().unwrap_or(0.0),
            escalate_every_s: world.spawner.config.escalate_every_s,
            escalate_factor: world.spawner.config.escalate_factor,
            difficulty: world.sentry.difficulty,
            sentry_mult: world.sentry.mult,
            sentry_score: world.sentry.last_score,
            adapts: world.adapts(),
            adapt: (world.tactics.pressure / crate::tuning::get().adapt_after.max(1e-3)).min(1.0),
            adapt_rate: world.tactics.rate(),
            flanking: world.tactics.current != 0,
            surge_size: world.spawner.surge_size,
            surge_waves: world
                .spawner
                .nodes
                .iter()
                .map(|n| n.surge_waves)
                .max()
                .unwrap_or(0),
            plan: world
                .spawner
                .plan_status()
                .map(|(p, supply)| (p.curve, p.t, p.holding, supply)),
            belt_occ: world.belt_occ.clone(),
            items: belt_items(world),
            ore: world.bank.ore,
            crystals: world.bank.crystals,
            power: crate::power::Power {
                metered: !world.free_power(),
                ..world.power
            },
            generator: world.site_generator(),
            ammo,
            ammo_cap,
            landed: world.landed,
            debug: world.debug,
            waves_sent: world
                .spawner
                .nodes
                .iter()
                .map(|n| n.waves_sent)
                .max()
                .unwrap_or(0),
            fire_orders: world
                .structures
                .iter()
                .flatten()
                .filter(|s| s.fire != FireOrder::Free)
                .map(|s| (s.id, s.fire.clone()))
                .collect(),
            won: world.won,
            quota: world.quota(),
            can_leave: world.can_leave(),
            settled: world.settled,
            report: world.report.clone(),
            nests: world.nest_states(),
            nests_left: world.nests_left(),
            prod_minute: world.prod.last_minute(),
            prod_total: world.prod.total,
            prod_history: world.prod.minutes.iter().flatten().copied().collect(),
            ratios: world.ratios(),
            research: world.research.clone(),
            fog: world.fog.state.clone(),
            threats: world.threats(),
            groups: world.seen_groups(),
            fog_off: world.fog.off,
            tunnels: world.tunnel_views(),
        }
    }
}

/// Every item on a built belt, as `ITEM_FLOATS` floats.
fn belt_items(world: &World) -> Vec<f32> {
    let mut out = Vec::new();
    for s in world.structures.iter().flatten() {
        let Some(b) = &s.eco.belt else { continue };
        if !s.eco.built || s.side != PLAYER && !world.shows(s) {
            continue;
        }
        let d = (s.b - s.a).norm();
        let side = d.perp();
        for (k, line) in b.lines.iter().enumerate() {
            let lane = if k == LINE_AMMO {
                LINE_OFFSET
            } else {
                -LINE_OFFSET
            };
            let along = |pos: f32| if line.flow < 0 { b.len - pos } else { pos };
            for it in &line.items {
                let (at, was) = (along(it.pos), along(it.prev));
                let (y, off) = b.deck.point(at);
                let (_, poff) = b.deck.point(was);
                let p = s.a + d * at + side * (off + lane);
                let pp = s.a + d * was + side * (poff + lane);
                out.extend_from_slice(&[p.x, y, p.y, pp.x - p.x, pp.y - p.y, it.kind as u8 as f32]);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::math::V2;

    #[test]
    fn transform_points_model_forward_along_heading() {
        let mut w = World::flat(0);
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: V2::new(5.0, 7.0),
            count: 1,
            spread: 0.0,
        });
        let h = 0.7f32;
        w.units.heading[0] = h;
        let s = Snapshot::build(&w, StageTimes::default(), 1);
        let b = &s.batches[UnitKind::Walker as usize].buffer;
        // Basis applied to model forward (0, 0, -1) is minus the z column.
        let fwd = (-b[2], -b[10]);
        assert!((fwd.0 - h.cos()).abs() < 1e-5 && (fwd.1 - h.sin()).abs() < 1e-5);
        assert_eq!((b[3], b[11]), (5.0, 7.0));
    }
}
