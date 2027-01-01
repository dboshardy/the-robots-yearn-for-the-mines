//! Fog of war: a coarse visibility grid the core writes every few ticks.
//!
//! Each cell is unexplored (never seen), explored (seen before), or visible
//! (inside the sight of a Colony unit, structure or flare now). The front end
//! darkens the ground by it and hides Hive units outside visible cells. Guns
//! see as far as they shoot, so fog never stops a gun from firing.

use crate::kinds::UnitKind;
use crate::math::V2;
use crate::miners::PLAYER;
use crate::structures::StructKind;
use crate::units::UnitId;
use crate::world::World;
use crate::TICK_DT;

/// Fog cell size, meters.
pub const FOG_CELL: f32 = 4.0;
/// Ticks between visibility updates.
pub const FOG_EVERY: u64 = 5;

pub const UNEXPLORED: u8 = 0;
pub const EXPLORED: u8 = 1;
pub const VISIBLE: u8 = 2;

/// Scout Flare: reveals a disc for a while, thrown within reach of the scout.
pub const FLARE_RADIUS: f32 = 20.0;
pub const FLARE_SECS: f32 = 15.0;
pub const FLARE_REACH: f32 = 80.0;
pub const FLARE_COOLDOWN: f32 = 30.0;

#[derive(Clone, Debug)]
pub struct Fog {
    pub half: f32,
    /// Cells per side.
    pub n: usize,
    /// Per cell, row-major by z: UNEXPLORED, EXPLORED or VISIBLE.
    pub state: Vec<u8>,
    /// Burning flares: position, seconds left.
    pub flares: Vec<(V2, f32)>,
    /// Off: everything counts as visible (before landing, debug mode).
    pub off: bool,
}

impl Fog {
    pub fn new(half: f32) -> Fog {
        let n = (2.0 * half / FOG_CELL).ceil() as usize;
        Fog {
            half,
            n,
            state: vec![UNEXPLORED; n * n],
            flares: Vec::new(),
            off: true,
        }
    }

    pub fn cell_of(&self, p: V2) -> Option<usize> {
        let x = ((p.x + self.half) / FOG_CELL).floor();
        let z = ((p.y + self.half) / FOG_CELL).floor();
        if x < 0.0 || z < 0.0 || x >= self.n as f32 || z >= self.n as f32 {
            return None;
        }
        Some(z as usize * self.n + x as usize)
    }

    /// Whether a point's ground has ever been seen.
    pub fn explored(&self, p: V2) -> bool {
        self.off || self.cell_of(p).is_some_and(|c| self.state[c] != UNEXPLORED)
    }

    /// Whether a point is in sight now.
    pub fn visible(&self, p: V2) -> bool {
        self.off || self.cell_of(p).is_some_and(|c| self.state[c] == VISIBLE)
    }

    /// Marks every cell whose center lies within `r` of `p` visible.
    fn stamp(&mut self, p: V2, r: f32) {
        let n = self.n as i32;
        let lo_x = (((p.x - r + self.half) / FOG_CELL).floor() as i32).max(0);
        let hi_x = (((p.x + r + self.half) / FOG_CELL).floor() as i32).min(n - 1);
        let lo_z = (((p.y - r + self.half) / FOG_CELL).floor() as i32).max(0);
        let hi_z = (((p.y + r + self.half) / FOG_CELL).floor() as i32).min(n - 1);
        let r2 = r * r;
        for z in lo_z..=hi_z {
            let cz = (z as f32 + 0.5) * FOG_CELL - self.half;
            for x in lo_x..=hi_x {
                let cx = (x as f32 + 0.5) * FOG_CELL - self.half;
                let d = V2::new(cx, cz) - p;
                if d.len2() <= r2 {
                    self.state[z as usize * self.n + x as usize] = VISIBLE;
                }
            }
        }
    }
}

/// How far a Colony unit sees, meters.
pub fn unit_sight(kind: UnitKind) -> f32 {
    match kind {
        UnitKind::Scout => 45.0,
        UnitKind::HeavyWalker => 36.0,
        UnitKind::Walker => 30.0,
        UnitKind::AntiSwarm => 26.0,
        _ => 16.0,
    }
}

/// How far a structure sees, meters: guns as far as they shoot (with range
/// upgrades and research), others by kind.
pub fn structure_sight(kind: StructKind, range_mod: f32) -> f32 {
    if let Some(w) = kind.weapon() {
        return w.stats().range * range_mod + 4.0;
    }
    match kind {
        StructKind::Core => 70.0,
        StructKind::Depot => 32.0,
        StructKind::Wall | StructKind::Trench => 18.0,
        StructKind::MineField | StructKind::LaserField | StructKind::ArcField => 12.0,
        StructKind::Conveyor => 8.0,
        _ => 20.0,
    }
}

impl World {
    /// Rebuilds visibility every `FOG_EVERY` ticks; burns flares down.
    pub(crate) fn fog_step(&mut self) {
        for f in &mut self.fog.flares {
            f.1 -= TICK_DT;
        }
        self.fog.flares.retain(|f| f.1 > 0.0);
        self.fog.off = self.landed.is_none() || self.debug;
        if !self.tick.is_multiple_of(FOG_EVERY) {
            return;
        }
        let fog = &mut self.fog;
        for s in &mut fog.state {
            if *s == VISIBLE {
                *s = EXPLORED;
            }
        }
        let u = &self.units;
        for i in 0..u.len() {
            if u.side[i] == PLAYER {
                fog.stamp(u.pos[i], unit_sight(u.kind[i]));
            }
        }
        for s in self.structures.iter().flatten() {
            if s.side != PLAYER {
                continue;
            }
            if s.kind.is_line() || s.kind == StructKind::Conveyor {
                // Along the line, every 8 m.
                let len = s.a.dist(s.b);
                let steps = (len / 8.0).ceil().max(1.0) as usize;
                let r = structure_sight(s.kind, 1.0);
                for k in 0..=steps {
                    fog.stamp(s.a.lerp(s.b, k as f32 / steps as f32), r);
                }
            } else {
                fog.stamp(s.pos, structure_sight(s.kind, s.mods.range));
            }
        }
        let flares = fog.flares.clone();
        for (p, _) in flares {
            fog.stamp(p, FLARE_RADIUS);
        }
        self.find_miners();
    }

    /// A scout throws a flare at a point within its reach.
    pub fn flare(&mut self, id: UnitId, at: V2) {
        let Some(i) = self.units.index_of(id) else {
            return;
        };
        if self.units.side[i] != PLAYER
            || self.units.kind[i] != UnitKind::Scout
            || self.units.flare_cd[i] > 0.0
        {
            return;
        }
        if self.units.pos[i].dist(at) > FLARE_REACH {
            return;
        }
        self.units.flare_cd[i] = FLARE_COOLDOWN;
        self.fog.flares.push((at, FLARE_SECS));
        self.fog.stamp(at, FLARE_RADIUS);
        let y = self.terrain.height_at(at);
        self.queued_events.push(crate::world::Event::Flare {
            at: [at.x, y, at.y],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::tick::step;

    fn landed() -> World {
        let mut w = World::flat(11);
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        for _ in 0..FOG_EVERY {
            step(&mut w);
        }
        w
    }

    #[test]
    fn the_colony_sees_around_itself_and_remembers_what_it_saw() {
        let mut w = landed();
        assert!(!w.fog.off);
        let core = w.core_pos;
        assert!(w.fog.visible(core));
        let far = core + V2::new(200.0, 0.0);
        assert!(!w.fog.visible(far));
        let c = w.fog.cell_of(far).unwrap();
        assert_eq!(w.fog.state[c], UNEXPLORED);
        // A scout walks out there, then is removed: the area stays explored.
        let id = w.units.spawn(UnitKind::Scout, far, 0.0);
        for _ in 0..FOG_EVERY {
            step(&mut w);
        }
        assert!(w.fog.visible(far));
        let i = w.units.index_of(id).unwrap();
        w.units.remove_at(i);
        for _ in 0..FOG_EVERY {
            step(&mut w);
        }
        assert_eq!(w.fog.state[c], EXPLORED);
    }

    #[test]
    fn a_flare_reveals_a_spot_for_a_while() {
        let mut w = landed();
        let core = w.core_pos;
        let scout = w
            .units
            .spawn(UnitKind::Scout, core + V2::new(60.0, 0.0), 0.0);
        let at = core + V2::new(120.0, 0.0);
        // Out of reach: refused.
        w.apply(&Command::Flare {
            unit: scout,
            at: core + V2::new(200.0, 0.0),
        });
        assert!(w.fog.flares.is_empty());
        w.apply(&Command::Flare { unit: scout, at });
        assert_eq!(w.fog.flares.len(), 1);
        assert!(w.fog.visible(at));
        // Cooling down: refused.
        w.apply(&Command::Flare { unit: scout, at });
        assert_eq!(w.fog.flares.len(), 1);
        for _ in 0..(10.0 * crate::TICK_HZ as f32) as usize {
            step(&mut w);
        }
        assert!(w.fog.visible(at));
        for _ in 0..(6.0 * crate::TICK_HZ as f32) as usize {
            step(&mut w);
        }
        assert!(!w.fog.visible(at));
    }

    #[test]
    fn hidden_drones_are_left_out_of_the_render_buffers() {
        let mut w = landed();
        let core = w.core_pos;
        w.units
            .spawn(UnitKind::Drone, core + V2::new(10.0, 10.0), 0.0);
        w.units
            .spawn(UnitKind::Drone, core + V2::new(220.0, 0.0), 0.0);
        let snap = crate::snapshot::Snapshot::build(&w, Default::default(), 1);
        let drones = snap
            .batches
            .iter()
            .find(|b| b.kind == Some(UnitKind::Drone))
            .unwrap();
        assert_eq!(drones.count, 1);
        assert_eq!(snap.fog.len(), w.fog.n * w.fog.n);
    }
}
