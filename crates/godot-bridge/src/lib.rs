//! Godot binding for the game core (godot-rust gdext).
//!
//! Exposes one class, `Battle`. GDScript starts it, sends commands, and each
//! frame calls `poll()`; when a new tick has finished it copies the render
//! buffers into MultiMeshes. No per-unit work happens on Godot's main thread.

use std::sync::Arc;
use std::time::Instant;

use game_core::command::Command;
use game_core::kinds::{Team, UnitKind};
use game_core::math::V2;
use game_core::runner::{default_threads, Control, Runner};
use game_core::snapshot::{Snapshot, INSTANCE_FLOATS};
use game_core::structures::StructKind;
use game_core::units::{Order, UnitId};
use game_core::world::{check_place, Event};
use game_core::TICK_HZ;
use godot::prelude::*;

struct MinesExtension;

#[gdextension]
unsafe impl ExtensionLibrary for MinesExtension {}

#[derive(GodotClass)]
#[class(base = RefCounted, init)]
pub struct Battle {
    runner: Option<Runner>,
    snap: Option<Arc<Snapshot>>,
    /// When the current snapshot was first seen, for tick interpolation.
    seen_at: Option<Instant>,
    speed: u32,
    seed: i64,
    base: Base<RefCounted>,
}

#[godot_api]
impl Battle {
    /// Floats per instance in `instance_buffer` (transform 12 + custom 4).
    #[constant]
    const INSTANCE_FLOATS: i64 = INSTANCE_FLOATS as i64;
    /// Floats per structure in `structures`.
    #[constant]
    const STRUCT_FLOATS: i64 = 14;
    /// Floats per event in `take_events`.
    #[constant]
    const EVENT_FLOATS: i64 = 10;

    /// Worker threads used when `start` is given 0: all cores but one.
    #[func]
    fn default_threads() -> i64 {
        default_threads() as i64
    }

    /// Starts a new battle. `threads` <= 0 uses `default_threads()`.
    #[func]
    fn start(&mut self, seed: i64, threads: i64) {
        let threads = if threads <= 0 {
            default_threads()
        } else {
            threads as usize
        };
        // Dropping the old runner joins its thread before the new one starts.
        self.runner = None;
        self.runner = Some(Runner::start(seed as u64, threads));
        self.snap = None;
        self.seen_at = None;
        self.speed = 1;
        self.seed = seed;
    }

    /// The seed the running battle was started with.
    #[func]
    fn seed(&self) -> i64 {
        self.seed
    }

    /// Navigation cells per side of the map.
    #[func]
    fn terrain_n(&self) -> i64 {
        self.runner.as_ref().map_or(0, |r| r.terrain().n as i64)
    }

    /// Navigation cell size, meters.
    #[func]
    fn terrain_cell(&self) -> f32 {
        self.runner.as_ref().map_or(0.0, |r| r.terrain().cell)
    }

    /// Half the map side, meters. Cell (x, z) spans
    /// [-half + x * cell, -half + (x + 1) * cell] on each axis.
    #[func]
    fn terrain_half(&self) -> f32 {
        self.runner.as_ref().map_or(0.0, |r| r.terrain().half)
    }

    /// Render height of every cell corner, (n + 1)^2 values, row by row in z.
    /// Rock corners are lifted.
    #[func]
    fn terrain_heights(&self) -> PackedFloat32Array {
        self.runner
            .as_ref()
            .map_or_else(PackedFloat32Array::new, |r| {
                PackedFloat32Array::from(&r.terrain().render[..])
            })
    }

    /// 1 for each rock cell, 0 for open ground, n^2 values, row by row in z.
    #[func]
    fn terrain_blocked(&self) -> PackedByteArray {
        self.runner.as_ref().map_or_else(PackedByteArray::new, |r| {
            r.terrain().blocked.iter().map(|b| u8::from(*b)).collect()
        })
    }

    /// Walkable ground height at (x, z).
    #[func]
    fn height_at(&self, x: f32, z: f32) -> f32 {
        self.runner
            .as_ref()
            .map_or(0.0, |r| r.terrain().height_at(V2::new(x, z)))
    }

    /// Enemy spawn node positions as (x, z).
    #[func]
    fn spawn_nodes(&self) -> PackedVector2Array {
        self.runner
            .as_ref()
            .map_or_else(PackedVector2Array::new, |r| {
                r.spawn_nodes()
                    .iter()
                    .map(|p| Vector2::new(p.x, p.y))
                    .collect()
            })
    }

    /// Ids of every Colony unit in the current snapshot.
    #[func]
    fn colony_ids(&self) -> PackedInt64Array {
        self.snap.as_ref().map_or_else(PackedInt64Array::new, |s| {
            s.colony.iter().map(|c| c.id as i64).collect()
        })
    }

    /// Kind of every Colony unit (see `kind_name`), same order as `colony_ids`.
    #[func]
    fn colony_kinds(&self) -> PackedByteArray {
        self.snap.as_ref().map_or_else(PackedByteArray::new, |s| {
            s.colony.iter().map(|c| c.kind as u8).collect()
        })
    }

    /// Positions of every Colony unit, same order as `colony_ids`, between
    /// last tick and this one by `tick_alpha` (matches what is drawn).
    #[func]
    fn colony_positions(&self) -> PackedVector3Array {
        let a = self.tick_alpha();
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.colony
                    .iter()
                    .map(|c| {
                        let l = |k: usize| c.prev[k] + (c.pos[k] - c.prev[k]) * a;
                        Vector3::new(l(0), l(1), l(2))
                    })
                    .collect()
            })
    }

    /// Orders units to walk to (x, z). With `queue`, units already moving add
    /// it as their next waypoint.
    #[func]
    fn order_move(&self, ids: PackedInt64Array, x: f32, z: f32, queue: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::Order {
                units: to_ids(&ids),
                order: Order::Move(V2::new(x, z)),
                queue,
            });
        }
    }

    /// Orders units to hold ground where they stand.
    #[func]
    fn order_hold(&self, ids: PackedInt64Array) {
        if let Some(r) = &self.runner {
            r.command(Command::HoldHere {
                units: to_ids(&ids),
                leash: 4.0,
            });
        }
    }

    /// Lays out the starting base (Core, buildings, wall ring, guns).
    #[func]
    fn starting_base(&self) {
        if let Some(r) = &self.runner {
            r.command(Command::StartingBase);
        }
    }

    /// Structure kind names, indexed by kind number.
    #[func]
    fn struct_kind_name(kind: i64) -> GString {
        u8::try_from(kind)
            .ok()
            .and_then(StructKind::from_u8)
            .map_or("", |k| k.name())
            .into()
    }

    /// Every structure, `STRUCT_FLOATS` floats each: id, kind, x, y, z,
    /// wall start x, z, wall end x, z, facing, aim, last tick's aim, HP
    /// fraction, 1 if standing on a wall.
    #[func]
    fn structures(&self) -> PackedFloat32Array {
        let Some(s) = &self.snap else {
            return PackedFloat32Array::new();
        };
        let mut out = Vec::with_capacity(s.structures.len() * Self::STRUCT_FLOATS as usize);
        for v in &s.structures {
            out.extend_from_slice(&[
                v.id as f32,
                v.kind as u8 as f32,
                v.pos[0],
                v.pos[1],
                v.pos[2],
                v.a[0],
                v.a[1],
                v.b[0],
                v.b[1],
                v.yaw,
                v.aim,
                v.prev_aim,
                v.hp,
                if v.on_wall { 1.0 } else { 0.0 },
            ]);
        }
        PackedFloat32Array::from(&out[..])
    }

    /// Mortar shells in flight.
    #[func]
    fn shells(&self) -> PackedVector3Array {
        self.snap
            .as_ref()
            .map_or_else(PackedVector3Array::new, |s| {
                s.shells
                    .iter()
                    .map(|p| Vector3::new(p[0], p[1], p[2]))
                    .collect()
            })
    }

    /// Events since the last call, `EVENT_FLOATS` floats each: type, sub,
    /// x0, y0, z0, x1, y1, z1, a, b. Types: 0 shot (sub weapon, from, to),
    /// 1 impact (sub weapon, at), 2 unit died (sub unit kind, at, a heading,
    /// b weapon), 3 structure died (sub kind, at, b id), 4 melee strike (at).
    #[func]
    fn take_events(&self) -> PackedFloat32Array {
        let Some(r) = &self.runner else {
            return PackedFloat32Array::new();
        };
        let ev = r.take_events();
        let mut out = Vec::with_capacity(ev.len() * Self::EVENT_FLOATS as usize);
        for e in ev {
            let rec: [f32; 10] = match e {
                Event::Shot { weapon, from, to } => [
                    0.0,
                    weapon as u8 as f32,
                    from[0],
                    from[1],
                    from[2],
                    to[0],
                    to[1],
                    to[2],
                    0.0,
                    0.0,
                ],
                Event::Impact { weapon, at } => [
                    1.0,
                    weapon as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                ],
                Event::UnitDied {
                    kind,
                    at,
                    heading,
                    weapon,
                } => [
                    2.0,
                    kind as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    heading,
                    weapon as u8 as f32,
                ],
                Event::StructureDied { id, kind, at } => [
                    3.0,
                    kind as u8 as f32,
                    at[0],
                    at[1],
                    at[2],
                    0.0,
                    0.0,
                    0.0,
                    0.0,
                    id as f32,
                ],
                Event::Melee { at } => [4.0, 0.0, at[0], at[1], at[2], 0.0, 0.0, 0.0, 0.0, 0.0],
            };
            out.extend_from_slice(&rec);
        }
        PackedFloat32Array::from(&out[..])
    }

    /// Checks a placement against the latest snapshot. Returns `ok`,
    /// `reason` (empty when ok), the snapped center `x`, `z`, and for guns
    /// `on_wall`.
    #[func]
    fn check_place(&self, kind: GString, ax: f32, az: f32, bx: f32, bz: f32) -> VarDictionary {
        let (Some(r), Some(s)) = (&self.runner, &self.snap) else {
            return vdict! { "ok" => false, "reason" => "not running", "x" => ax, "z" => az };
        };
        let Some(kind) = StructKind::from_name(&kind.to_string()) else {
            return vdict! { "ok" => false, "reason" => "unknown kind", "x" => ax, "z" => az };
        };
        if s.cell_kind.is_empty() {
            return vdict! { "ok" => false, "reason" => "waiting for the map", "x" => ax, "z" => az };
        }
        match check_place(
            r.terrain(),
            &s.cell_kind,
            kind,
            V2::new(ax, az),
            V2::new(bx, bz),
        ) {
            Ok((c, cells)) => {
                let wall = StructKind::Wall as u8;
                let on_wall = cells.iter().any(|&k| s.cell_kind[k] == wall);
                vdict! { "ok" => true, "reason" => "", "x" => c.x, "z" => c.y, "on_wall" => on_wall }
            }
            Err(e) => vdict! { "ok" => false, "reason" => e.as_str(), "x" => ax, "z" => az },
        }
    }

    /// Builds a structure: walls from (ax, az) to (bx, bz), anything else at
    /// (ax, az) facing `yaw`. Returns false for an unknown kind.
    #[func]
    fn place(&self, kind: GString, ax: f32, az: f32, bx: f32, bz: f32, yaw: f32) -> bool {
        let (Some(r), Some(kind)) = (&self.runner, StructKind::from_name(&kind.to_string())) else {
            return false;
        };
        r.command(Command::Place {
            kind,
            a: V2::new(ax, az),
            b: V2::new(bx, bz),
            yaw,
        });
        true
    }

    /// A gun's (minimum, maximum) range in meters; zero for other kinds.
    #[func]
    fn weapon_range(kind: GString) -> Vector2 {
        StructKind::from_name(&kind.to_string())
            .and_then(|k| k.weapon())
            .map_or(Vector2::ZERO, |w| {
                Vector2::new(w.stats().min_range, w.stats().range)
            })
    }

    #[func]
    fn demolish(&self, id: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Demolish(id.max(0) as u32));
        }
    }

    /// Turns scheduled enemy spawning (trickle and waves) on or off.
    #[func]
    fn set_spawning(&self, on: bool) {
        if let Some(r) = &self.runner {
            r.command(Command::SetSpawning(on));
        }
    }

    /// Launches a wave of `count` units now, split over the spawn nodes.
    #[func]
    fn wave(&self, count: i64) {
        if let Some(r) = &self.runner {
            r.command(Command::Wave(count.clamp(0, 200_000) as u32));
        }
    }

    #[func]
    fn stop(&mut self) {
        self.runner = None;
        self.snap = None;
    }

    #[func]
    fn is_running(&self) -> bool {
        self.runner.is_some()
    }

    /// Fetches the latest snapshot. Returns true when a new tick finished
    /// since the last call, which is when render buffers should be re-uploaded.
    #[func]
    fn poll(&mut self) -> bool {
        let Some(r) = &self.runner else {
            return false;
        };
        let s = r.latest();
        let new = self.snap.as_ref().is_none_or(|old| old.tick != s.tick);
        if new {
            self.snap = Some(s);
            self.seen_at = Some(Instant::now());
        }
        new
    }

    /// How far the display is between the previous and the current tick, 0 to 1.
    #[func]
    fn tick_alpha(&self) -> f32 {
        let Some(t) = self.seen_at else {
            return 1.0;
        };
        let interval = 1.0 / (TICK_HZ * self.speed.max(1)) as f32;
        (t.elapsed().as_secs_f32() / interval).clamp(0.0, 1.0)
    }

    #[func]
    fn kind_count() -> i64 {
        UnitKind::COUNT as i64
    }

    #[func]
    fn kind_name(kind: i64) -> GString {
        u8::try_from(kind)
            .ok()
            .and_then(UnitKind::from_u8)
            .map_or("", |k| k.name())
            .into()
    }

    #[func]
    fn instance_count(&self, kind: i64) -> i64 {
        self.batch(kind).map_or(0, |b| b.count as i64)
    }

    /// MultiMesh buffer for one unit kind: per instance a 3D transform
    /// (12 floats) and custom data (dx, dz to the previous tick, HP fraction,
    /// heading change), zero-padded to `capacity` instances so a MultiMesh
    /// can keep its allocation while the unit count changes. Pass to
    /// `RenderingServer.multimesh_set_buffer`.
    #[func]
    fn instance_buffer(&self, kind: i64, capacity: i64) -> PackedFloat32Array {
        let Some(b) = self.batch(kind) else {
            return PackedFloat32Array::new();
        };
        let cap = (capacity.max(0) as usize).max(b.count);
        let mut a = PackedFloat32Array::from(&b.buffer[..]);
        a.resize(cap * INSTANCE_FLOATS);
        a
    }

    /// Timings and counts for the debug overlay.
    #[func]
    fn stats(&self) -> VarDictionary {
        let Some(s) = &self.snap else {
            return VarDictionary::new();
        };
        vdict! {
            "tick" => s.tick as i64,
            "tick_ms" => s.times.total,
            "grid_ms" => s.times.grid,
            "steer_ms" => s.times.steer,
            "integrate_ms" => s.times.integrate,
            "snapshot_ms" => s.snapshot_ms,
            "threads" => s.threads as i64,
            "colony_units" => s.colony_units as i64,
            "hive_units" => s.hive_units as i64,
            "speed" => self.speed as i64,
            "combat_ms" => s.times.combat,
            "core_hp" => s.core_hp,
            "defeated" => s.defeated,
            "structures" => s.structures.len() as i64,
            "spawning" => s.spawning,
            "next_wave_s" => s.next_wave_s,
        }
    }

    /// Spawns `count` units of the named kind (see `kind_name`) in a disc of
    /// radius `spread` around (x, z). Returns false for an unknown kind.
    #[func]
    fn spawn(&self, kind: GString, x: f32, z: f32, count: i64, spread: f32) -> bool {
        let (Some(r), Some(kind)) = (&self.runner, UnitKind::from_name(&kind.to_string())) else {
            return false;
        };
        r.command(Command::Spawn {
            kind,
            center: V2::new(x, z),
            count: count.clamp(0, 200_000) as u32,
            spread: spread.max(0.0),
        });
        true
    }

    /// Removes every unit of a team: "colony" or "hive". Returns false otherwise.
    #[func]
    fn kill_team(&self, team: GString) -> bool {
        let team = match team.to_string().as_str() {
            "colony" => Team::Colony,
            "hive" => Team::Hive,
            _ => return false,
        };
        if let Some(r) = &self.runner {
            r.command(Command::KillTeam(team));
        }
        true
    }

    /// Game speed: 1, 2 or 3.
    #[func]
    fn set_speed(&mut self, speed: i64) {
        self.speed = speed.clamp(1, 3) as u32;
        if let Some(r) = &self.runner {
            r.send(Control::SetSpeed(self.speed));
        }
    }
}

fn to_ids(ids: &PackedInt64Array) -> Vec<UnitId> {
    ids.as_slice()
        .iter()
        .map(|b| UnitId::from_bits(*b as u64))
        .collect()
}

impl Battle {
    fn batch(&self, kind: i64) -> Option<&game_core::snapshot::RenderBatch> {
        let i = usize::try_from(kind).ok()?;
        self.snap.as_ref()?.batches.get(i)
    }
}
