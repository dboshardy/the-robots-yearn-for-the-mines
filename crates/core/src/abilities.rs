//! Abilities: one per unit kind or gun kind, each with a cooldown.
//!
//! - Walker, Overdrive: double fire rate for 6 s.
//! - Scout, Sprint: double speed for 5 s.
//! - Builder bot, Emergency repair: heals built structures within 12 m by
//!   30% of their health at once.
//! - Mortar, Barrage: 8 shells on a point over 3 s.
//!
//! The scout's Flare needs fog of war (milestone 5); the arc projector and
//! lancer tower abilities come with those towers (milestone 6).

use crate::kinds::UnitKind;
use crate::math::{hash_unit, V2};
use crate::miners::PLAYER;
use crate::structures::StructKind;
#[cfg(test)]
use crate::units::Order;
use crate::units::UnitId;
use crate::weapons::{Projectile, WeaponKind};
use crate::world::{Event, World};
use crate::TICK_DT;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Ability {
    Overdrive = 0,
    Sprint = 1,
    EmergencyRepair = 2,
    Barrage = 3,
}

impl Ability {
    pub fn name(self) -> &'static str {
        match self {
            Ability::Overdrive => "Overdrive",
            Ability::Sprint => "Sprint",
            Ability::EmergencyRepair => "Emergency repair",
            Ability::Barrage => "Barrage",
        }
    }

    /// Seconds before it can be used again.
    pub fn cooldown(self) -> f32 {
        match self {
            Ability::Overdrive => 40.0,
            Ability::Sprint => 25.0,
            Ability::EmergencyRepair => 45.0,
            Ability::Barrage => 60.0,
        }
    }

    /// Seconds the effect lasts (0: instant).
    pub fn duration(self) -> f32 {
        match self {
            Ability::Overdrive => OVERDRIVE_SECS,
            Ability::Sprint => SPRINT_SECS,
            Ability::EmergencyRepair => 0.0,
            Ability::Barrage => BARRAGE_SECS,
        }
    }

    pub fn of_unit(kind: UnitKind) -> Option<Ability> {
        match kind {
            UnitKind::Walker => Some(Ability::Overdrive),
            UnitKind::Scout => Some(Ability::Sprint),
            UnitKind::Bot => Some(Ability::EmergencyRepair),
            _ => None,
        }
    }

    pub fn of_structure(kind: StructKind) -> Option<Ability> {
        match kind {
            StructKind::Mortar => Some(Ability::Barrage),
            _ => None,
        }
    }
}

pub const OVERDRIVE_SECS: f32 = 6.0;
pub const OVERDRIVE_RATE: f32 = 2.0;
pub const SPRINT_SECS: f32 = 5.0;
pub const SPRINT_SPEED: f32 = 2.0;
pub const REPAIR_RADIUS: f32 = 12.0;
/// Share of a structure's full health that Emergency repair restores.
pub const REPAIR_SHARE: f32 = 0.3;
pub const BARRAGE_SHELLS: u8 = 8;
pub const BARRAGE_SECS: f32 = 3.0;
/// Shells land within this many meters of the point.
pub const BARRAGE_SCATTER: f32 = 5.0;

/// A barrage in progress at a mortar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barrage {
    pub at: V2,
    pub left: u8,
    /// Seconds until the next shell.
    pub next: f32,
}

/// Fire-rate factor for a unit's weapon right now.
pub fn unit_rate(w: &World, i: usize) -> f32 {
    if w.units.boost[i] > 0.0 && w.units.kind[i] == UnitKind::Walker {
        OVERDRIVE_RATE
    } else {
        1.0
    }
}

/// Speed factor for a unit right now.
pub fn unit_speed(w: &World, i: usize) -> f32 {
    if w.units.boost[i] > 0.0 && w.units.kind[i] == UnitKind::Scout {
        SPRINT_SPEED
    } else {
        1.0
    }
}

impl World {
    /// Each listed unit that has an ability and is off cooldown uses it.
    pub fn use_ability(&mut self, ids: &[UnitId]) {
        for &id in ids {
            let Some(i) = self.units.index_of(id) else {
                continue;
            };
            let Some(a) = Ability::of_unit(self.units.kind[i]) else {
                continue;
            };
            if self.units.side[i] != PLAYER {
                continue;
            }
            if self.units.ability_cd[i] > 0.0 {
                continue;
            }
            self.units.ability_cd[i] = a.cooldown();
            self.units.boost[i] = a.duration();
            let at = self.units.pos[i];
            if a == Ability::EmergencyRepair {
                self.emergency_repair(at);
            }
            let y = self.terrain.height_at(at);
            // Commands apply before the tick clears its events.
            self.queued_events.push(Event::Ability {
                ability: a,
                at: [at.x, y, at.y],
            });
        }
    }

    fn emergency_repair(&mut self, at: V2) {
        for s in self.structures.iter_mut().flatten() {
            if s.side != PLAYER || !s.eco.built {
                continue;
            }
            let d = if s.kind.is_line() || s.kind == StructKind::Conveyor {
                let ab = s.b - s.a;
                let t = ((at - s.a).dot(ab) / ab.len2().max(1e-6)).clamp(0.0, 1.0);
                at.dist(s.a + ab * t)
            } else {
                at.dist(s.pos)
            };
            if d <= REPAIR_RADIUS {
                let max = s.max_hp();
                s.hp = (s.hp + max * REPAIR_SHARE).min(max);
            }
        }
    }

    /// Starts a mortar barrage on a point within the mortar's range.
    pub fn order_barrage(&mut self, id: u32, at: V2) {
        let infinite = self.infinite_ammo;
        let Some(Some(s)) = self.structures.get_mut(id as usize) else {
            return;
        };
        if Ability::of_structure(s.kind).is_none() || !s.eco.built || s.ability_cd > 0.0 {
            return;
        }
        // Needs at least one shell in the magazine.
        if !infinite && s.eco.mag < crate::economy::ammo_per_shot(WeaponKind::Mortar) {
            return;
        }
        let ws = WeaponKind::Mortar.stats();
        let d = s.pos.dist(at);
        if d < ws.min_range || d > ws.range * s.mods.range {
            return;
        }
        s.ability_cd = Ability::Barrage.cooldown();
        s.barrage = Some(Barrage {
            at,
            left: BARRAGE_SHELLS,
            next: 0.0,
        });
    }

    /// Ability timers and barrages. Serial, once per tick, before combat.
    pub(crate) fn abilities_step(&mut self) {
        let u = &mut self.units;
        for i in 0..u.len() {
            u.ability_cd[i] = (u.ability_cd[i] - TICK_DT).max(0.0);
            u.boost[i] = (u.boost[i] - TICK_DT).max(0.0);
            u.flare_cd[i] = (u.flare_cd[i] - TICK_DT).max(0.0);
        }
        let interval = BARRAGE_SECS / BARRAGE_SHELLS as f32;
        let mut shells = Vec::new();
        for s in self.structures.iter_mut().flatten() {
            s.ability_cd = (s.ability_cd - TICK_DT).max(0.0);
            let Some(mut b) = s.barrage else {
                continue;
            };
            b.next -= TICK_DT;
            if b.next > 0.0 {
                s.barrage = Some(b);
                continue;
            }
            let per = crate::economy::ammo_per_shot(WeaponKind::Mortar);
            if !self.infinite_ammo {
                if s.eco.mag < per {
                    // Out of shells: the barrage ends.
                    s.barrage = None;
                    continue;
                }
                s.eco.mag -= per;
                if s.side == PLAYER {
                    self.prod.add(crate::economy::P_AMMO_USED, per);
                }
            }
            let k = (BARRAGE_SHELLS - b.left) as u64;
            let key = ((s.id as u64) << 8) | k;
            let r = BARRAGE_SCATTER * hash_unit(self.seed, self.tick, key).sqrt();
            let ang = std::f32::consts::TAU * hash_unit(self.seed, self.tick, key ^ 0x5bd1);
            let to = b.at + V2::from_angle(ang) * r;
            s.aim = (b.at - s.pos).angle();
            let base = self.terrain.height_at(s.pos) + s.base_height();
            shells.push((
                s.side,
                s.barrel().tip(s.pos, base, s.aim),
                to,
                s.mods.damage,
            ));
            b.left -= 1;
            b.next += interval;
            s.barrage = (b.left > 0).then_some(b);
        }
        for (side, tip, to, dmg) in shells {
            let ws = WeaponKind::Mortar.stats();
            let to_y = self.terrain.height_at(to) + 0.5;
            self.events.push(Event::Shot {
                weapon: WeaponKind::Mortar,
                from: tip,
                to: [to.x, to_y, to.y],
                ammo: crate::weapons::Ammo::Standard,
            });
            self.projectiles.push(Projectile {
                weapon: WeaponKind::Mortar,
                from: V2::new(tip[0], tip[2]),
                from_y: tip[1],
                to,
                target: 0,
                structure: 0,
                side,
                t: 0.0,
                flight: ws.flight,
                damage: ws.damage * dmg,
                ammo: crate::weapons::Ammo::Standard,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::Team;
    use crate::tick::step;

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * crate::TICK_HZ as f32) as usize {
            step(w);
        }
    }

    fn landed() -> World {
        let mut w = World::flat(11);
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        w
    }

    fn spawn(w: &mut World, kind: UnitKind, at: V2) -> UnitId {
        w.units.spawn(kind, at, 0.0)
    }

    #[test]
    fn forest_slows_units_and_building_clears_it() {
        let mut w = landed();
        // Forest north of z = -38 (north is -z).
        let forest: Vec<bool> = (0..w.terrain.n * w.terrain.n)
            .map(|c| w.terrain.cell_center(c).y < -38.0)
            .collect();
        w.trees = std::sync::Arc::new(forest);
        let a = spawn(&mut w, UnitKind::Scout, V2::new(-30.0, -30.0));
        let b = spawn(&mut w, UnitKind::Scout, V2::new(-30.0, -50.0));
        for id in [a, b] {
            let p = w.units.pos[w.units.index_of(id).unwrap()];
            w.apply(&Command::Order {
                units: vec![id],
                order: Order::Move(p + V2::new(-200.0, 0.0)),
                queue: false,
            });
        }
        let start_a = w.units.pos[w.units.index_of(a).unwrap()];
        let start_b = w.units.pos[w.units.index_of(b).unwrap()];
        run(&mut w, 3.0);
        let da = start_a.dist(w.units.pos[w.units.index_of(a).unwrap()]);
        let db = start_b.dist(w.units.pos[w.units.index_of(b).unwrap()]);
        let k = crate::tick::FOREST_SLOW;
        assert!((db / da - k).abs() < 0.08, "forest {db} vs open {da}");
        // A wall in the forest clears the trees under it.
        let wall = w
            .place(
                crate::structures::StructKind::Wall,
                V2::new(20.0, -60.0),
                V2::new(40.0, -60.0),
                0.0,
            )
            .unwrap();
        let cells = w.structure(wall).unwrap().cells.clone();
        assert!(cells.iter().all(|&c| !w.trees[c]));
        let c = w.terrain.cell_of(V2::new(20.0, -70.0)).unwrap();
        assert!(w.trees[c], "trees beside the wall stay");
    }

    #[test]
    fn sprint_doubles_a_scouts_speed_then_cools_down() {
        let mut w = landed();
        let a = spawn(&mut w, UnitKind::Scout, V2::new(-30.0, -30.0));
        let b = spawn(&mut w, UnitKind::Scout, V2::new(-30.0, -40.0));
        w.apply(&Command::Ability(vec![a]));
        let ia = w.units.index_of(a).unwrap();
        assert_eq!(w.units.ability_cd[ia], Ability::Sprint.cooldown());
        let goal = |w: &World, id: UnitId| {
            let p = w.units.pos[w.units.index_of(id).unwrap()];
            Order::Move(p + V2::new(-200.0, 0.0))
        };
        for id in [a, b] {
            let order = goal(&w, id);
            w.apply(&Command::Order {
                units: vec![id],
                order,
                queue: false,
            });
        }
        let start_a = w.units.pos[w.units.index_of(a).unwrap()];
        let start_b = w.units.pos[w.units.index_of(b).unwrap()];
        run(&mut w, 3.0);
        let da = start_a.dist(w.units.pos[w.units.index_of(a).unwrap()]);
        let db = start_b.dist(w.units.pos[w.units.index_of(b).unwrap()]);
        assert!(da > db * 1.6, "sprinting {da} vs walking {db}");
        // Used again while cooling down: nothing happens.
        run(&mut w, 3.0);
        let ia = w.units.index_of(a).unwrap();
        assert_eq!(w.units.boost[ia], 0.0);
        let cd = w.units.ability_cd[ia];
        w.apply(&Command::Ability(vec![a]));
        assert_eq!(w.units.boost[w.units.index_of(a).unwrap()], 0.0);
        assert!(cd > 0.0);
    }

    #[test]
    fn overdrive_doubles_a_walkers_fire_rate() {
        let shots = |overdrive: bool| {
            let mut w = landed();
            w.apply(&Command::Debug(true));
            let id = spawn(&mut w, UnitKind::Walker, V2::new(-40.0, -40.0));
            w.apply(&Command::HoldHere {
                units: vec![id],
                leash: 0.0,
            });
            // A drone too tough to die, in range.
            let d = spawn(&mut w, UnitKind::Drone, V2::new(-40.0, -55.0));
            if overdrive {
                w.apply(&Command::Ability(vec![id]));
            }
            let mut n = 0;
            for _ in 0..(5.0 * crate::TICK_HZ as f32) as usize {
                if let Some(j) = w.units.index_of(d) {
                    w.units.hp[j] = 1e9;
                    w.units.pos[j] = V2::new(-40.0, -55.0);
                }
                step(&mut w);
                n += w
                    .events
                    .iter()
                    .filter(|e| {
                        matches!(e, Event::Shot { weapon, .. } if *weapon == WeaponKind::WalkerGun)
                    })
                    .count();
                w.events.clear();
            }
            n
        };
        let plain = shots(false);
        let fast = shots(true);
        assert!(plain > 0);
        assert!(fast as f32 >= plain as f32 * 1.8, "{fast} vs {plain}");
    }

    #[test]
    fn emergency_repair_heals_structures_near_the_bot() {
        let mut w = landed();
        let near: Vec<u32> = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind.weapon().is_some())
            .map(|s| s.id)
            .collect();
        let gun = near[0];
        let pos = w.structure(gun).unwrap().pos;
        let max = w.structure(gun).unwrap().max_hp();
        w.structures[gun as usize].as_mut().unwrap().hp = max * 0.2;
        let bot = spawn(&mut w, UnitKind::Bot, pos + V2::new(4.0, 0.0));
        w.apply(&Command::Ability(vec![bot]));
        let hp = w.structure(gun).unwrap().hp;
        assert!((hp - max * 0.5).abs() < 1e-3, "{hp}");
        step(&mut w);
        assert!(w.events.iter().any(|e| matches!(
            e,
            Event::Ability {
                ability: Ability::EmergencyRepair,
                ..
            }
        )));
        // Units without an ability do nothing.
        let crew = w
            .units
            .id
            .iter()
            .zip(&w.units.kind)
            .find(|(_, k)| **k == UnitKind::Crew)
            .map(|(id, _)| *id)
            .unwrap();
        w.apply(&Command::Ability(vec![crew]));
        let i = w.units.index_of(crew).unwrap();
        assert_eq!(w.units.ability_cd[i], 0.0);
        assert_eq!(w.units.team[i], Team::Colony);
    }

    #[test]
    fn a_barrage_drops_eight_shells_around_the_point() {
        let mut w = landed();
        w.apply(&Command::Debug(true));
        let core = w.core_pos;
        let m = w
            .place(
                StructKind::Mortar,
                core + V2::new(-25.0, 20.0),
                V2::ZERO,
                0.0,
            )
            .unwrap();
        run(&mut w, 1.0);
        assert!(w.structure(m).unwrap().eco.built);
        // An empty magazine: refused.
        w.structures[m as usize].as_mut().unwrap().eco.mag = 0.0;
        w.apply(&Command::Barrage {
            id: m,
            at: core + V2::new(-25.0, -20.0),
        });
        assert!(w.structure(m).unwrap().barrage.is_none());
        assert_eq!(w.structure(m).unwrap().ability_cd, 0.0);
        w.structures[m as usize].as_mut().unwrap().eco.mag = 100.0;
        w.apply(&Command::FireOrder {
            id: m,
            order: crate::structures::FireOrder::Hold,
        });
        w.events.clear();
        // Out of range: refused.
        w.apply(&Command::Barrage {
            id: m,
            at: core + V2::new(0.0, -500.0),
        });
        assert!(w.structure(m).unwrap().barrage.is_none());
        let at = core + V2::new(-25.0, -20.0);
        w.apply(&Command::Barrage { id: m, at });
        assert!(w.structure(m).unwrap().barrage.is_some());
        let mut shells = Vec::new();
        for _ in 0..(4.0 * crate::TICK_HZ as f32) as usize {
            step(&mut w);
            for e in w.events.drain(..) {
                if let Event::Shot {
                    weapon: WeaponKind::Mortar,
                    to,
                    ..
                } = e
                {
                    shells.push(V2::new(to[0], to[2]));
                }
            }
        }
        assert_eq!(shells.len(), BARRAGE_SHELLS as usize);
        for p in &shells {
            assert!(p.dist(at) <= BARRAGE_SCATTER + 1e-3);
        }
        let s = w.structure(m).unwrap();
        assert!(s.barrage.is_none());
        assert!(s.ability_cd > 50.0);
        // On cooldown: refused.
        w.apply(&Command::Barrage { id: m, at });
        assert!(w.structure(m).unwrap().barrage.is_none());
    }
}
