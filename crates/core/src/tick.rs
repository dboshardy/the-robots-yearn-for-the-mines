//! One fixed tick, as a sequence of stages.
//!
//! Every per-unit stage is a parallel map from read-only inputs to a fresh
//! output array, so the result is the same at any thread count. Call
//! [`step`] inside the rayon pool that should run it.

use std::time::Instant;

use crate::kinds::Team;
use crate::math::{hash_unit, turn_toward, V2};
use crate::units::Order;
use crate::world::{World, MAP_HALF};
use crate::TICK_DT;
use rayon::prelude::*;

/// Hive units stop pressing toward the Core inside this radius.
const CORE_STANDOFF: f32 = 8.0;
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
}

pub fn step(world: &mut World) -> StageTimes {
    let t0 = Instant::now();
    let mut times = StageTimes::default();

    // Stage 1: grid build.
    world.grid.rebuild(&world.units.pos);
    let t1 = Instant::now();
    times.grid = ms(t0, t1);

    // Stage 2: sense and decide. Desired velocity from the order, plus
    // separation from neighbors read from the grid.
    let steered: Vec<Steer> = {
        let u = &world.units;
        let grid = &world.grid;
        let core = world.core_pos;
        let seed = world.seed;
        let tick = world.tick;
        (0..u.len())
            .into_par_iter()
            .with_min_len(CHUNK)
            .map(|i| {
                let stats = u.kind[i].stats();
                let p = u.pos[i];
                let mut order = u.order[i];

                let target = match order {
                    Order::Idle if u.team[i] == Team::Hive => {
                        if p.dist(core) > CORE_STANDOFF {
                            Some(core)
                        } else {
                            None
                        }
                    }
                    Order::Idle => None,
                    Order::Move(t) => {
                        if p.dist(t) <= ARRIVE {
                            order = Order::Hold {
                                anchor: t,
                                leash: HOLD_LEASH,
                            };
                            None
                        } else {
                            Some(t)
                        }
                    }
                    Order::Hold { anchor, leash } => {
                        if p.dist(anchor) > leash * 0.5 {
                            Some(anchor)
                        } else {
                            None
                        }
                    }
                };

                let mut desired = match target {
                    Some(t) => {
                        let d = t - p;
                        let dist = d.len();
                        // Slow down over the last two meters.
                        d.norm() * stats.speed * (dist / 2.0).min(1.0)
                    }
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
                }
            })
            .collect()
    };
    let t2 = Instant::now();
    times.steer = ms(t1, t2);

    // Stage 3: integrate.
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
            *v = s.vel;
            *h = s.heading;
            *o = s.order;
            let n = *p + s.vel * TICK_DT;
            *p = V2::new(
                n.x.clamp(-MAP_HALF, MAP_HALF),
                n.y.clamp(-MAP_HALF, MAP_HALF),
            );
        });
    let t3 = Instant::now();
    times.integrate = ms(t2, t3);

    // Stage 4: serial bookkeeping (deaths, spawns, economy from milestone 2).
    world.tick += 1;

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
        let mut w = World::new(1);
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
        let mut w = World::new(3);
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
        });
        for _ in 0..300 {
            step(&mut w);
        }
        assert!(w.units.pos[0].dist(target) < 1.5);
        assert!(matches!(w.units.order[0], Order::Hold { .. }));
    }
}
