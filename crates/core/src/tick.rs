//! One fixed tick, as a sequence of stages.
//!
//! Every per-unit stage is a parallel map from read-only inputs to a fresh
//! output array, so the result is the same at any thread count. Call
//! [`step`] inside the rayon pool that should run it.

use std::time::Instant;

use crate::flow::FlowField;
use crate::kinds::Team;
use crate::math::{hash_unit, turn_toward, V2};
use crate::terrain::Terrain;
use crate::units::Order;
use crate::world::{World, CORE_STANDOFF};
use crate::TICK_DT;
use rayon::prelude::*;

/// Within this distance of a target a unit seeks it in a straight line
/// instead of following the flow field.
const DIRECT_SEEK: f32 = 3.0;
/// A Move order counts as arrived within this distance.
const ARRIVE: f32 = 1.0;
/// Default leash when a Move order turns into Hold ground.
const HOLD_LEASH: f32 = 4.0;
/// Extra gap kept between neighbors, meters.
const SEPARATION_PAD: f32 = 0.15;
/// Largest separation radius any unit uses; bounds grid queries.
const MAX_SEP_RANGE: f32 = 2.0 * 1.6 + SEPARATION_PAD;
/// Units per parallel work item.
const CHUNK: usize = 1024;

/// Time spent in each stage of the last tick, milliseconds.
#[derive(Clone, Copy, Debug, Default)]
pub struct StageTimes {
    pub grid: f32,
    pub steer: f32,
    pub integrate: f32,
    pub total: f32,
}

struct Steer {
    vel: crate::math::V2,
    heading: f32,
    order: Order,
    /// The unit reached its Move target and took its next waypoint.
    pop_waypoint: bool,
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

pub fn step(world: &mut World) -> StageTimes {
    let t0 = Instant::now();
    let mut times = StageTimes::default();

    // Stage 0: flow fields for new orders (parallel, usually nothing).
    world.update_fields();

    // Stage 1: grid build.
    world.grid.rebuild(&world.units.pos);
    let t1 = Instant::now();
    times.grid = ms(t0, t1);

    // Stage 2: sense and decide. Desired velocity from the order, plus
    // separation from neighbors read from the grid.
    let steered: Vec<Steer> = {
        let w = &*world;
        let u = &w.units;
        let grid = &w.grid;
        let terrain = &*w.terrain;
        let seed = w.seed;
        let tick = w.tick;
        (0..u.len())
            .into_par_iter()
            .with_min_len(CHUNK)
            .map(|i| {
                let stats = u.kind[i].stats();
                let p = u.pos[i];
                let mut order = u.order[i];
                let mut pop_waypoint = false;

                // (direction, distance left) toward the order's goal.
                let goal: Option<(V2, f32)> = match order {
                    Order::Idle if u.team[i] == Team::Hive => {
                        let f = &w.core_field;
                        // Straight-line gap to the standoff ring: a lower
                        // bound on walking distance, smooth for slowing down.
                        let left = (p.dist(w.core_pos) - CORE_STANDOFF).max(0.0);
                        if left > 0.0 && f.dist_at(terrain, p) > 0.0 {
                            let d = f.sample(terrain, p);
                            let d = if d == V2::ZERO {
                                (w.core_pos - p).norm()
                            } else {
                                d
                            };
                            Some((d, left))
                        } else {
                            None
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

                // Slow down over the last two meters.
                let mut desired = match goal {
                    Some((d, left)) => d * stats.speed * (left / 2.0).min(1.0),
                    None => V2::ZERO,
                };

                // Separation.
                let mut push = V2::ZERO;
                let ri = stats.radius;
                grid.for_each_near(p, MAX_SEP_RANGE, |j| {
                    let j = j as usize;
                    if j == i {
                        return;
                    }
                    let rj = u.kind[j].stats().radius;
                    let min = ri + rj + SEPARATION_PAD;
                    let d = p - u.pos[j];
                    let d2 = d.len2();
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
                });
                desired += push * (1.0 / TICK_DT) * 0.5;

                let max = stats.speed * 1.25;
                let vel = (u.vel[i] + (desired - u.vel[i]) * 0.5).clamp_len(max);
                let heading = if vel.len2() > 0.04 {
                    turn_toward(u.heading[i], vel.angle(), stats.turn_rate * TICK_DT)
                } else {
                    u.heading[i]
                };
                Steer {
                    vel,
                    heading,
                    order,
                    pop_waypoint,
                }
            })
            .collect()
    };
    let t2 = Instant::now();
    times.steer = ms(t1, t2);

    // Stage 3: integrate. Units slide along rock: if the full step lands on
    // a blocked cell, try each axis alone, else stay put.
    let terrain = world.terrain.clone();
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
            let (np, nv) = if !terrain.is_blocked(n) {
                (n, s.vel)
            } else if !terrain.is_blocked(V2::new(n.x, p.y)) {
                (V2::new(n.x, p.y), V2::new(s.vel.x, 0.0))
            } else if !terrain.is_blocked(V2::new(p.x, n.y)) {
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
    }
    let t3 = Instant::now();
    times.integrate = ms(t2, t3);

    // Stage 4: serial bookkeeping: scheduled spawns (deaths and economy from
    // milestone 2).
    world.tick += 1;
    world.run_spawner();

    times.total = ms(t0, Instant::now());
    times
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
        for seed in [7u64, 99] {
            let mut w = World::new(seed);
            w.apply(&Command::Wave(300));
            assert_eq!(w.units.len(), 300);
            // Drones walk 6 m/s; the far corner is under 250 m of path.
            for _ in 0..1200 {
                step(&mut w);
            }
            let u = &w.units;
            let near = u.pos.iter().filter(|p| p.len() < 30.0).count();
            assert!(
                near * 10 >= u.len() * 9,
                "seed {seed}: {near} of 300 near the Core"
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
        assert!(u.order.iter().all(|o| matches!(o, Order::Hold { .. })));
        assert!(u.pos.iter().all(|p| p.dist(target) < 6.0));
    }
}
