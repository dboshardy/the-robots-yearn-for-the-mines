//! What the front end reads after each tick.
//!
//! Render data is built on the worker pool in Godot's MultiMesh buffer layout
//! (3D transform, 12 floats, then custom data, 4 floats), so the main thread
//! only copies one buffer per unit kind to the renderer.

use crate::kinds::{Team, UnitKind};
use crate::structures::StructKind;
use crate::tick::StageTimes;
use crate::world::{Event, World};
use rayon::prelude::*;
use std::sync::Arc;

/// Floats per instance: 12 for the transform, 4 for custom data.
pub const INSTANCE_FLOATS: usize = 16;

#[derive(Clone, Debug, Default)]
pub struct RenderBatch {
    pub kind: Option<UnitKind>,
    pub count: usize,
    /// `count * INSTANCE_FLOATS` floats. Custom data is
    /// (previous x - x, previous z - z, HP fraction, previous heading - heading)
    /// so a shader can interpolate between ticks.
    pub buffer: Vec<f32>,
}

#[derive(Clone, Copy, Debug)]
pub struct ColonyUnit {
    pub id: u64,
    pub kind: UnitKind,
    pub pos: [f32; 3],
    pub prev: [f32; 3],
}

/// A structure as the front end draws it.
#[derive(Clone, Copy, Debug)]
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
}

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
    /// Arcing shells in flight, (x, height, z).
    pub shells: Vec<[f32; 3]>,
    /// What happened this tick.
    pub events: Vec<Event>,
    /// Structure kind per navigation cell (see `World::cell_kind`).
    pub cell_kind: Arc<Vec<u8>>,
    /// Core HP fraction; 0 once destroyed.
    pub core_hp: f32,
    pub defeated: bool,
    pub spawning: bool,
    /// Seconds to the next scheduled wave.
    pub next_wave_s: f32,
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
        for (i, k) in u.kind.iter().enumerate() {
            per_kind[*k as usize].push(i as u32);
        }
        let batches = UnitKind::ALL
            .iter()
            .map(|&kind| {
                let idx = &per_kind[kind as usize];
                let max_hp = kind.stats().max_hp;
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
                            (u.hp[i] / max_hp).clamp(0.0, 1.0),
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
            .filter(|&i| u.team[i] == Team::Colony)
            .map(|i| {
                let at = |p: crate::math::V2| [p.x, world.terrain.height_at(p), p.y];
                ColonyUnit {
                    id: u.id[i].to_bits(),
                    kind: u.kind[i],
                    pos: at(u.pos[i]),
                    prev: at(u.prev_pos[i]),
                }
            })
            .collect();
        Snapshot {
            tick: world.tick,
            times,
            snapshot_ms: start.elapsed().as_secs_f32() * 1000.0,
            threads,
            colony_units: world.count_team(Team::Colony),
            hive_units: world.count_team(Team::Hive),
            batches,
            colony,
            structures: world
                .structures
                .iter()
                .flatten()
                .map(|s| StructView {
                    id: s.id,
                    kind: s.kind,
                    pos: [s.pos.x, world.terrain.height_at(s.pos), s.pos.y],
                    a: [s.a.x, s.a.y],
                    b: [s.b.x, s.b.y],
                    yaw: s.yaw,
                    aim: s.aim,
                    prev_aim: s.prev_aim,
                    hp: (s.hp / s.max_hp()).clamp(0.0, 1.0),
                    on_wall: s.on_wall,
                })
                .collect(),
            shells: world
                .projectiles
                .iter()
                .filter(|p| p.weapon.stats().speed == 0.0)
                .map(|p| p.at(world.terrain.height_at(p.to)))
                .collect(),
            events: world.events.clone(),
            cell_kind: world.cell_kind.clone(),
            core_hp: world
                .core_id
                .and_then(|id| world.structure(id))
                .map_or(0.0, |c| c.hp / c.max_hp()),
            defeated: world.defeated,
            spawning: world.spawner.enabled,
            next_wave_s: world.spawner.next_wave_in(world.tick).unwrap_or(0.0),
        }
    }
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
