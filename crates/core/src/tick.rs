//! One fixed tick, as a sequence of stages.
//!
//! Every per-unit stage is a parallel map from read-only inputs to a fresh
//! output array, so the result is the same at any thread count. Damage,
//! projectiles and deaths are applied serially in a fixed order. Call
//! [`step`] inside the rayon pool that should run it.

use std::time::Instant;

use crate::economy::is_worker;
use crate::flow::{FlowField, UNREACHABLE};
use crate::kinds::Team;
use crate::math::{angle_diff, hash_unit, turn_toward, V2};
use crate::miners::{foe_structure, structure_target, ALIENS, PLAYER};
use crate::structures::{FireOrder, COVER_RADIUS};
use crate::tactics::lane_dir;
use crate::terrain::Terrain;
use crate::units::{Order, UnitId, GUARD_RANGE};
use crate::upgrades::{Addon, Mods, OBSTACLE_SLOW, WIRE_SLOW};
use crate::weapons::{Ammo, Projectile, WeaponKind, WeaponStats};
use crate::world::{Event, World, CORE_STANDOFF};
use crate::TICK_DT;
use rayon::prelude::*;

/// Within this distance of a target a unit seeks it in a straight line
/// instead of following the flow field.
/// Speed multiplier for units moving through forest.
pub const FOREST_SLOW: f32 = 0.7;
const DIRECT_SEEK: f32 = 3.0;
/// A Move order counts as arrived within this distance.
const ARRIVE: f32 = 1.0;
/// Default leash when a Move order turns into Hold ground.
const HOLD_LEASH: f32 = 4.0;
/// Extra gap kept between neighbors, meters.
const SEPARATION_PAD: f32 = 0.15;
/// Largest unit radius.
const MAX_RADIUS: f32 = 2.2;
/// Largest separation radius any unit uses; bounds grid queries.
const MAX_SEP_RANGE: f32 = 2.0 * MAX_RADIUS + SEPARATION_PAD;
/// Units per parallel work item.
const CHUNK: usize = 1024;
/// A gun fires once its aim is within this angle of the target, radians.
const AIM_TOLERANCE: f32 = 0.12;
/// At most this many melee events per tick go to the front end.
const MAX_MELEE_EVENTS: usize = 48;

/// Time spent in each stage of the last tick, milliseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct StageTimes {
    pub grid: f32,
    pub steer: f32,
    pub integrate: f32,
    pub combat: f32,
    pub total: f32,
}

/// What a drone's claws are on.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Strike {
    None,
    /// Dense index of a Colony unit.
    Unit(usize),
    Structure(u32),
}

struct Steer {
    vel: V2,
    heading: f32,
    order: Order,
    /// The unit reached its Move target and took its next waypoint.
    pop_waypoint: bool,
    /// Waypoint of its route a Hive unit walks to (see `tactics`).
    leg: u8,
    /// Melee target this tick, if the claws are ready.
    hit: Strike,
    /// A drone within a Warrior's command radius.
    commanded: bool,
    cooldown: f32,
}

/// A gun or armed unit's decision for this tick.
struct Fire {
    aim: f32,
    cooldown: f32,
    target: u64,
    /// (origin, landing point, struck unit id bits)
    shot: Option<(V2, V2, u64)>,
    /// Fire at spot: move on to the next point.
    advance: bool,
}

#[derive(Clone, Copy)]
enum Shooter {
    Unit(usize),
    Structure(u32),
}

/// Desired walking direction toward `target`, following `field` when one is
/// built and the target is not close.
fn path_dir(t: &Terrain, field: Option<&FlowField>, p: V2, target: V2) -> V2 {
    let direct = (target - p).norm();
    if p.dist(target) <= DIRECT_SEEK {
        return direct;
    }
    match field {
        Some(f) => {
            let d = f.sample(t, p);
            if d == V2::ZERO {
                direct
            } else {
                d
            }
        }
        None => direct,
    }
}

/// Aims, picks a target and decides whether to fire. `arc` is (facing, half
/// angle); guns never aim outside it.
#[allow(clippy::too_many_arguments)]
fn decide_fire(
    w: &World,
    side: u8,
    weapon: WeaponKind,
    p: V2,
    aim: f32,
    cooldown: f32,
    target: u64,
    arc: (f32, f32),
    armed: bool,
    rule: &FireOrder,
    mods: Mods,
) -> Fire {
    let ws: &WeaponStats = weapon.stats();
    let max_range = ws.range * mods.range;
    let rate = ws.rate * mods.rate;
    let u = &w.units;
    // The cooldown may go below zero by part of a tick, so a gun keeps its
    // exact rate of fire instead of rounding up to whole ticks; it does not
    // bank shots while idle.
    let cooldown = (cooldown - TICK_DT).max(-TICK_DT);
    let idle = |aim: f32| Fire {
        aim,
        cooldown,
        target: 0,
        shot: None,
        advance: false,
    };
    // Field of fire: a wedge (center, half angle, range) inside the arc.
    let (wedge, reach) = match *rule {
        FireOrder::Field { from, sweep, range } => (
            Some((from + sweep * 0.5, sweep.abs() * 0.5)),
            range.min(max_range),
        ),
        _ => (None, max_range),
    };
    match rule {
        FireOrder::Hold => return idle(aim),
        FireOrder::Spot { points, next } if !points.is_empty() => {
            let at = points[*next % points.len()];
            let d = at - p;
            let dist = d.len();
            if dist < ws.min_range || dist > max_range || angle_diff(d.angle(), arc.0).abs() > arc.1
            {
                return Fire {
                    advance: true,
                    ..idle(aim)
                };
            }
            let want = d.angle();
            let new_aim = turn_toward(aim, want, ws.turn_rate * TICK_DT);
            let mut f = idle(new_aim);
            if armed && cooldown <= 0.0 && angle_diff(new_aim, want).abs() <= AIM_TOLERANCE {
                let s = hash_unit(w.seed, w.tick, at.x.to_bits() as u64 ^ 0x5b07)
                    * std::f32::consts::TAU;
                let r = hash_unit(w.seed, w.tick, at.y.to_bits() as u64 ^ 0x5b08) * SPOT_SCATTER;
                let muzzle = p + V2::from_angle(new_aim) * 1.0;
                f.shot = Some((muzzle, at + V2::from_angle(s) * r, 0));
                f.cooldown = cooldown + 1.0 / rate;
                f.advance = true;
            }
            return f;
        }
        _ => {}
    }
    let covers = |at: V2| -> bool {
        let d = at - p;
        let d2 = d.len2();
        if d2 < ws.min_range * ws.min_range || d2 > reach * reach {
            return false;
        }
        let a = d.angle();
        if let Some((c, h)) = wedge {
            if angle_diff(a, c).abs() > h {
                return false;
            }
        }
        angle_diff(a, arc.0).abs() <= arc.1
    };
    let ok = |j: usize| -> bool { u.side[j] != side && covers(u.pos[j]) };
    // The other miners' structures: one it was told to shoot comes before
    // any unit, the rest after.
    let told = match *rule {
        FireOrder::Focus(bits) => foe_structure(bits),
        _ => None,
    };
    let mut hit = told.and_then(|id| {
        w.mark_point(side, id, p)
            .filter(|q| covers(*q))
            .map(|q| (id, q))
    });
    let mut pick = None;
    if let (FireOrder::Focus(bits), None) = (rule, hit) {
        let bits = *bits;
        pick = u.index_of(UnitId::from_bits(bits)).filter(|&j| ok(j));
    }
    if let (None, None, FireOrder::Cover(pt)) = (hit, pick, rule) {
        // Keep a target that is near the point; else take the one nearest it.
        pick = u
            .index_of(UnitId::from_bits(target))
            .filter(|&j| target != 0 && ok(j) && u.pos[j].dist(*pt) <= COVER_RADIUS)
            .or_else(|| w.grid.nearest(*pt, COVER_RADIUS, &u.pos, ok));
    }
    if hit.is_none() && pick.is_none() && target != 0 {
        pick = u.index_of(UnitId::from_bits(target)).filter(|&j| ok(j));
    }
    if hit.is_none() && pick.is_none() && ws.sweep > 0.0 {
        // Sweep: the next target is the nearest one close to the current
        // aim, so the gun walks across a crowd instead of jumping around.
        pick = w.grid.nearest(p, max_range, &u.pos, |j| {
            ok(j) && angle_diff((u.pos[j] - p).angle(), aim).abs() <= ws.sweep
        });
    }
    if hit.is_none() && pick.is_none() {
        pick = w.grid.nearest(p, reach, &u.pos, ok);
    }
    if hit.is_none() && pick.is_none() {
        hit = w.mark_in_range(side, p, foe_structure(target), covers);
    }
    // Where it is, how it moves, and its target number.
    let aimed = match (hit, pick) {
        (Some((id, at)), _) => Some((at, V2::ZERO, structure_target(id))),
        (None, Some(j)) => Some((u.pos[j], u.vel[j], u.id[j].to_bits())),
        _ => None,
    };
    let Some((tp, tv, bits)) = aimed else {
        // Nothing to shoot: face the field of fire.
        return match wedge {
            Some((c, _)) => idle(turn_toward(aim, c, ws.turn_rate * TICK_DT)),
            None => idle(aim),
        };
    };
    let want = (tp - p).angle();
    let new_aim = turn_toward(aim, want, ws.turn_rate * TICK_DT);
    let mut shot = None;
    let mut cd = cooldown;
    if armed && cd <= 0.0 && angle_diff(new_aim, want).abs() <= AIM_TOLERANCE {
        let muzzle = p + V2::from_angle(new_aim) * 1.0;
        let to = if ws.speed == 0.0 {
            // Arcing shell: lead the target, with a little scatter.
            let lead = tp + tv * ws.flight;
            let s = hash_unit(w.seed, w.tick, bits ^ 0x5eed) * std::f32::consts::TAU;
            lead + V2::from_angle(s) * 1.2
        } else {
            tp
        };
        shot = Some((muzzle, to, bits));
        cd += 1.0 / rate;
    }
    Fire {
        aim: new_aim,
        cooldown: cd,
        target: bits,
        shot,
        advance: false,
    }
}

/// Rounds a unit uses per shot.
fn unit_ammo_per_shot(w: WeaponKind) -> f32 {
    if w == WeaponKind::Lance {
        2.0
    } else {
        1.0
    }
}

/// Fire at spot: shells land within this distance of the point, meters.
const SPOT_SCATTER: f32 = 2.5;

pub fn step(world: &mut World) -> StageTimes {
    let t0 = Instant::now();
    let mut times = StageTimes::default();
    world.events.clear();
    // The player left: nothing moves any more. The tick still counts, so
    // the front end sees the snapshot that says so.
    if world.settled.is_some() {
        world.tick += 1;
        return times;
    }
    let queued = std::mem::take(&mut world.queued_events);
    world.events.extend(queued);
    world.abilities_step();

    // Stage 0: flow fields for new orders and structure changes (parallel).
    world.update_fields();

    // Stage 1: grid build.
    world.grid.rebuild(&world.units.pos);
    // Workers take jobs, deliver kits and repair; crew flee (serial, cheap).
    world.workers_step();
    world.foremen_step();
    world.hive_fire();
    world.ascendant_fire();
    let t1 = Instant::now();
    times.grid = ms(t0, t1);

    // Stage 2: sense and decide. Desired velocity from the order, plus
    // separation from neighbors read from the grid. Drones next to a Colony
    // unit or a structure in their way stop and strike it.
    let steered: Vec<Steer> = {
        let w = &*world;
        let u = &w.units;
        let grid = &w.grid;
        let terrain = &*w.terrain;
        let seed = w.seed;
        let tick = w.tick;
        let claws = WeaponKind::Claws.stats();
        let warriors = w.warrior_positions();
        let leads = w.pack_leads();
        let warrior_speed = crate::kinds::UnitKind::Warrior.stats().speed;
        (0..u.len())
            .into_par_iter()
            .with_min_len(CHUNK)
            .map(|i| {
                let stats = u.kind[i].stats();
                let p = u.pos[i];
                let mut order = u.order[i];
                let mut pop_waypoint = false;
                let mut leg = u.leg[i];
                let hive = u.team[i] == Team::Hive;
                let kind = u.kind[i];
                // Drones whose Warrior died run off in a direction of their own.
                let scattering = hive && u.boost[i] > 0.0;
                let commanded = kind == crate::kinds::UnitKind::Drone
                    && !scattering
                    && warriors
                        .iter()
                        .any(|q| q.dist2(p) <= crate::hive::COMMAND_RADIUS.powi(2));

                // (direction, distance left) toward the order's goal.
                let goal: Option<(V2, f32)> = match order {
                    Order::Idle if scattering => {
                        let a = hash_unit(seed, 0, u.id[i].to_bits()) * std::f32::consts::TAU;
                        Some((V2::from_angle(a), f32::INFINITY))
                    }
                    Order::Idle if hive => {
                        // On a way around the base, waypoints come first.
                        let route = w.tactics.route(u.route[i]);
                        let mut around = route.and_then(|r| r.leg(leg));
                        while let Some(f) = around {
                            let left = f.dist_at(terrain, p);
                            if !crate::tactics::leg_done(left, u.lane[i]) {
                                break;
                            }
                            leg += 1;
                            around = route.and_then(|r| r.leg(leg));
                        }
                        // Breachers head for the nearest wall cell.
                        let breacher = kind == crate::kinds::UnitKind::Breacher;
                        let prey = u.prey[i];
                        let (core_pos, core_id) = w.core_of(prey);
                        let (f, to_core): (&FlowField, bool) = match (around, w.way_to_walls(prey))
                        {
                            (Some(f), _) => (f, false),
                            (None, Some(wf)) if breacher => (wf, false),
                            _ => (w.way_to_core(prey), true),
                        };
                        let fd = f.dist_at(terrain, p);
                        // With no Core standing, drones gather at the ring.
                        if to_core && core_id.is_none() && fd == 0.0 {
                            None
                        } else {
                            let d = if fd > 0.0 && fd < UNREACHABLE {
                                lane_dir(f, terrain, &w.occupant, p, u.lane[i])
                            } else {
                                V2::ZERO
                            };
                            // At the goal ring (or off the field), walk
                            // straight at the Core.
                            let d = if d == V2::ZERO {
                                (core_pos - p).norm()
                            } else {
                                d
                            };
                            // Without a Core, slow down into the ring.
                            let left = if core_id.is_none() {
                                (p.dist(core_pos) - CORE_STANDOFF).max(0.0)
                            } else {
                                f32::INFINITY
                            };
                            Some((d, left))
                        }
                    }
                    Order::Idle => None,
                    Order::Move(t) => {
                        if p.dist(t) <= ARRIVE {
                            match u.waypoints[i].first() {
                                Some(&next) => {
                                    order = Order::Move(next);
                                    pop_waypoint = true;
                                    Some((
                                        path_dir(terrain, w.field_for(next), p, next),
                                        p.dist(next),
                                    ))
                                }
                                // Workers stand by for jobs; others hold.
                                None if is_worker(u.kind[i]) => {
                                    order = Order::Idle;
                                    None
                                }
                                None => {
                                    order = Order::Hold {
                                        anchor: t,
                                        leash: HOLD_LEASH,
                                    };
                                    None
                                }
                            }
                        } else {
                            // Keep full speed through intermediate waypoints.
                            let left = if u.waypoints[i].is_empty() {
                                p.dist(t)
                            } else {
                                f32::INFINITY
                            };
                            Some((path_dir(terrain, w.field_for(t), p, t), left))
                        }
                    }
                    Order::Patrol { a, b, back } => {
                        let mut t = if back { a } else { b };
                        if p.dist(t) <= ARRIVE * 2.0 {
                            order = Order::Patrol { a, b, back: !back };
                            t = if back { b } else { a };
                        }
                        Some((path_dir(terrain, w.field_for(t), p, t), f32::INFINITY))
                    }
                    Order::Guard { id, at } => match w.structure(id) {
                        None => {
                            order = Order::Hold {
                                anchor: at,
                                leash: HOLD_LEASH,
                            };
                            None
                        }
                        Some(s) => {
                            let threat = grid.nearest(s.pos, GUARD_RANGE, &u.pos, |j| {
                                j < u.len() && u.side[j] != u.side[i]
                            });
                            let reach = u.kind[i].weapon().map_or(0.0, |wk| wk.stats().range * 0.7);
                            match threat {
                                Some(j) if p.dist(u.pos[j]) > reach => {
                                    let tp = u.pos[j];
                                    Some((path_dir(terrain, None, p, tp), p.dist(tp) - reach))
                                }
                                Some(_) => None,
                                None if p.dist(at) > HOLD_LEASH * 0.5 => {
                                    Some((path_dir(terrain, w.field_for(at), p, at), p.dist(at)))
                                }
                                None => None,
                            }
                        }
                    },
                    Order::Attack { id, at } => match w.mark_point(u.side[i], id, p) {
                        None => {
                            order = Order::Hold {
                                anchor: p,
                                leash: HOLD_LEASH,
                            };
                            None
                        }
                        Some(q) => {
                            let reach = u.kind[i].weapon().map_or(0.0, |k| k.stats().range * 0.9);
                            let d = p.dist(q);
                            if d <= reach {
                                None
                            } else if p.dist(at) <= ARRIVE {
                                // Something stood in the way: close in.
                                Some((path_dir(terrain, None, p, q), d - reach))
                            } else {
                                Some((path_dir(terrain, w.field_for(at), p, at), d - reach * 0.9))
                            }
                        }
                    },
                    Order::Hold { anchor, leash } => {
                        if p.dist(anchor) > leash * 0.5 {
                            Some((
                                path_dir(terrain, w.field_for(anchor), p, anchor),
                                p.dist(anchor),
                            ))
                        } else {
                            None
                        }
                    }
                };

                // The Ascendant stand still while they have a target in range.
                let ascendant = kind.is_ascendant();
                let goal = if ascendant && u.target[i] != 0 {
                    None
                } else {
                    goal
                };

                // Separation, and for drones the nearest Colony unit in
                // claw reach, in one pass over the neighbors.
                let mut push = V2::ZERO;
                // Away from a nest in the way: it never moves aside.
                let mut nest = V2::ZERO;
                let ri = stats.radius;
                let mut engaged = Strike::None;
                let mut best = f32::MAX;
                // Query only as far as this unit can touch or claw anything.
                let reach = ri + MAX_RADIUS + if hive { claws.range } else { SEPARATION_PAD };
                grid.for_each_near(p, reach.min(MAX_SEP_RANGE), |j| {
                    let j = j as usize;
                    if j == i {
                        return;
                    }
                    let rj = u.kind[j].stats().radius;
                    let d = p - u.pos[j];
                    let d2 = d.len2();
                    if hive && u.team[j] == Team::Colony {
                        let reach = ri + rj + claws.range;
                        if d2 <= reach * reach && d2 < best {
                            best = d2;
                            engaged = Strike::Unit(j);
                        }
                    }
                    let min = ri + rj + SEPARATION_PAD;
                    if d2 >= min * min {
                        return;
                    }
                    let dist = d2.sqrt();
                    let dir = if dist > 1e-4 {
                        d * (1.0 / dist)
                    } else {
                        // Exactly overlapping: split by a stable per-pair angle.
                        let a = hash_unit(seed, tick, u.id[i].to_bits() ^ u.id[j].to_bits())
                            * std::f32::consts::TAU;
                        let v = V2::from_angle(a);
                        if u.id[i] < u.id[j] {
                            v
                        } else {
                            -v
                        }
                    };
                    // Heavier units are pushed less by lighter ones.
                    let share = rj * rj / (ri * ri + rj * rj);
                    push += dir * ((min - dist) * share);
                    if u.kind[j].is_nest() {
                        nest = dir;
                    }
                });

                // Claws: the Colony unit found above, else a structure in
                // the way.
                let mut face = None;
                if scattering {
                    engaged = Strike::None;
                } else if let Strike::Unit(j) = engaged {
                    face = Some(u.pos[j] - p);
                } else if let (true, Some((d, _))) = (hive, goal) {
                    let probe = p + d * (stats.radius + claws.range);
                    if let Some(c) = terrain.cell_of(probe) {
                        let occ = w.occupant[c];
                        if occ != 0 {
                            engaged = Strike::Structure(occ - 1);
                            face = Some(d);
                        }
                    }
                    // Conveyors underfoot get chewed through.
                    if engaged == Strike::None {
                        if let Some(c) = terrain.cell_of(p) {
                            let b = w.belt_occ[c];
                            if b != 0 && w.structure(b - 1).is_some_and(|s| s.eco.built) {
                                engaged = Strike::Structure(b - 1);
                            }
                        }
                    }
                }
                let mut cooldown = u.cooldown[i];
                let mut hit = Strike::None;
                if hive && !ascendant {
                    cooldown = (cooldown - TICK_DT).max(0.0);
                    if engaged != Strike::None && cooldown == 0.0 {
                        hit = engaged;
                        cooldown = 1.0 / claws.rate;
                    }
                }

                // Slow down over the last two meters; stand still to strike.
                let mut desired = match goal {
                    Some((d, left)) if engaged == Strike::None => {
                        d * stats.speed * (left / 2.0).min(1.0)
                    }
                    _ => V2::ZERO,
                };

                // Walk around a nest, all the same way, so two units never
                // hold each other there.
                if hive && desired.dot(nest) < 0.0 {
                    desired = V2::new(-nest.y, nest.x) * desired.len();
                }
                // Hive units do not shove into the ones in front: they stop
                // short or slide around them.
                if hive && push.len() > SEPARATION_PAD * 0.5 {
                    let n = push.norm();
                    let into = desired.dot(n);
                    if into < 0.0 {
                        desired += n * -into;
                    }
                }
                desired += push * (1.0 / TICK_DT) * 0.5;

                // Wire and obstacles in front of walls slow the Hive.
                let slow = if hive {
                    match terrain.cell_of(p).map(|c| w.slow[c]) {
                        Some(1) => WIRE_SLOW,
                        Some(2) => OBSTACLE_SLOW,
                        Some(crate::upgrades::TRENCH_CODE) => {
                            if stats.radius >= crate::structures::TRENCH_LARGE_RADIUS {
                                crate::structures::TRENCH_SLOW_LARGE
                            } else {
                                crate::structures::TRENCH_SLOW_SMALL
                            }
                        }
                        _ => 1.0,
                    }
                } else {
                    1.0
                };
                // Sprint speeds a scout up.
                let slow = if hive {
                    slow
                } else {
                    crate::abilities::unit_speed(w, i)
                };
                // Forest slows everyone.
                let slow = match terrain.cell_of(p) {
                    Some(c) if w.trees[c] => slow * FOREST_SLOW,
                    _ => slow,
                };
                desired = desired * slow;
                // A Warrior's horde keeps its pace.
                let pace = if commanded {
                    (warrior_speed * crate::hive::COMMAND_PACE) / stats.speed
                } else {
                    1.0
                };
                // Leaders wait for the rest of their pack.
                let pace = if scattering { pace } else { pace.min(leads[i]) };
                let desired = desired.clamp_len(stats.speed * pace * slow);
                let max = stats.speed * 1.25 * slow * pace.min(1.0);
                let vel = (u.vel[i] + (desired - u.vel[i]) * 0.5).clamp_len(max);
                let heading = match face {
                    Some(f) if f.len2() > 1e-6 => {
                        turn_toward(u.heading[i], f.angle(), stats.turn_rate * TICK_DT)
                    }
                    _ if vel.len2() > 0.04 => {
                        turn_toward(u.heading[i], vel.angle(), stats.turn_rate * TICK_DT)
                    }
                    // Standing Colony units face what they shoot at.
                    _ if !hive && u.target[i] != 0 => {
                        match w.target_point(u.side[i], u.target[i], p) {
                            Some(at) => turn_toward(
                                u.heading[i],
                                (at - p).angle(),
                                stats.turn_rate * TICK_DT,
                            ),
                            None => u.heading[i],
                        }
                    }
                    _ => u.heading[i],
                };
                Steer {
                    vel,
                    heading,
                    order,
                    pop_waypoint,
                    leg,
                    hit,
                    commanded,
                    cooldown,
                }
            })
            .collect()
    };
    let t2 = Instant::now();
    times.steer = ms(t1, t2);

    // Stage 3: integrate. Units slide along rock and structures: if the full
    // step lands on a blocked cell, try each axis alone, else stay put. A
    // unit already inside a blocked cell (a wall built on it) walks out freely.
    {
        let terrain = &*world.terrain;
        let occ = &world.occupant;
        let blocked = |p: V2| match terrain.cell_of(p) {
            Some(c) => terrain.blocked[c] || occ[c] != 0,
            None => true,
        };
        let u = &mut world.units;
        u.prev_pos
            .par_iter_mut()
            .zip(u.pos.par_iter())
            .with_min_len(CHUNK)
            .for_each(|(pp, p)| *pp = *p);
        u.prev_heading
            .par_iter_mut()
            .zip(u.heading.par_iter())
            .with_min_len(CHUNK)
            .for_each(|(ph, h)| *ph = *h);
        (
            u.pos.par_iter_mut(),
            u.vel.par_iter_mut(),
            u.heading.par_iter_mut(),
            u.order.par_iter_mut(),
            steered.par_iter(),
        )
            .into_par_iter()
            .with_min_len(CHUNK)
            .for_each(|(p, v, h, o, s)| {
                *h = s.heading;
                *o = s.order;
                let n = *p + s.vel * TICK_DT;
                let (np, nv) = if !blocked(n) || blocked(*p) && terrain.cell_of(n).is_some() {
                    (n, s.vel)
                } else if !blocked(V2::new(n.x, p.y)) {
                    (V2::new(n.x, p.y), V2::new(s.vel.x, 0.0))
                } else if !blocked(V2::new(p.x, n.y)) {
                    (V2::new(p.x, n.y), V2::new(0.0, s.vel.y))
                } else {
                    (*p, V2::ZERO)
                };
                *p = np;
                *v = nv;
            });
        for (i, s) in steered.iter().enumerate() {
            if s.pop_waypoint {
                u.waypoints[i].remove(0);
            }
            if u.team[i] == Team::Hive {
                u.cooldown[i] = s.cooldown;
                u.leg[i] = s.leg;
            }
        }
    }
    let t3 = Instant::now();
    times.integrate = ms(t2, t3);

    // Stage 4: combat. Guns and armed units decide in parallel; damage,
    // rounds and deaths are applied serially in a fixed order.
    combat(world, &steered);
    times.combat = ms(t3, Instant::now());

    // Stage 5: serial bookkeeping: economy and conveyors, scheduled spawns.
    world.economy_step();
    world.tick += 1;
    world.hive_step();
    world.run_spawner();

    times.total = ms(t0, Instant::now());
    times
}

fn combat(world: &mut World, steered: &[Steer]) {
    // Melee strikes, in unit order.
    let mut melee_events = 0;
    let shares = world.defense_shares();
    for (i, s) in steered.iter().enumerate() {
        if s.hit == Strike::None {
            continue;
        }
        let kind = world.units.kind[i];
        // Breachers go off on whatever they reach.
        if kind == crate::kinds::UnitKind::Breacher {
            let at = match s.hit {
                Strike::Unit(j) => world.units.pos[j],
                _ => world.units.pos[i],
            };
            world.breach(i, world.units.pos[i].lerp(at, 0.5));
            continue;
        }
        let damage = kind.claw_damage()
            * if s.commanded {
                crate::hive::COMMAND_DAMAGE
            } else {
                1.0
            };
        let at = match s.hit {
            Strike::None => continue,
            Strike::Unit(j) => {
                let cover = world.cover_at(world.units.pos[j]);
                world.units.hurt(j, damage * cover, WeaponKind::Claws);
                world.units.pos[j]
            }
            Strike::Structure(id) => {
                let tick = world.tick;
                let mut shock = false;
                let mut side = PLAYER;
                let mut alert = None;
                if let Some(Some(st)) = world.structures.get_mut(id as usize) {
                    side = st.side;
                    let wreck = st.kind == crate::structures::StructKind::Conveyor && !st.eco.built;
                    if !wreck {
                        st.hp -=
                            damage * crate::structures::StructKind::CLAW_FACTOR / st.mods.armor;
                        let gap =
                            (crate::threats::ATTACK_ALERT_GAP_S * crate::TICK_HZ as f32) as u64;
                        if tick.saturating_sub(st.eco.last_hit) > gap || st.eco.last_hit == 0 {
                            alert = Some((st.kind, st.pos));
                        }
                        st.eco.last_hit = tick;
                    }
                    shock = st.addon == Addon::Electric && st.eco.built;
                }
                if let (PLAYER, Some((kind, p))) = (side, alert) {
                    let y = world.terrain.height_at(p);
                    world.events.push(Event::UnderAttack {
                        id,
                        kind,
                        at: [p.x, y, p.y],
                    });
                }
                // An electrified wall shocks what strikes it.
                if shock {
                    world.units.striker = side;
                    world.units.hurt(
                        i,
                        WeaponKind::Shock.stats().damage * shares[side as usize],
                        WeaponKind::Shock,
                    );
                }
                world.units.pos[i]
            }
        };
        if melee_events < MAX_MELEE_EVENTS && world.noticed(ALIENS, at) {
            melee_events += 1;
            let y = world.terrain.height_at(at) + 0.6;
            world.events.push(Event::Melee {
                at: [at.x, y, at.y],
            });
        }
    }

    world.units.striker = PLAYER;

    // Shooters: armed Colony units, then guns in id order.
    let mut shooters: Vec<Shooter> = (0..world.units.len())
        .filter(|&i| world.units.team[i] == Team::Colony && world.units.kind[i].weapon().is_some())
        .map(Shooter::Unit)
        .collect();
    shooters.extend(
        world
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind.weapon().is_some() && s.eco.built)
            .map(|s| Shooter::Structure(s.id)),
    );
    world.mark_structures();
    let fires: Vec<Fire> = {
        let w = &*world;
        shooters
            .par_iter()
            .map(|sh| match *sh {
                Shooter::Unit(i) => {
                    let u = &w.units;
                    let k = u.kind[i];
                    let weapon = k.weapon().expect("listed unit is armed");
                    let armed = k
                        .magazine()
                        .is_none_or(|_| u.ammo[i] >= unit_ammo_per_shot(weapon));
                    // Units fire in any direction; the aim is not kept.
                    let rule = match u.order[i] {
                        Order::Attack { id, .. } => FireOrder::Focus(structure_target(id)),
                        _ => FireOrder::Free,
                    };
                    let mut f = decide_fire(
                        w,
                        u.side[i],
                        weapon,
                        u.pos[i],
                        u.heading[i],
                        u.cooldown[i],
                        u.target[i],
                        (0.0, std::f32::consts::PI),
                        armed,
                        &rule,
                        Mods {
                            rate: crate::abilities::unit_rate(w, i),
                            ..Mods::default()
                        },
                    );
                    if armed && f.shot.is_none() && f.target != 0 {
                        // Ready and in range: fire without turning.
                        if let Some(tp) = w.target_point(u.side[i], f.target, u.pos[i]) {
                            if f.cooldown <= 0.0 {
                                let ws = weapon.stats();
                                f.shot = Some((u.pos[i], tp, f.target));
                                f.cooldown += 1.0 / (ws.rate * crate::abilities::unit_rate(w, i));
                            }
                        }
                    }
                    f
                }
                Shooter::Structure(id) => {
                    let s = w.structure(id).expect("listed structure exists");
                    let weapon = s.kind.weapon().expect("listed structure is armed");
                    let mut armed = w.infinite_ammo || s.eco.mag >= s.rounds_per_shot();
                    let mut mods = s.mods;
                    // Energy weapons fire as fast as their power allows.
                    if s.kind.powered() {
                        let share = shares[s.side as usize];
                        armed &= share >= crate::power::MIN_SHARE;
                        mods.rate *= share.max(crate::power::MIN_SHARE);
                    }
                    decide_fire(
                        w,
                        s.side,
                        weapon,
                        s.pos,
                        s.aim,
                        s.cooldown,
                        s.target,
                        (s.yaw, s.half_arc()),
                        armed,
                        &s.fire,
                        mods,
                    )
                }
            })
            .collect()
    };
    for (sh, f) in shooters.iter().zip(fires) {
        // Where the gun stands, its height above the ground, facing, barrel.
        let (side, weapon, gun) = match *sh {
            Shooter::Unit(i) => {
                let u = &mut world.units;
                u.cooldown[i] = f.cooldown;
                u.target[i] = f.target;
                let w = u.kind[i].weapon().expect("listed unit is armed");
                if f.shot.is_some() && u.kind[i].magazine().is_some() && !world.infinite_ammo {
                    u.ammo[i] = (u.ammo[i] - unit_ammo_per_shot(w)).max(0.0);
                }
                let gun = (u.pos[i], 0.0, u.heading[i], u.kind[i].barrel());
                (u.side[i], (w, 1.0, crate::weapons::Ammo::Standard), gun)
            }
            Shooter::Structure(id) => {
                let gone = match &world.structures[id as usize] {
                    Some(s) => match s.fire {
                        FireOrder::Focus(bits) => world.target_point(s.side, bits, s.pos).is_none(),
                        _ => false,
                    },
                    None => false,
                };
                let s = world.structures[id as usize]
                    .as_mut()
                    .expect("listed structure exists");
                s.prev_aim = s.aim;
                s.aim = f.aim;
                s.cooldown = f.cooldown;
                s.target = f.target;
                let w = s.kind.weapon().expect("listed structure is armed");
                let rounds = s.rounds_per_shot();
                if f.shot.is_some() && !world.infinite_ammo {
                    s.eco.mag = (s.eco.mag - rounds).max(0.0);
                    if s.side == PLAYER {
                        world.prod.add(crate::economy::P_AMMO_USED, rounds);
                    }
                }
                match &mut s.fire {
                    FireOrder::Spot { points, next } if f.advance => {
                        *next = (*next + 1) % points.len().max(1);
                    }
                    // A focus target that died: back to free fire.
                    FireOrder::Focus(_) if gone => s.fire = FireOrder::Free,
                    _ => {}
                }
                let gun = (s.pos, s.base_height(), s.aim, s.barrel());
                if f.shot.is_some() {
                    s.left_barrel = !s.left_barrel;
                }
                (s.side, (w, s.mods.damage, s.ammo), gun)
            }
        };
        let (weapon, dmg, ammo) = weapon;
        if let Some((from, to, target)) = f.shot {
            let ws = weapon.stats();
            let flight = if ws.speed > 0.0 {
                (from.dist(to) / ws.speed).max(TICK_DT * 0.5)
            } else {
                ws.flight
            };
            let (at, up, facing, barrel) = gun;
            let tip = barrel.tip(at, world.terrain.height_at(at) + up, facing);
            let end = barrel.effect_end(at, facing, to);
            let to_y = world.terrain.height_at(to) + 0.5;
            let ammo = if Ammo::fits(weapon) {
                ammo
            } else {
                Ammo::Standard
            };
            if world.noticed(side, at) || world.noticed(side, to) {
                world.events.push(Event::Shot {
                    weapon,
                    from: tip,
                    to: [end.x, to_y, end.y],
                    ammo,
                });
            }
            world.projectiles.push(Projectile {
                weapon,
                // Shells are drawn in flight: they start at the barrel too.
                from: if ws.speed > 0.0 {
                    from
                } else {
                    V2::new(tip[0], tip[2])
                },
                from_y: tip[1],
                to,
                target: if ws.splash > 0.0 || foe_structure(target).is_some() {
                    0
                } else {
                    target
                },
                structure: foe_structure(target).map_or(0, |id| id + 1),
                side,
                t: 0.0,
                flight,
                damage: ws.damage * dmg,
                ammo: if Ammo::fits(weapon) {
                    ammo
                } else {
                    Ammo::Standard
                },
            });
        }
    }
    // Structures without a gun keep their aim.
    for s in world.structures.iter_mut().flatten() {
        if s.kind.weapon().is_none() {
            s.prev_aim = s.aim;
        }
    }

    // Rounds in flight.
    let mut landed = Vec::new();
    world.projectiles.retain_mut(|p| {
        p.t += TICK_DT;
        if p.t >= p.flight {
            landed.push(*p);
            false
        } else {
            true
        }
    });
    for p in landed {
        let ws = p.weapon.stats();
        world.units.striker = p.side;
        let u = &mut world.units;
        if ws.splash > 0.0 {
            // Splash hurts every side but the one that fired.
            let mut hit = Vec::new();
            world.grid.for_each_near(p.to, ws.splash + 2.0, |j| {
                let j = j as usize;
                if j < u.len() && u.side[j] != p.side && u.pos[j].dist(p.to) <= ws.splash {
                    hit.push(j);
                }
            });
            for j in hit {
                let cover = if world.units.team[j] == Team::Colony {
                    world.cover_at(world.units.pos[j])
                } else {
                    1.0
                };
                world.units.hurt(j, p.damage * cover, p.weapon);
            }
            // An enemy blast also strikes the structure it was aimed at.
            if p.structure != 0 {
                world.strike_structure(&p);
            }
        } else if p.structure != 0 {
            // Checked before the unit target: a shot at a structure carries
            // target 0, which is also the id of the first unit ever spawned.
            world.strike_structure(&p);
        } else if p.weapon == WeaponKind::Flame {
            world.flame_lands(&p);
        } else if let Some(j) = u.index_of(UnitId::from_bits(p.target)) {
            let pos = u.pos[j];
            if u.team[j] == Team::Colony {
                let cover = world.cover_at(pos);
                world.units.hurt(j, p.damage * cover, p.weapon);
            } else {
                world.round_lands(j, &p);
            }
        }
        world.shell_tunnels(p.weapon, p.to, p.damage);
        if !world.noticed(p.side, p.to) {
            continue;
        }
        let y = world.terrain.height_at(p.to) + if ws.splash > 0.0 { 0.0 } else { 0.5 };
        world.events.push(Event::Impact {
            weapon: p.weapon,
            at: [p.to.x, y, p.to.y],
        });
    }

    world.units.striker = PLAYER;
    world.fire_step();

    // Wall add-ons: wire cuts, mines go off.
    world.traps_step();
    world.fog_step();

    world.sentry_step();

    // Deaths, highest index first so swap-removal keeps the rest valid.
    let mut dead: Vec<usize> = (0..world.units.len())
        .filter(|&i| world.units.hp[i] <= 0.0)
        .collect();
    dead.sort_unstable_by(|a, b| b.cmp(a));
    let mut fallen_warriors = Vec::new();
    for i in dead {
        let u = &world.units;
        let p = u.pos[i];
        if u.kind[i] == crate::kinds::UnitKind::Warrior {
            fallen_warriors.push(p);
        }
        if u.wave[i] != 0 {
            let (wave, nearest) = (u.wave[i], u.nearest[i]);
            world.sentry.unit_gone(wave, nearest);
        }
        let (kind, team, weapon) = (u.kind[i], u.team[i], u.last_hit[i]);
        let (side, heading) = (u.side[i], u.heading[i]);
        // Aliens count as killed by the side that hurt them last.
        let by = match side {
            ALIENS => u.last_side[i],
            side => side,
        };
        if by == PLAYER {
            world.report_death(kind, team, weapon);
        }
        if world.noticed(by, p) {
            let y = world.terrain.height_at(p);
            world.events.push(Event::UnitDied {
                kind,
                side,
                at: [p.x, y, p.y],
                heading,
                weapon,
            });
        }
        world.units.remove_at(i);
    }
    for p in fallen_warriors {
        world.scatter_from(p);
    }
    let broken: Vec<u32> = world
        .structures
        .iter()
        .flatten()
        .filter(|s| {
            s.hp <= 0.0 && (s.eco.built || s.kind != crate::structures::StructKind::Conveyor)
        })
        .map(|s| s.id)
        .collect();
    for id in broken {
        let belt = world
            .structure(id)
            .is_some_and(|s| s.kind == crate::structures::StructKind::Conveyor);
        if belt {
            world.wreck_belt(id);
        } else {
            world.remove_structure(id, true);
        }
    }
    world.shields_step();
    world.victory_step();
    world.report_step();
}

fn ms(a: Instant, b: Instant) -> f32 {
    (b - a).as_secs_f32() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::UnitKind;
    use crate::world::MAP_HALF;

    fn scenario(threads: usize) -> u64 {
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()
            .unwrap();
        let mut w = World::new(42);
        w.apply(&Command::Land(0));
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(100.0, 40.0),
            count: 5000,
            spread: 25.0,
        });
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: V2::new(10.0, 0.0),
            count: 20,
            spread: 6.0,
        });
        let walkers: Vec<_> = (0..w.units.len())
            .filter(|&i| w.units.kind[i] == UnitKind::Walker)
            .map(|i| w.units.id[i])
            .collect();
        w.apply(&Command::Order {
            units: walkers,
            order: Order::Move(V2::new(30.0, 10.0)),
            queue: false,
        });
        pool.install(|| {
            for _ in 0..60 {
                step(&mut w);
            }
        });
        w.checksum()
    }

    #[test]
    fn same_result_at_any_thread_count() {
        let one = scenario(1);
        assert_eq!(one, scenario(2));
        assert_eq!(one, scenario(8));
    }

    #[test]
    fn drones_walk_to_the_core_and_spread_out() {
        let mut w = World::flat(1);
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(60.0, 0.0),
            count: 200,
            spread: 5.0,
        });
        for _ in 0..400 {
            step(&mut w);
        }
        let u = &w.units;
        let mean = u.pos.iter().map(|p| p.len()).sum::<f32>() / u.len() as f32;
        assert!(
            mean < 25.0,
            "drones should be near the Core, mean distance {mean}"
        );
        // No two drones heavily overlapping.
        let mut worst = f32::MAX;
        for i in 0..u.len() {
            for j in i + 1..u.len() {
                worst = worst.min(u.pos[i].dist(u.pos[j]));
            }
        }
        assert!(worst > 0.4, "closest pair {worst}");
    }

    #[test]
    fn move_order_arrives_and_holds() {
        let mut w = World::flat(3);
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: V2::ZERO,
            count: 1,
            spread: 0.0,
        });
        let id = w.units.id[0];
        let target = V2::new(20.0, -10.0);
        w.apply(&Command::Order {
            units: vec![id],
            order: Order::Move(target),
            queue: false,
        });
        for _ in 0..300 {
            step(&mut w);
        }
        assert!(w.units.pos[0].dist(target) < 1.5);
        assert!(matches!(w.units.order[0], Order::Hold { .. }));
    }

    #[test]
    fn a_wave_paths_around_rock_to_the_core() {
        use crate::kinds::Race;
        // Drones walk 6 m/s and striders 3 m/s; no site is more than about
        // 600 m of path from the Hive area.
        for (seed, race, count, ticks) in [
            (7u64, Race::Hive, 300, 2400),
            (99, Race::Hive, 300, 2400),
            (99, Race::Ascendant, 30, 4800),
        ] {
            let mut m = crate::mission::Mission::seeded(seed);
            m.aliens = Some(race);
            let mut w = World::from_mission(&m);
            w.apply(&Command::Wave(count));
            assert_eq!(w.units.len(), count as usize);
            assert!(w.units.kind.iter().all(|k| *k == race.lead()));
            for _ in 0..ticks {
                step(&mut w);
            }
            let u = &w.units;
            let goal = w.core_pos;
            let near = u.pos.iter().filter(|p| p.dist(goal) < 30.0).count();
            assert!(
                near * 10 >= u.len() * 9,
                "seed {seed}: {near} of {count} near the Core"
            );
            assert!(u.pos.iter().all(|p| !w.terrain.is_blocked(*p)));
        }
    }

    #[test]
    fn shift_queued_waypoints_are_visited_in_order() {
        let mut w = World::flat(5);
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: V2::ZERO,
            count: 1,
            spread: 0.0,
        });
        let id = w.units.id[0];
        let a = V2::new(10.0, 0.0);
        let b = V2::new(10.0, 10.0);
        for (t, queue) in [(a, false), (b, true)] {
            w.apply(&Command::Order {
                units: vec![id],
                order: Order::Move(t),
                queue,
            });
        }
        assert_eq!(w.units.waypoints[0].len(), 1);
        let mut passed_a = false;
        for _ in 0..400 {
            step(&mut w);
            passed_a |= w.units.pos[0].dist(a) < 1.5;
        }
        assert!(passed_a);
        assert!(w.units.pos[0].dist(b) < 1.5);
        assert!(w.units.waypoints[0].is_empty());
        assert!(matches!(w.units.order[0], Order::Hold { .. }));
    }

    #[test]
    fn move_order_routes_around_a_wall() {
        let mut t = Terrain::flat(MAP_HALF);
        for c in 0..t.n * t.n {
            let p = t.cell_center(c);
            if p.x.abs() < 2.0 && p.y < 20.0 {
                t.blocked[c] = true;
            }
        }
        let mut w = World::with_terrain(2, t);
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: V2::new(-15.0, 0.0),
            count: 1,
            spread: 0.0,
        });
        let id = w.units.id[0];
        let target = V2::new(15.0, 0.0);
        w.apply(&Command::Order {
            units: vec![id],
            order: Order::Move(target),
            queue: false,
        });
        for _ in 0..800 {
            step(&mut w);
        }
        assert!(w.units.pos[0].dist(target) < 1.5, "at {:?}", w.units.pos[0]);
    }

    #[test]
    fn a_group_move_spreads_out_and_every_unit_arrives() {
        let mut w = World::flat(8);
        w.apply(&Command::Spawn {
            kind: UnitKind::Crew,
            center: V2::new(-20.0, 0.0),
            count: 30,
            spread: 4.0,
        });
        let ids = w.units.id.clone();
        let target = V2::new(20.0, 5.0);
        w.apply(&Command::Order {
            units: ids,
            order: Order::Move(target),
            queue: false,
        });
        for _ in 0..600 {
            step(&mut w);
        }
        let u = &w.units;
        // Crew are workers: they stand by (Idle) instead of holding.
        assert!(u.order.iter().all(|o| matches!(o, Order::Idle)));
        assert!(u.pos.iter().all(|p| p.dist(target) < 6.0));
    }

    fn base_world(seed: u64) -> World {
        let mut w = World::flat(seed);
        w.apply(&Command::Fortress);
        w
    }

    #[test]
    fn starting_base_has_a_core_guns_and_gaps() {
        let w = base_world(1);
        let s: Vec<_> = w.structures.iter().flatten().collect();
        assert!(w.core_id.is_some());
        assert_eq!(
            s.iter().filter(|s| s.kind.weapon().is_some()).count(),
            12 + 6
        );
        assert!(
            s.iter()
                .filter(|s| s.kind.weapon().is_some()
                    && s.kind != crate::structures::StructKind::Mortar)
                .all(|s| s.on_wall)
        );
        // Open ground at each gap (north, south, east, west at r = 38).
        for k in 0..4 {
            let a = k as f32 * std::f32::consts::FRAC_PI_2;
            let p = V2::from_angle(a) * 38.0;
            assert!(w.walkable(p), "gap {k} is closed");
        }
    }

    #[test]
    fn drones_use_the_gaps_instead_of_breaking_the_wall() {
        let mut w = base_world(2);
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(80.0, 30.0),
            count: 1,
            spread: 0.0,
        });
        // Remove the guns so the drone survives to show its path.
        let guns: Vec<u32> = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind.weapon().is_some())
            .map(|s| s.id)
            .collect();
        for g in guns {
            w.apply(&Command::Demolish(g));
        }
        let walls_before = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == crate::structures::StructKind::Wall)
            .count();
        let mut crossed_ring_at = None;
        for _ in 0..600 {
            step(&mut w);
            if w.units.is_empty() {
                break;
            }
            let p = w.units.pos[0];
            if crossed_ring_at.is_none() && p.len() < 36.0 {
                crossed_ring_at = Some(p);
            }
        }
        let p = crossed_ring_at.expect("drone got inside the ring");
        // It came in through the east gap (angle 0), the nearest one.
        assert!(p.y.abs() < 8.0 && p.x > 0.0, "entered at {p:?}");
        let walls_after = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == crate::structures::StructKind::Wall)
            .count();
        assert_eq!(walls_before, walls_after);
    }

    #[test]
    fn drones_break_a_closed_ring_and_hit_the_core() {
        let mut w = World::flat(3);
        w.apply(&Command::Place {
            kind: crate::structures::StructKind::Core,
            a: V2::ZERO,
            b: V2::ZERO,
            yaw: 0.0,
        });
        // A closed square of wall at 20 m.
        let c = [
            V2::new(-20.0, -20.0),
            V2::new(20.0, -20.0),
            V2::new(20.0, 20.0),
            V2::new(-20.0, 20.0),
        ];
        for k in 0..4 {
            w.apply(&Command::Place {
                kind: crate::structures::StructKind::Wall,
                a: c[k],
                b: c[(k + 1) % 4],
                yaw: 0.0,
            });
        }
        w.update_fields();
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(60.0, 0.0),
            count: 200,
            spread: 6.0,
        });
        let wall_hp = |w: &World| -> f32 {
            w.structures
                .iter()
                .flatten()
                .filter(|s| s.kind == crate::structures::StructKind::Wall)
                .map(|s| s.hp)
                .sum()
        };
        let full = wall_hp(&w);
        for _ in 0..600 {
            step(&mut w);
        }
        assert!(wall_hp(&w) < full, "walls untouched");
        // Keep going until the wall breaks and the Core takes damage.
        for _ in 0..3000 {
            step(&mut w);
        }
        let hurt = w
            .core_id
            .and_then(|id| w.structure(id))
            .is_none_or(|c| c.hp < c.max_hp());
        assert!(hurt, "core untouched");
    }

    /// Runs a wave against a world and returns (hive left, Core HP fraction,
    /// kills and shots per weapon).
    fn run_wave(
        mut w: World,
        count: u32,
        ticks: usize,
    ) -> (
        usize,
        f32,
        [usize; WeaponKind::COUNT],
        [usize; WeaponKind::COUNT],
    ) {
        w.spawner.enabled = false;
        w.apply(&Command::Wave(count));
        let mut killed_by = [0usize; crate::weapons::WeaponKind::COUNT];
        let mut shots = [0usize; crate::weapons::WeaponKind::COUNT];
        for _ in 0..ticks {
            step(&mut w);
            for e in &w.events {
                match e {
                    Event::UnitDied { weapon, .. } => killed_by[*weapon as usize] += 1,
                    Event::Shot { weapon, .. } => shots[*weapon as usize] += 1,
                    _ => {}
                }
            }
        }
        let core = w
            .core_id
            .and_then(|id| w.structure(id))
            .map_or(0.0, |c| c.hp / c.max_hp());
        (w.count_team(Team::Hive), core, killed_by, shots)
    }

    #[test]
    fn the_starting_base_holds_an_early_wave() {
        let (left, core, kills, shots) = run_wave(base_world(4), 500, 2400);
        eprintln!("early wave: left {left}, core {core:.2}, kills {kills:?}, shots {shots:?}");
        assert_eq!(left, 0);
        assert!(core > 0.9, "core {core}");
    }

    #[test]
    fn a_reinforced_funnel_holds_2000_drones() {
        use crate::structures::StructKind;
        let mut w = base_world(4);
        // The Hive comes from the east. Two machine guns and an autocannon
        // inside each gap, and a second row at the east gap, as a player
        // would add.
        for k in 0..4 {
            let a = k as f32 * std::f32::consts::FRAC_PI_2;
            let out = V2::from_angle(a);
            let side = out.perp();
            let mut guns = vec![
                (StructKind::MachineGun, out * 30.0 + side * 9.0),
                (StructKind::MachineGun, out * 30.0 - side * 9.0),
                (StructKind::Autocannon, out * 30.0),
            ];
            if k == 0 {
                guns.extend([
                    (StructKind::MachineGun, out * 24.0 + side * 5.0),
                    (StructKind::MachineGun, out * 24.0 - side * 5.0),
                    (StructKind::Autocannon, out * 28.0 + side * 16.0),
                    (StructKind::Autocannon, out * 28.0 - side * 16.0),
                ]);
            }
            for (kind, p) in guns {
                w.place_built(kind, p, p, a)
                    .expect("open ground inside the gap");
            }
        }
        let (left, core, kills, shots) = run_wave(w, 2000, 2400);
        eprintln!("funnel: left {left}, core {core:.2}, kills {kills:?}, shots {shots:?}");
        assert_eq!(left, 0);
        assert!(core > 0.75, "core {core}");
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::UnitKind;
    use crate::structures::StructKind;

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * crate::TICK_HZ as f32) as usize {
            step(w);
        }
    }

    /// A gun at the origin with endless ammunition, no Core, no spawning.
    fn range(kind: StructKind) -> (World, u32) {
        let mut w = World::flat(3);
        w.spawner.enabled = false;
        w.infinite_ammo = true;
        let id = w.place_built(kind, V2::ZERO, V2::ZERO, 0.0).unwrap();
        (w, id)
    }

    /// Drones that stay where they are put.
    fn drones_at(w: &mut World, at: V2, n: u32) -> Vec<UnitId> {
        let before = w.units.len();
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: at,
            count: n,
            spread: 1.5,
        });
        let ids: Vec<UnitId> = w.units.id[before..].to_vec();
        w.apply(&Command::HoldHere {
            units: ids.clone(),
            leash: 2.0,
        });
        ids
    }

    fn alive(w: &World, ids: &[UnitId]) -> usize {
        ids.iter()
            .filter(|id| w.units.index_of(**id).is_some())
            .count()
    }

    #[test]
    fn hold_fire_never_shoots() {
        let (mut w, gun) = range(StructKind::MachineGun);
        let d = drones_at(&mut w, V2::new(15.0, 0.0), 10);
        w.set_fire_order(gun, FireOrder::Hold);
        run(&mut w, 3.0);
        assert_eq!(alive(&w, &d), 10);
        w.set_fire_order(gun, FireOrder::Free);
        run(&mut w, 6.0);
        assert_eq!(alive(&w, &d), 0);
    }

    #[test]
    fn field_of_fire_only_covers_the_drawn_arc() {
        let (mut w, gun) = range(StructKind::MachineGun);
        let east = drones_at(&mut w, V2::new(20.0, 0.0), 8);
        let west = drones_at(&mut w, V2::new(-20.0, 0.0), 8);
        let far = drones_at(&mut w, V2::new(0.0, 28.0), 8);
        // From 30 degrees below east, sweeping 60 degrees, out to 25 m.
        w.set_fire_order(
            gun,
            FireOrder::Field {
                from: -0.52,
                sweep: 1.05,
                range: 25.0,
            },
        );
        run(&mut w, 8.0);
        assert_eq!(alive(&w, &east), 0);
        assert_eq!(alive(&w, &west), 8);
        assert_eq!(alive(&w, &far), 8);
    }

    #[test]
    fn cover_point_targets_come_first() {
        let (mut w, gun) = range(StructKind::MachineGun);
        let near = drones_at(&mut w, V2::new(10.0, 0.0), 12);
        let covered = drones_at(&mut w, V2::new(-25.0, 5.0), 12);
        w.set_fire_order(gun, FireOrder::Cover(V2::new(-25.0, 5.0)));
        run(&mut w, 2.0);
        assert!(
            alive(&w, &covered) < alive(&w, &near),
            "{} {}",
            alive(&w, &covered),
            alive(&w, &near)
        );
    }

    #[test]
    fn focus_target_is_shot_first_then_free_fire() {
        let (mut w, gun) = range(StructKind::Autocannon);
        let close = drones_at(&mut w, V2::new(8.0, 0.0), 6);
        let far = drones_at(&mut w, V2::new(-30.0, 0.0), 1);
        w.set_fire_order(gun, FireOrder::Focus(far[0].to_bits()));
        run(&mut w, 1.5);
        assert_eq!(alive(&w, &far), 0);
        assert_eq!(alive(&w, &close), 6);
        run(&mut w, 0.2);
        assert_eq!(w.structure(gun).unwrap().fire, FireOrder::Free);
        run(&mut w, 6.0);
        assert_eq!(alive(&w, &close), 0);
    }

    #[test]
    fn mortars_shell_spots_in_turn_with_no_target_there() {
        let (mut w, gun) = range(StructKind::Mortar);
        let a = V2::new(30.0, 0.0);
        let b = V2::new(0.0, -40.0);
        w.set_fire_order(
            gun,
            FireOrder::Spot {
                points: vec![a, b],
                next: 0,
            },
        );
        let mut hits = Vec::new();
        for _ in 0..(20 * crate::TICK_HZ) {
            step(&mut w);
            for e in &w.events {
                if let Event::Impact { at, .. } = e {
                    hits.push(V2::new(at[0], at[2]));
                }
            }
        }
        assert!(hits.len() >= 4, "{hits:?}");
        assert!(hits.iter().all(|h| h.dist(a) <= 3.0 || h.dist(b) <= 3.0));
        assert!(hits.iter().any(|h| h.dist(a) <= 3.0) && hits.iter().any(|h| h.dist(b) <= 3.0));
        // Machine guns cannot be told to fire at a spot.
        let mg = w
            .place_built(StructKind::MachineGun, V2::new(-20.0, 20.0), V2::ZERO, 0.0)
            .unwrap();
        w.set_fire_order(
            mg,
            FireOrder::Spot {
                points: vec![a],
                next: 0,
            },
        );
        assert_eq!(w.structure(mg).unwrap().fire, FireOrder::Free);
    }

    fn walker(w: &mut World, at: V2) -> UnitId {
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: at,
            count: 1,
            spread: 0.0,
        });
        *w.units.id.last().unwrap()
    }

    #[test]
    fn patrols_walk_back_and_forth() {
        let mut w = World::flat(4);
        w.spawner.enabled = false;
        let u = walker(&mut w, V2::new(-20.0, 0.0));
        w.apply(&Command::Order {
            units: vec![u],
            order: Order::Patrol {
                a: V2::ZERO,
                b: V2::new(20.0, 0.0),
                back: false,
            },
            queue: false,
        });
        let (mut east, mut west_again) = (false, false);
        for _ in 0..(40 * crate::TICK_HZ) {
            step(&mut w);
            let p = w.units.pos[w.units.index_of(u).unwrap()];
            if p.x > 17.0 {
                east = true;
            }
            if east && p.x < -17.0 {
                west_again = true;
            }
        }
        assert!(east && west_again);
    }

    #[test]
    fn guards_chase_the_hive_near_their_structure_then_return() {
        let mut w = World::flat(6);
        w.spawner.enabled = false;
        let depot = w
            .place_built(StructKind::Depot, V2::new(40.0, 0.0), V2::ZERO, 0.0)
            .unwrap();
        let u = walker(&mut w, V2::new(-10.0, 0.0));
        w.apply(&Command::Order {
            units: vec![u],
            order: Order::Guard {
                id: depot,
                at: V2::ZERO,
            },
            queue: false,
        });
        run(&mut w, 25.0);
        let at = |w: &World| w.units.pos[w.units.index_of(u).unwrap()];
        assert!(at(&w).dist(V2::new(40.0, 0.0)) < 10.0);
        let d = drones_at(&mut w, V2::new(40.0, 22.0), 3);
        run(&mut w, 10.0);
        assert_eq!(alive(&w, &d), 0);
        run(&mut w, 15.0);
        assert!(at(&w).dist(V2::new(40.0, 0.0)) < 10.0);
        // The structure goes: the guard holds where it stood guard.
        w.remove_structure(depot, true);
        run(&mut w, 1.0);
        let i = w.units.index_of(u).unwrap();
        assert!(matches!(w.units.order[i], Order::Hold { .. }));
    }

    #[test]
    fn retreat_walks_back_to_the_core() {
        let mut w = World::flat(7);
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        let u = walker(&mut w, V2::new(60.0, 40.0));
        w.apply(&Command::Retreat(vec![u]));
        run(&mut w, 40.0);
        let p = w.units.pos[w.units.index_of(u).unwrap()];
        assert!(p.dist(w.core_pos) < 16.0, "{p:?}");
    }
}
