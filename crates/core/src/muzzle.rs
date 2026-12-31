//! Where each model's barrel ends, so shot effects start at the barrel.
//! The numbers follow the models in `game/scripts/models.gd`: change them
//! together. They only place effects; hits and flight times do not use them.

use crate::kinds::UnitKind;
use crate::math::V2;
use crate::structures::StructKind;

/// End of a barrel, meters from the model's origin on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Barrel {
    /// Ahead, the way the model faces.
    pub forward: f32,
    /// To the model's right.
    pub side: f32,
    pub up: f32,
}

const fn barrel(forward: f32, side: f32, up: f32) -> Barrel {
    Barrel { forward, side, up }
}

/// Effects aim at least this far past the end of the barrel, so a round at a
/// target right under the gun does not fly backward.
const CLEAR: f32 = 0.5;

impl Barrel {
    /// Barrel end (x, height, z) of a model at `at`, standing at height
    /// `base` and facing `facing`.
    pub fn tip(self, at: V2, base: f32, facing: f32) -> [f32; 3] {
        let f = V2::from_angle(facing);
        let p = at + f * self.forward + V2::new(-f.y, f.x) * self.side;
        [p.x, base + self.up, p.y]
    }

    /// Where the effect of a shot at `to` ends: `to`, or just past the
    /// barrel when the target is closer than the barrel is long.
    pub fn effect_end(self, at: V2, facing: f32, to: V2) -> V2 {
        let f = V2::from_angle(facing);
        let ahead = (to - at).dot(f);
        let min = self.forward + CLEAR;
        if ahead > 0.0 && ahead < min {
            to + f * (min - ahead)
        } else {
            to
        }
    }
}

impl StructKind {
    /// Barrel end of a gun. `double` is the double-barreled autocannon
    /// (speed level 1 and up); its left barrel mirrors this one.
    pub fn barrel(self, double: bool) -> Barrel {
        match self {
            StructKind::MachineGun => barrel(2.45, 0.0, 1.2),
            StructKind::Autocannon if double => barrel(3.2, 0.45, 1.5),
            StructKind::Autocannon => barrel(3.2, 0.0, 1.5),
            StructKind::Mortar => barrel(0.96, 0.0, 2.38),
            StructKind::Lancer => barrel(3.27, 0.0, 1.3),
            StructKind::Gatling => barrel(2.35, 0.0, 1.25),
            StructKind::Flamethrower => barrel(2.28, 0.0, 1.1),
            // The crystal ball on top of the coil.
            StructKind::ArcProjector => barrel(0.45, 0.0, 3.2),
            StructKind::HeavyCannon => barrel(5.0, 0.0, 1.8),
            _ => barrel(0.0, 0.0, 1.2),
        }
    }
}

impl UnitKind {
    /// Barrel end of a unit's gun (a Warrior's mouth).
    pub fn barrel(self) -> Barrel {
        match self {
            UnitKind::Walker => barrel(2.0, 1.25, 2.3),
            UnitKind::AntiSwarm => barrel(1.26, 0.0, 1.35),
            UnitKind::HeavyWalker => barrel(4.15, 0.0, 3.9),
            // The crew model holds no rifle: chest height, in front.
            UnitKind::Crew => barrel(0.35, 0.0, 1.15),
            UnitKind::Warrior => barrel(1.6, 0.0, 1.85),
            UnitKind::Strider => barrel(1.84, 0.0, 3.8),
            UnitKind::Colossus => barrel(2.54, 0.0, 5.2),
            _ => barrel(0.0, 0.0, 1.2),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::Team;
    use crate::terrain::Terrain;
    use crate::tick::step;
    use crate::weapons::WeaponKind;
    use crate::world::{Event, World};

    /// The first shot of `weapon` within `ticks`.
    fn shot(w: &mut World, weapon: WeaponKind, ticks: usize) -> [f32; 3] {
        for _ in 0..ticks {
            step(w);
            for e in &w.events {
                match e {
                    Event::Shot {
                        weapon: x, from, ..
                    } if *x == weapon => return *from,
                    _ => {}
                }
            }
        }
        panic!("{weapon:?} never fired");
    }

    fn close(a: [f32; 3], b: [f32; 3]) {
        for k in 0..3 {
            assert!((a[k] - b[k]).abs() < 1e-3, "{a:?} is not {b:?}");
        }
    }

    /// Flat ground `h` meters up.
    fn plateau(h: f32) -> World {
        let mut t = Terrain::flat(crate::world::MAP_HALF);
        t.ground.iter_mut().for_each(|g| *g = h);
        World::with_terrain(1, t)
    }

    #[test]
    fn guns_fire_from_the_barrel_on_the_ground_and_on_walls() {
        for (kind, weapon) in StructKind::ALL
            .iter()
            .filter_map(|k| k.weapon().map(|w| (*k, w)))
        {
            for on_wall in [false, true] {
                let mut w = plateau(5.0);
                w.power.metered = false;
                w.infinite_ammo = true;
                let id = w
                    .place_built(kind, V2::new(20.0, 0.0), V2::new(20.0, 0.0), 0.0)
                    .unwrap();
                w.structures[id as usize].as_mut().unwrap().on_wall = on_wall;
                let at = w.structure(id).unwrap().pos;
                let barrel = w.structure(id).unwrap().barrel();
                let d = weapon.stats().min_range + 6.0;
                w.apply(&Command::Spawn {
                    kind: UnitKind::Drone,
                    center: at + V2::new(d, 1.0),
                    count: 1,
                    spread: 0.0,
                });
                let from = shot(&mut w, weapon, 60);
                let base = 5.0
                    + if on_wall {
                        crate::structures::WALL_HEIGHT
                    } else {
                        0.0
                    };
                close(from, barrel.tip(at, base, w.structure(id).unwrap().aim));
            }
        }
    }

    #[test]
    fn double_autocannons_alternate_barrels() {
        let mut w = plateau(0.0);
        w.infinite_ammo = true;
        let at = V2::new(20.0, 0.0);
        let id = w.place_built(StructKind::Autocannon, at, at, 0.0).unwrap();
        let s = w.structures[id as usize].as_mut().unwrap();
        s.speed_level = 1;
        let right = s.barrel().side;
        s.left_barrel = true;
        assert!(right > 0.0);
        assert_eq!(s.barrel().side, -right);
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(40.0, 0.0),
            count: 1,
            spread: 0.0,
        });
        shot(&mut w, WeaponKind::Autocannon, 60);
        assert!(!w.structure(id).unwrap().left_barrel);
    }

    #[test]
    fn units_fire_from_the_barrel_at_the_height_of_the_ground() {
        for (kind, weapon) in [
            (UnitKind::Walker, WeaponKind::WalkerGun),
            (UnitKind::Crew, WeaponKind::Rifle),
            (UnitKind::AntiSwarm, WeaponKind::Scatter),
            (UnitKind::HeavyWalker, WeaponKind::Lance),
        ] {
            let mut w = plateau(-4.0);
            w.infinite_ammo = true;
            w.apply(&Command::Spawn {
                kind,
                center: V2::ZERO,
                count: 1,
                spread: 0.0,
            });
            w.apply(&Command::Spawn {
                kind: UnitKind::Drone,
                center: V2::new(8.0, 0.0),
                count: 1,
                spread: 0.0,
            });
            let from = shot(&mut w, weapon, 60);
            assert!((from[1] - (kind.barrel().up - 4.0)).abs() < 1e-3);
        }
    }

    #[test]
    fn standing_units_turn_to_what_they_shoot() {
        let mut w = plateau(0.0);
        w.infinite_ammo = true;
        w.apply(&Command::Spawn {
            kind: UnitKind::Walker,
            center: V2::ZERO,
            count: 1,
            spread: 0.0,
        });
        w.units.heading[0] = std::f32::consts::PI;
        w.apply(&Command::Spawn {
            kind: UnitKind::Nest,
            center: V2::new(14.0, 0.0),
            count: 1,
            spread: 0.0,
        });
        for _ in 0..60 {
            step(&mut w);
        }
        let i = (0..w.units.len())
            .find(|&i| w.units.team[i] == Team::Colony)
            .unwrap();
        let j = 1 - i;
        let want = (w.units.pos[j] - w.units.pos[i]).angle();
        assert!(crate::math::angle_diff(w.units.heading[i], want).abs() < 0.1);
    }

    #[test]
    fn effects_never_fly_back_into_the_gun() {
        let b = StructKind::HeavyCannon.barrel(false);
        let at = V2::new(3.0, 3.0);
        let end = b.effect_end(at, 0.0, V2::new(5.0, 3.2));
        assert!(end.x > b.tip(at, 0.0, 0.0)[0]);
        let far = V2::new(30.0, 3.2);
        assert_eq!(b.effect_end(at, 0.0, far), far);
    }
}
