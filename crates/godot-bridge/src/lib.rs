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
    base: Base<RefCounted>,
}

#[godot_api]
impl Battle {
    /// Floats per instance in `instance_buffer` (transform 12 + custom 4).
    #[constant]
    const INSTANCE_FLOATS: i64 = INSTANCE_FLOATS as i64;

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

impl Battle {
    fn batch(&self, kind: i64) -> Option<&game_core::snapshot::RenderBatch> {
        let i = usize::try_from(kind).ok()?;
        self.snap.as_ref()?.batches.get(i)
    }
}
