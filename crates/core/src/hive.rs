//! Hive specialists and the seismic sensors that track tunnels.
//!
//! Breachers follow a flow field to the nearest wall cell and explode on
//! contact. Warriors spit at Colony units and structures; drones near one
//! keep its pace and claw harder, and scatter for a while when it dies.
//! Tunnelers walk toward the base, burrow once close, dig in a straight line
//! to a weakly defended spot inside and surface there with a group of
//! drones. Seismic sensors detect a dig in range and predict its exit;
//! mortar or lance rounds landing on the exit collapse the tunnel.

use crate::kinds::{Team, UnitKind};
use crate::math::{hash_unit, point_segment, V2};
use crate::miners::{ALIENS, PLAYER};
use crate::structures::StructKind;
use crate::units::{Order, UnitId};
use crate::weapons::{Projectile, WeaponKind};
use crate::world::{Event, World};
use crate::TICK_DT;

/// Breacher explosion: radius, damage to Colony units in it. Structure
/// damage is `WeaponKind::Burst` damage, divided by armor.
pub const BREACH_RADIUS: f32 = 4.0;
pub const BREACH_UNIT_DAMAGE: f32 = 120.0;
/// Drones this close to a Warrior are commanded by it, meters.
pub const COMMAND_RADIUS: f32 = 16.0;
/// Commanded drones keep at most this multiple of the Warrior's speed and
/// claw for this multiple of their damage.
pub const COMMAND_PACE: f32 = 1.1;
pub const COMMAND_DAMAGE: f32 = 1.5;
/// Seconds drones scatter after their Warrior dies.
pub const SCATTER_S: f32 = 6.0;
/// A Tunneler burrows this close to the Core, or this close to any
/// structure, meters.
pub const DIG_START_CORE: f32 = 110.0;
pub const DIG_START_STRUCT: f32 = 18.0;
/// Digging speed, meters per second.
pub const DIG_SPEED: f32 = 3.0;
/// Drones that surface with each Tunneler.
pub const TUNNEL_GROUP: u32 = 12;
/// Damage rounds must deal on the exit to collapse a tunnel.
pub const TUNNEL_HP: f32 = 150.0;
/// Rounds landing this close to a tunnel's exit damage it, meters.
pub const COLLAPSE_RADIUS: f32 = 6.0;
/// Seismic sensor range, meters.
pub const SENSOR_RANGE: f32 = 40.0;
/// Radius of the predicted exit circle with one sensor; each more sensor in
/// range halves it.
pub const SENSOR_ERROR: f32 = 8.0;
/// Undetected tunnels crack the ground this many seconds before surfacing.
pub const CRACK_S: f32 = 2.0;

/// A dig in progress. The Tunneler is out of the unit list until it
/// surfaces.
#[derive(Clone, Debug)]
pub struct Tunnel {
    pub id: u32,
    pub from: V2,
    pub exit: V2,
    /// The side whose base it is dug into.
    pub prey: u8,
    /// Dig front.
    pub head: V2,
    pub hp: f32,
    /// Tunneler HP, restored when it surfaces.
    pub unit_hp: f32,
    pub group: u32,
    /// Some sensor has picked it up; stays true.
    pub detected: bool,
    /// Predicted exit and its error radius (best so far).
    pub guess: V2,
    pub error: f32,
}

impl Tunnel {
    /// Seconds until it surfaces.
    pub fn eta(&self) -> f32 {
        self.head.dist(self.exit) / DIG_SPEED
    }
}

/// A tunnel as the front end shows it: detected ones, and undetected ones
/// in their last `CRACK_S` seconds (exact exit, `detected` false).
#[derive(Clone, Copy, Debug)]
pub struct TunnelView {
    pub id: u32,
    pub head: [f32; 3],
    pub exit: [f32; 3],
    pub error: f32,
    pub eta: f32,
    pub detected: bool,
}

/// Weapons whose rounds collapse a tunnel exit.
pub fn collapses(w: WeaponKind) -> bool {
    matches!(w, WeaponKind::Mortar | WeaponKind::Lance)
}

impl World {
    /// Positions of every Warrior.
    pub(crate) fn warrior_positions(&self) -> Vec<V2> {
        let u = &self.units;
        (0..u.len())
            .filter(|&i| u.kind[i] == UnitKind::Warrior)
            .map(|i| u.pos[i])
            .collect()
    }

    /// Warriors spit at the nearest Colony unit in range, else the nearest
    /// structure. Serial; runs after the grid is built, before steering.
    pub(crate) fn hive_fire(&mut self) {
        let ws = WeaponKind::Spit.stats();
        let mut shots = Vec::new();
        {
            let u = &self.units;
            for i in 0..u.len() {
                if u.kind[i] != UnitKind::Warrior || u.ability_cd[i] > 0.0 || u.boost[i] > 0.0 {
                    continue;
                }
                let p = u.pos[i];
                let unit = self.grid.nearest(p, ws.range, &u.pos, |j| {
                    j < u.len() && u.team[j] == Team::Colony
                });
                if let Some(j) = unit {
                    shots.push((i, u.pos[j], u.id[j].to_bits(), 0));
                    continue;
                }
                let mut best: Option<(f32, u32, V2)> = None;
                for s in self.structures.iter().flatten() {
                    if s.kind == StructKind::Conveyor || s.kind.on_ground() {
                        continue;
                    }
                    let (d, t) = point_segment(p, s.a, s.b);
                    let reach = s.kind.footprint() as f32 * self.terrain.cell * 0.5;
                    let d = (d - reach).max(0.0);
                    if d <= ws.range && best.is_none_or(|b| d < b.0) {
                        best = Some((d, s.id, s.a.lerp(s.b, t)));
                    }
                }
                if let Some((_, id, at)) = best {
                    shots.push((i, at, 0, id + 1));
                }
            }
        }
        for (i, to, target, structure) in shots {
            let from = self.units.pos[i];
            self.units.ability_cd[i] = 1.0 / ws.rate;
            let barrel = UnitKind::Warrior.barrel();
            let facing = self.units.heading[i];
            let tip = barrel.tip(from, self.terrain.height_at(from), facing);
            let end = barrel.effect_end(from, facing, to);
            let to_y = self.terrain.height_at(to) + 0.8;
            if self.noticed(crate::miners::ALIENS, from) || self.noticed(crate::miners::ALIENS, to)
            {
                self.events.push(Event::Shot {
                    weapon: WeaponKind::Spit,
                    from: tip,
                    to: [end.x, to_y, end.y],
                    ammo: crate::weapons::Ammo::Standard,
                });
            }
            self.projectiles.push(Projectile {
                weapon: WeaponKind::Spit,
                from,
                from_y: tip[1],
                to,
                target,
                structure,
                side: crate::miners::ALIENS,
                t: 0.0,
                flight: (from.dist(to) / ws.speed).max(TICK_DT * 0.5),
                damage: ws.damage,
                ammo: crate::weapons::Ammo::Standard,
            });
        }
    }

    /// A breacher goes off at `at`: structures with a cell in the blast and
    /// Colony units in it take damage; the breacher dies.
    pub(crate) fn breach(&mut self, i: usize, at: V2) {
        self.units.hp[i] = 0.0;
        self.units.last_hit[i] = WeaponKind::Burst;
        let t = &self.terrain;
        let r = BREACH_RADIUS;
        let steps = (r / t.cell).ceil() as i32;
        let mut hit: Vec<u32> = Vec::new();
        for dz in -steps..=steps {
            for dx in -steps..=steps {
                let q = at + V2::new(dx as f32 * t.cell, dz as f32 * t.cell);
                if q.dist(at) > r {
                    continue;
                }
                if let Some(c) = t.cell_of(q) {
                    for occ in [self.occupant[c], self.belt_occ[c]] {
                        if occ != 0 && !hit.contains(&(occ - 1)) {
                            hit.push(occ - 1);
                        }
                    }
                }
            }
        }
        let dmg = WeaponKind::Burst.stats().damage;
        for id in hit {
            if let Some(Some(s)) = self.structures.get_mut(id as usize) {
                s.hp -= dmg / s.mods.armor;
            }
        }
        for j in 0..self.units.len() {
            if self.units.team[j] == Team::Colony && self.units.pos[j].dist(at) <= r {
                let cover = self.cover_at(self.units.pos[j]);
                self.units
                    .hurt(j, BREACH_UNIT_DAMAGE * cover, WeaponKind::Burst);
            }
        }
        if !self.noticed(ALIENS, at) {
            return;
        }
        let y = self.terrain.height_at(at);
        self.events.push(Event::Impact {
            weapon: WeaponKind::Burst,
            at: [at.x, y, at.y],
        });
    }

    /// Drones near where a Warrior died scatter.
    pub(crate) fn scatter_from(&mut self, at: V2) {
        let u = &mut self.units;
        for j in 0..u.len() {
            if u.kind[j] == UnitKind::Drone && u.pos[j].dist(at) <= COMMAND_RADIUS {
                u.boost[j] = SCATTER_S;
            }
        }
    }

    /// Rounds that land on a tunnel's exit wear it down.
    pub(crate) fn shell_tunnels(&mut self, weapon: WeaponKind, at: V2, damage: f32) {
        if !collapses(weapon) {
            return;
        }
        for t in &mut self.tunnels {
            if t.exit.dist(at) <= COLLAPSE_RADIUS {
                t.hp -= damage;
            }
        }
    }

    /// Where a Tunneler at `from` digs to: beside the built structure inside
    /// the base of side `prey` with the fewest guns near it (ties: nearest the Core), not a wall,
    /// gun, conveyor or the Core itself. The Core if there is none.
    fn tunnel_exit(&self, from: V2, prey: u8) -> V2 {
        let core = self.core_of(prey).0;
        let limit = from.dist(core) - 10.0;
        let guns: Vec<V2> = self
            .structures
            .iter()
            .flatten()
            .filter(|s| s.side == prey && s.kind.weapon().is_some() && s.eco.built)
            .map(|s| s.pos)
            .collect();
        let mut best: Option<(usize, f32, V2, usize)> = None;
        for s in self.structures.iter().flatten() {
            if s.side != prey
                || s.kind == StructKind::Wall
                || s.kind.on_ground()
                || s.kind == StructKind::Core
                || s.kind == StructKind::Conveyor
                || s.kind.weapon().is_some()
                || !s.eco.built
                || s.pos.dist(core) > limit
            {
                continue;
            }
            let near = guns.iter().filter(|g| g.dist(s.pos) <= 32.0).count();
            let d = s.pos.dist(core);
            if best.is_none_or(|b| (near, d) < (b.0, b.1)) {
                best = Some((near, d, s.pos, s.kind.footprint()));
            }
        }
        let (target, size) = best.map_or((core, 5), |b| (b.2, b.3));
        let side = (from - target).norm();
        let off = size as f32 * self.terrain.cell * 0.5 + 4.0;
        self.open_point(target + side * off)
    }

    /// Tunnelers burrow, digs advance and are detected, collapse or
    /// surface. Serial, at the end of the tick (removes and spawns units).
    pub(crate) fn hive_step(&mut self) {
        // Burrow.
        let mut burrow = Vec::new();
        {
            let u = &self.units;
            for i in 0..u.len() {
                if u.kind[i] != UnitKind::Tunneler || u.order[i] != Order::Idle || u.surfaced[i] {
                    continue;
                }
                let p = u.pos[i];
                let prey = u.prey[i];
                let (core, standing) = self.core_of(prey);
                let close = standing.is_some() && p.dist(core) <= DIG_START_CORE
                    || self.structures.iter().flatten().any(|s| {
                        s.side == prey
                            && s.kind != StructKind::Conveyor
                            && point_segment(p, s.a, s.b).0 <= DIG_START_STRUCT
                    });
                if close {
                    burrow.push(u.id[i]);
                }
            }
        }
        for id in burrow {
            let Some(i) = self.units.index_of(id) else {
                continue;
            };
            let from = self.units.pos[i];
            let unit_hp = self.units.hp[i];
            let wave = self.units.wave[i];
            let prey = self.units.prey[i];
            self.units.remove_at(i);
            let exit = self.tunnel_exit(from, prey);
            // For the sentry it got as far as its exit.
            if wave != 0 {
                self.sentry.unit_gone(wave, exit.dist(self.core_pos));
            }
            self.next_tunnel += 1;
            self.tunnels.push(Tunnel {
                id: self.next_tunnel,
                from,
                exit,
                prey,
                head: from,
                hp: TUNNEL_HP,
                unit_hp,
                group: TUNNEL_GROUP,
                detected: false,
                guess: exit,
                error: f32::INFINITY,
            });
            if self.noticed(prey, from) {
                let y = self.terrain.height_at(from);
                self.events.push(Event::Burrowed {
                    at: [from.x, y, from.y],
                });
            }
        }

        // Dig, detect, collapse, surface.
        let sensing = self.power.share(crate::power::Tier::Defense) >= crate::power::SENSOR_SHARE;
        let sensors: Vec<V2> = self
            .structures
            .iter()
            .flatten()
            .filter(|s| s.side == PLAYER && s.kind == StructKind::Seismic)
            .filter(|s| s.eco.built && sensing)
            .map(|s| s.pos)
            .collect();
        let seed = self.seed;
        let mut done = Vec::new();
        for (k, t) in self.tunnels.iter_mut().enumerate() {
            if t.hp <= 0.0 {
                done.push((k, false));
                continue;
            }
            let left = t.head.dist(t.exit);
            let step = DIG_SPEED * TICK_DT;
            if left <= step {
                t.head = t.exit;
                done.push((k, true));
                continue;
            }
            t.head = t.head + (t.exit - t.head) * (step / left);
            let n = sensors
                .iter()
                .filter(|s| s.dist(t.head) <= SENSOR_RANGE)
                .count();
            if n > 0 {
                let err = SENSOR_ERROR / (1u32 << (n - 1).min(8)) as f32;
                if err < t.error {
                    t.error = err;
                    // The guess sits off the true exit by up to 60% of the
                    // error, in a fixed direction per tunnel.
                    let a = hash_unit(seed, 0, t.id as u64) * std::f32::consts::TAU;
                    let r = hash_unit(seed, 1, t.id as u64) * 0.6 * err;
                    t.guess = t.exit + V2::from_angle(a) * r;
                }
                if !t.detected {
                    t.detected = true;
                    let y = self.terrain.height_at(t.guess);
                    self.queued_events.push(Event::TunnelDetected {
                        at: [t.guess.x, y, t.guess.y],
                        eta: t.eta(),
                    });
                }
            }
        }
        for &(k, surfaced) in done.iter().rev() {
            let t = self.tunnels.remove(k);
            let at = t.exit;
            let y = self.terrain.height_at(at);
            let noticed = self.noticed(t.prey, at);
            if surfaced {
                // Its Core may have fallen while it dug.
                let prey = match self.core_of(t.prey).1 {
                    Some(_) => t.prey,
                    None => self.prey_near(at),
                };
                let first = self.units.len();
                let heading = (self.core_of(prey).0 - at).angle();
                let id: UnitId = self.units.spawn(UnitKind::Tunneler, at, heading);
                if let Some(i) = self.units.index_of(id) {
                    self.units.hp[i] = t.unit_hp;
                    self.units.surfaced[i] = true;
                }
                self.spawn_group(UnitKind::Drone, at, t.group, 4.0);
                self.units.prey[first..].fill(prey);
                if noticed {
                    self.events.push(Event::TunnelSurfaced {
                        at: [at.x, y, at.y],
                        count: t.group + 1,
                    });
                }
            } else if noticed {
                self.events.push(Event::TunnelCollapsed {
                    at: [at.x, y, at.y],
                    count: t.group + 1,
                });
            }
        }
    }

    /// Tunnels the front end shows.
    pub fn tunnel_views(&self) -> Vec<TunnelView> {
        let at = |p: V2| [p.x, self.terrain.height_at(p), p.y];
        self.tunnels
            .iter()
            .filter_map(|t| {
                let eta = t.eta();
                if t.detected {
                    Some(TunnelView {
                        id: t.id,
                        head: at(t.head),
                        exit: at(t.guess),
                        error: t.error,
                        eta,
                        detected: true,
                    })
                } else if eta <= CRACK_S && self.noticed(t.prey, t.exit) {
                    Some(TunnelView {
                        id: t.id,
                        head: at(t.head),
                        exit: at(t.exit),
                        error: 2.0,
                        eta,
                        detected: false,
                    })
                } else {
                    None
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::tick::step;

    fn spawn(w: &mut World, kind: UnitKind, at: V2) -> UnitId {
        w.units.spawn(kind, at, 0.0)
    }

    fn run(w: &mut World, ticks: usize) -> Vec<Event> {
        let mut ev = Vec::new();
        for _ in 0..ticks {
            step(w);
            ev.extend(w.events.iter().copied());
        }
        ev
    }

    /// The starting base with its guns removed.
    fn unarmed_base(seed: u64) -> World {
        let mut w = World::flat(seed);
        w.apply(&Command::Fortress);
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
        w.update_fields();
        w
    }

    fn wall_damage(w: &World) -> f32 {
        w.structures
            .iter()
            .flatten()
            .filter(|s| s.kind == StructKind::Wall)
            .map(|s| s.max_hp() - s.hp)
            .sum()
    }

    #[test]
    fn breachers_ignore_the_gap_and_blow_open_the_nearest_wall() {
        let mut w = unarmed_base(2);
        let walls = |w: &World| {
            w.structures
                .iter()
                .flatten()
                .filter(|s| s.kind == StructKind::Wall)
                .count()
        };
        let before = walls(&w);
        // A drone from here goes in through the east gap; see
        // `drones_use_the_gaps_instead_of_breaking_the_wall`.
        spawn(&mut w, UnitKind::Breacher, V2::new(80.0, 30.0));
        let ev = run(&mut w, 400);
        assert_eq!(w.count_team(Team::Hive), 0, "the breacher went off");
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Impact {
                weapon: WeaponKind::Burst,
                ..
            }
        )));
        assert!(wall_damage(&w) >= 600.0 || walls(&w) < before);
        // A second one at the same spot finishes the section.
        spawn(&mut w, UnitKind::Breacher, V2::new(80.0, 30.0));
        run(&mut w, 400);
        assert!(walls(&w) < before, "no wall section was destroyed");
    }

    #[test]
    fn drones_keep_a_warriors_pace_and_scatter_when_it_dies() {
        let mut w = unarmed_base(5);
        let warrior = spawn(&mut w, UnitKind::Warrior, V2::new(150.0, 0.0));
        w.spawn_group(UnitKind::Drone, V2::new(150.0, 0.0), 20, 5.0);
        w.spawn_group(UnitKind::Drone, V2::new(-150.0, 0.0), 5, 3.0);
        run(&mut w, 60);
        let pace = UnitKind::Warrior.stats().speed * COMMAND_PACE + 0.05;
        let u = &w.units;
        let (near, far): (Vec<usize>, Vec<usize>) = (0..u.len())
            .filter(|&i| u.kind[i] == UnitKind::Drone)
            .partition(|&i| u.pos[i].x > 0.0);
        assert!(near.iter().all(|&i| u.vel[i].len() <= pace));
        assert!(far.iter().any(|&i| u.vel[i].len() > pace));
        let at = u.pos[u.index_of(warrior).unwrap()];
        let i = u.index_of(warrior).unwrap();
        w.units.hp[i] = 0.0;
        run(&mut w, 1);
        let u = &w.units;
        let scattered = (0..u.len())
            .filter(|&i| u.boost[i] > 0.0 && u.pos[i].dist(at) < COMMAND_RADIUS + 2.0)
            .count();
        assert!(scattered >= 15, "{scattered} scattered");
        // Scattered drones run their own ways: they spread apart.
        let spread = |w: &World| {
            let u = &w.units;
            let c = (0..u.len())
                .filter(|&i| u.pos[i].x > 0.0)
                .fold(V2::ZERO, |a, i| a + u.pos[i])
                * (1.0 / 20.0);
            (0..u.len())
                .filter(|&i| u.pos[i].x > 0.0)
                .map(|i| u.pos[i].dist(c))
                .sum::<f32>()
        };
        let s0 = spread(&w);
        run(&mut w, 60);
        assert!(spread(&w) > s0 * 1.5);
    }

    #[test]
    fn warriors_spit_at_structures_in_range() {
        let mut w = unarmed_base(6);
        spawn(&mut w, UnitKind::Warrior, V2::new(60.0, 0.0));
        let ev = run(&mut w, 300);
        assert!(ev.iter().any(|e| matches!(
            e,
            Event::Shot {
                weapon: WeaponKind::Spit,
                ..
            }
        )));
        let hurt = w.structures.iter().flatten().any(|s| s.hp < s.max_hp());
        assert!(hurt);
    }

    /// Core at the origin, a factory to the west, a tunneler far east.
    fn tunnel_world(sensors: &[V2]) -> World {
        let mut w = World::flat(9);
        w.place_built(StructKind::Core, V2::ZERO, V2::ZERO, 0.0)
            .unwrap();
        w.place_built(StructKind::Factory, V2::new(-30.0, 0.0), V2::ZERO, 0.0)
            .unwrap();
        for &s in sensors {
            w.place_built(StructKind::Seismic, s, s, 0.0).unwrap();
        }
        w.update_fields();
        spawn(&mut w, UnitKind::Tunneler, V2::new(150.0, 0.0));
        w
    }

    #[test]
    fn a_tunneler_digs_in_and_surfaces_with_a_group_beside_the_weak_spot() {
        let mut w = tunnel_world(&[V2::new(40.0, 0.0)]);
        let mut detected = None;
        let mut surfaced = None;
        for _ in 0..2000 {
            step(&mut w);
            for e in &w.events {
                if let Event::TunnelSurfaced { at, count } = e {
                    surfaced = Some((V2::new(at[0], at[2]), *count));
                }
            }
            if detected.is_none() {
                if let Some(v) = w.tunnel_views().first() {
                    assert!(v.detected);
                    detected = Some(*v);
                }
            }
            if surfaced.is_some() {
                break;
            }
        }
        let d = detected.expect("the sensor picked up the dig");
        assert_eq!(d.error, SENSOR_ERROR);
        assert!(d.eta > 5.0, "detected with {} s to go", d.eta);
        let (at, count) = surfaced.expect("it surfaced");
        assert_eq!(count, TUNNEL_GROUP + 1);
        // Inside the base, beside the factory, on the side it came from.
        assert!(at.dist(V2::new(-30.0, 0.0)) < 12.0, "exit at {at:?}");
        assert!(V2::new(d.exit[0], d.exit[2]).dist(at) <= SENSOR_ERROR);
        assert_eq!(w.count_team(Team::Hive), (TUNNEL_GROUP + 1) as usize);
        // It does not burrow again.
        run(&mut w, 40);
        assert!(w.tunnels.is_empty());
    }

    #[test]
    fn two_sensors_halve_the_error_and_shelling_the_exit_collapses_it() {
        let mut w = tunnel_world(&[V2::new(40.0, 10.0), V2::new(40.0, -10.0)]);
        let mut view = None;
        for _ in 0..2000 {
            step(&mut w);
            // The second sensor picks it up a little later.
            if let Some(v) = w.tunnel_views().first() {
                view = Some(*v);
                if v.error < SENSOR_ERROR {
                    break;
                }
            }
        }
        let v = view.expect("detected");
        assert_eq!(v.error, SENSOR_ERROR / 2.0);
        let exit = V2::new(v.exit[0], v.exit[2]);
        // Mortar rounds on the predicted exit.
        let shells = (TUNNEL_HP / WeaponKind::Mortar.stats().damage).ceil() as usize;
        for _ in 0..shells {
            w.shell_tunnels(WeaponKind::Mortar, exit, WeaponKind::Mortar.stats().damage);
        }
        let ev = run(&mut w, 2);
        assert!(ev
            .iter()
            .any(|e| matches!(e, Event::TunnelCollapsed { .. })));
        run(&mut w, 600);
        assert_eq!(w.count_team(Team::Hive), 0);
    }

    #[test]
    fn an_undetected_tunnel_shows_only_as_it_cracks_open() {
        let mut w = tunnel_world(&[]);
        let mut first = None;
        for _ in 0..2000 {
            step(&mut w);
            if let Some(v) = w.tunnel_views().first() {
                first = Some(*v);
                break;
            }
        }
        let v = first.expect("cracks before it opens");
        assert!(!v.detected);
        assert!(v.eta <= CRACK_S);
        assert!(!w.tunnels.is_empty());
    }
}
