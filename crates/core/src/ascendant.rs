//! The Ascendant: few large shielded walkers (striders and colossi) that
//! stop to fire from range at Colony units and structures.
//!
//! Shields soak hits first and regenerate after `SHIELD_WAIT_S` without a
//! hit; armor takes a flat amount off each hit to the hull (see
//! `Units::hurt`). Light rounds (machine guns, rifles, scatter guns) barely
//! touch either; heavy rounds and energy weapons break them.

use crate::kinds::Team;
use crate::math::V2;
use crate::structures::StructKind;
use crate::weapons::Projectile;
use crate::world::{Event, World};
use crate::TICK_DT;

impl World {
    /// Ascendant units fire at the nearest Colony unit in range, else the
    /// nearest structure (not conveyors or ground works). While they have a
    /// target they stand still (see the steering in `tick`). Serial; runs
    /// after the grid is built, before steering.
    pub(crate) fn ascendant_fire(&mut self) {
        let mut shots = Vec::new();
        {
            let u = &mut self.units;
            for i in 0..u.len() {
                if !u.kind[i].is_ascendant() {
                    continue;
                }
                u.cooldown[i] = (u.cooldown[i] - TICK_DT).max(0.0);
            }
        }
        {
            let u = &self.units;
            for i in 0..u.len() {
                let k = u.kind[i];
                if !k.is_ascendant() {
                    continue;
                }
                let Some(weapon) = k.weapon() else { continue };
                let ws = weapon.stats();
                let p = u.pos[i];
                let unit = self.grid.nearest(p, ws.range, &u.pos, |j| {
                    j < u.len() && u.team[j] == Team::Colony
                });
                let target = if let Some(j) = unit {
                    Some((u.pos[j], u.id[j].to_bits(), 0))
                } else {
                    let mut best: Option<(f32, u32, V2)> = None;
                    for s in self.structures.iter().flatten() {
                        if s.kind == StructKind::Conveyor || s.kind.on_ground() {
                            continue;
                        }
                        let (d, t) = crate::math::point_segment(p, s.a, s.b);
                        let reach = s.kind.footprint() as f32 * self.terrain.cell * 0.5;
                        let d = (d - reach).max(0.0);
                        if d <= ws.range && best.is_none_or(|b| d < b.0) {
                            best = Some((d, s.id, s.a.lerp(s.b, t)));
                        }
                    }
                    best.map(|(_, id, at)| (at, 0, id + 1))
                };
                shots.push((i, weapon, target));
            }
        }
        for (i, weapon, target) in shots {
            let Some((to, unit, structure)) = target else {
                self.units.target[i] = 0;
                continue;
            };
            // Any nonzero value: the unit has something in range.
            self.units.target[i] = if unit != 0 { unit } else { u64::MAX };
            let from = self.units.pos[i];
            self.units.heading[i] = (to - from).angle();
            if self.units.cooldown[i] > 0.0 {
                continue;
            }
            let ws = weapon.stats();
            self.units.cooldown[i] = 1.0 / ws.rate.max(0.01);
            let barrel = self.units.kind[i].barrel();
            let facing = self.units.heading[i];
            let tip = barrel.tip(from, self.terrain.height_at(from), facing);
            let end = barrel.effect_end(from, facing, to);
            let to_y = self.terrain.height_at(to) + 0.8;
            if self.noticed(crate::miners::ALIENS, from) || self.noticed(crate::miners::ALIENS, to)
            {
                self.events.push(Event::Shot {
                    weapon,
                    from: tip,
                    to: [end.x, to_y, end.y],
                    ammo: crate::weapons::Ammo::Standard,
                });
            }
            self.projectiles.push(Projectile {
                weapon,
                from,
                from_y: tip[1],
                to,
                target: if ws.splash > 0.0 { 0 } else { unit },
                structure,
                side: crate::miners::ALIENS,
                t: 0.0,
                flight: (from.dist(to) / ws.speed.max(1.0)).max(TICK_DT * 0.5),
                damage: ws.damage,
                ammo: crate::weapons::Ammo::Standard,
            });
        }
    }

    /// Shields regenerate after their wait; hits and drops this tick become
    /// `Event::Shield`.
    pub(crate) fn shields_step(&mut self) {
        let u = &mut self.units;
        let mut events = Vec::new();
        for i in 0..u.len() {
            let st = u.kind[i].stats();
            if st.shield <= 0.0 {
                continue;
            }
            if u.shield_flash[i] != 0 {
                let p = u.pos[i];
                events.push(Event::Shield {
                    at: [p.x, self.terrain.height_at(p) + st.radius, p.y],
                    radius: st.radius,
                    frac: u.shield[i] / st.shield,
                    down: u.shield_flash[i] == 2,
                });
                u.shield_flash[i] = 0;
            }
            if u.shield_wait[i] > 0.0 {
                u.shield_wait[i] -= TICK_DT;
            } else if u.shield[i] < st.shield {
                u.shield[i] = (u.shield[i] + st.shield_regen * TICK_DT).min(st.shield);
            }
        }
        self.events.extend(events);
    }
}

#[cfg(test)]
mod tests {
    use crate::kinds::UnitKind;
    use crate::math::V2;
    use crate::units::{SHIELD_ENERGY, SHIELD_LIGHT};
    use crate::weapons::WeaponKind;
    use crate::world::World;

    fn strider(w: &mut World) -> usize {
        w.spawn_group(UnitKind::Strider, V2::new(0.0, 0.0), 1, 0.0);
        w.units.len() - 1
    }

    #[test]
    fn light_rounds_barely_touch_a_shield() {
        let mut w = World::flat(1);
        let i = strider(&mut w);
        let full = UnitKind::Strider.stats().shield;
        w.units.hurt(i, 10.0, WeaponKind::MachineGun);
        assert!((w.units.shield[i] - (full - 10.0 * SHIELD_LIGHT)).abs() < 1e-3);
        assert_eq!(w.units.hp[i], UnitKind::Strider.stats().max_hp);
        w.units.hurt(i, 10.0, WeaponKind::Lancer);
        let after_light = full - 10.0 * SHIELD_LIGHT;
        assert!((w.units.shield[i] - (after_light - 10.0 * SHIELD_ENERGY)).abs() < 1e-3);
    }

    #[test]
    fn armor_stops_light_rounds_on_the_hull() {
        let mut w = World::flat(1);
        let i = strider(&mut w);
        w.units.shield[i] = 0.0;
        let hp = w.units.hp[i];
        w.units.hurt(i, 10.0, WeaponKind::MachineGun);
        // 10 - 9 armor = 1 through.
        assert!(
            (hp - w.units.hp[i] - 1.0).abs() < 1e-3,
            "{}",
            hp - w.units.hp[i]
        );
        w.units.hurt(i, 60.0, WeaponKind::Autocannon);
        assert!((hp - w.units.hp[i] - 52.0).abs() < 1e-3);
    }

    #[test]
    fn a_shield_overflows_into_the_hull_and_regenerates() {
        let mut w = World::flat(1);
        let i = strider(&mut w);
        let full = UnitKind::Strider.stats().shield;
        let hp = w.units.hp[i];
        // Heavy: 600 against 500 of shield, 100 left minus 9 armor.
        w.units.hurt(i, 600.0, WeaponKind::HeavyCannon);
        assert_eq!(w.units.shield[i], 0.0);
        assert!((hp - w.units.hp[i] - 91.0).abs() < 1e-3);
        w.shields_step();
        assert!(w
            .events
            .iter()
            .any(|e| matches!(e, crate::world::Event::Shield { down: true, .. })));
        // Nothing for the wait, then back to full.
        for _ in 0..(crate::kinds::SHIELD_WAIT_S * crate::TICK_HZ as f32) as usize - 2 {
            w.shields_step();
        }
        assert_eq!(w.units.shield[i], 0.0);
        for _ in 0..(40 * crate::TICK_HZ) {
            w.shields_step();
        }
        assert_eq!(w.units.shield[i], full);
    }

    #[test]
    fn machine_guns_alone_fail_and_energy_and_heavy_guns_win() {
        use crate::structures::StructKind;
        // A strider walks at a Core guarded by guns of one kind.
        let run = |gun: StructKind| {
            let mut w = World::flat(3);
            // Energy turrets run without ammunition; the others get it free.
            // Energy turrets run without ammunition; the others get it free.
            w.infinite_ammo = !gun.powered();
            w.bank.crystals = 1000.0;
            let c = V2::new(0.0, 0.0);
            w.place_built(StructKind::Core, c, c, 0.0);
            for k in 0..4 {
                let p = V2::new(-12.0 + 8.0 * k as f32, 14.0);
                w.place_built(gun, p, p, std::f32::consts::FRAC_PI_2);
            }
            w.recompute_links();
            w.spawn_group(UnitKind::Strider, V2::new(0.0, 60.0), 2, 3.0);
            for _ in 0..(90 * crate::TICK_HZ) {
                crate::tick::step(&mut w);
            }
            let left = (0..w.units.len())
                .filter(|&i| w.units.kind[i] == UnitKind::Strider)
                .count();
            let guns = w
                .structures
                .iter()
                .flatten()
                .filter(|s| s.kind == gun)
                .count();
            (left, guns)
        };
        let (mg_left, mg_guns) = run(StructKind::MachineGun);
        let (ac_left, _) = run(StructKind::Autocannon);
        assert_eq!(
            mg_left, 2,
            "striders died to machine guns ({mg_guns} guns left)"
        );
        assert!(mg_guns < 4, "striders did not hurt the machine guns");
        assert_eq!(ac_left, 0, "autocannons did not kill the striders");
        for gun in [
            StructKind::Lancer,
            StructKind::ArcProjector,
            StructKind::HeavyCannon,
        ] {
            let (left, _) = run(gun);
            assert_eq!(left, 0, "{} did not kill the striders", gun.name());
        }
    }

    #[test]
    fn test_line_places_its_guns() {
        use crate::structures::StructKind;
        let mut w = World::flat(3);
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        w.apply(&crate::command::Command::TestLine(true));
        let count = |k: StructKind| {
            w.structures
                .iter()
                .flatten()
                .filter(|s| s.kind == k)
                .count()
        };
        assert_eq!(count(StructKind::MachineGun), 5);
        assert_eq!(count(StructKind::Lancer), 2);
        assert_eq!(count(StructKind::ArcProjector), 2);
        assert_eq!(count(StructKind::HeavyCannon), 1);
        assert!(w.infinite_ammo);
    }

    /// Milestone 6 exit test: three striders and a colossus break a line
    /// of machine guns and wreck the Core; with lancers, arc projectors and
    /// a heavy cannon added, the same wave dies and the Core is untouched.
    #[test]
    fn ascendant_wave_beats_machine_guns_and_loses_to_energy_weapons() {
        use crate::structures::StructKind;
        let run = |energy: bool| {
            let mut w = World::flat(3);
            let c = V2::new(0.0, 0.0);
            let core = w.place_built(StructKind::Core, c, c, 0.0).unwrap();
            w.apply(&crate::command::Command::TestLine(energy));
            w.spawn_group(UnitKind::Strider, V2::new(62.0, 0.0), 3, 5.0);
            w.spawn_group(UnitKind::Colossus, V2::new(62.0, 8.0), 1, 0.0);
            for _ in 0..(120 * crate::TICK_HZ) {
                crate::tick::step(&mut w);
            }
            let left = (0..w.units.len())
                .filter(|&i| w.units.kind[i].is_ascendant())
                .count();
            let hp = w.structure(core).map_or(0.0, |s| s.hp / s.max_hp());
            (left, hp)
        };
        let (left, hp) = run(false);
        assert_eq!(left, 4, "machine guns killed Ascendant walkers");
        assert!(hp < 0.5, "Core at {hp} against machine guns");
        let (left, hp) = run(true);
        assert_eq!(left, 0, "energy weapons left {left} walkers");
        assert_eq!(hp, 1.0, "Core hurt with energy weapons");
    }

    #[test]
    fn laser_mines_break_shields_and_explosive_mines_do_not() {
        use crate::structures::StructKind;
        let hit = |field: StructKind| {
            let mut w = World::flat(3);
            let c = V2::new(0.0, 0.0);
            w.place_built(StructKind::Core, c, c, 0.0);
            w.place_built(field, V2::new(30.0, 30.0), V2::new(42.0, 42.0), 0.0)
                .expect("field placed");
            w.spawn_group(UnitKind::Strider, V2::new(36.0, 36.0), 1, 0.0);
            for _ in 0..crate::TICK_HZ {
                crate::tick::step(&mut w);
            }
            let i = (0..w.units.len())
                .find(|&i| w.units.kind[i] == UnitKind::Strider)
                .expect("strider alive");
            (w.units.shield[i], w.units.hp[i])
        };
        let full_hp = UnitKind::Strider.stats().max_hp;
        let (shield, hp) = hit(StructKind::MineField);
        assert!(shield > 0.0 && hp == full_hp, "{shield} {hp}");
        let (shield, hp) = hit(StructKind::LaserField);
        assert!(shield == 0.0 && hp < full_hp, "{shield} {hp}");
    }
}
