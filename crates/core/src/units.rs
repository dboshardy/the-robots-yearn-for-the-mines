//! Unit storage: dense struct-of-arrays plus a generation-checked id table.
//!
//! Dense arrays are what the tick stages iterate over. Removing a unit
//! swap-removes it, so dense indices change; [`UnitId`] stays valid for the
//! unit's whole life and is rejected after it dies.

use crate::kinds::{Team, UnitKind};
use crate::math::V2;

/// Stable handle to a unit: slot index and generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct UnitId {
    pub slot: u32,
    pub generation: u32,
}

impl UnitId {
    pub fn to_bits(self) -> u64 {
        ((self.generation as u64) << 32) | self.slot as u64
    }
    pub fn from_bits(bits: u64) -> UnitId {
        UnitId {
            slot: bits as u32,
            generation: (bits >> 32) as u32,
        }
    }
}

/// What a unit is currently told to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    /// Stay where it is.
    Idle,
    /// Walk to the point, then hold there.
    Move(V2),
    /// Stay within `leash` meters of the anchor.
    Hold { anchor: V2, leash: f32 },
    /// Walk back and forth between `a` and `b`; `back` is true while
    /// heading for `a`. Units fire at anything in range on the way.
    Patrol { a: V2, b: V2, back: bool },
    /// Stand by structure `id` at `at`; go for Hive units that come within
    /// [`GUARD_RANGE`] of it, then return. Becomes Hold if it is destroyed.
    Guard { id: u32, at: V2 },
    /// Walk to `at` until the other miner's structure `id` is in range, then
    /// shoot it before anything else. Becomes Hold once it is gone.
    Attack { id: u32, at: V2 },
}

/// How far from a guarded structure guards go after the Hive, meters.
pub const GUARD_RANGE: f32 = 24.0;

impl Order {
    /// The point the order walks toward or stays near, if any.
    pub fn goal(self) -> Option<V2> {
        match self {
            Order::Idle => None,
            Order::Move(t) => Some(t),
            Order::Hold { anchor, .. } => Some(anchor),
            Order::Patrol { a, b, back } => Some(if back { a } else { b }),
            Order::Guard { at, .. } | Order::Attack { at, .. } => Some(at),
        }
    }
}

const NO_DENSE: u32 = u32::MAX;

/// Share of a light round's damage that counts against a shield, and an
/// energy weapon's multiple (see `Units::hurt`).
pub const SHIELD_LIGHT: f32 = 0.02;
pub const SHIELD_ENERGY: f32 = 2.5;
/// Least share of a hit that armor lets through to the hull.
pub const ARMOR_FLOOR: f32 = 0.02;

#[derive(Default)]
pub struct Units {
    // Dense, parallel arrays. Index i in each refers to the same unit.
    pub id: Vec<UnitId>,
    pub kind: Vec<UnitKind>,
    pub team: Vec<Team>,
    /// Who commands it (see `miners`): 0 the player, 1 and up the other
    /// miners, `ALIENS` the Hive and the Ascendant. Sides fight each other.
    pub side: Vec<u8>,
    pub pos: Vec<V2>,
    pub prev_pos: Vec<V2>,
    pub vel: Vec<V2>,
    pub heading: Vec<f32>,
    pub prev_heading: Vec<f32>,
    pub hp: Vec<f32>,
    /// Shield points left, and seconds until they regenerate (see
    /// `World::hurt`). 0 for unshielded kinds.
    pub shield: Vec<f32>,
    pub shield_wait: Vec<f32>,
    /// Set by `hurt` this tick: 1 the shield took a hit, 2 it went down.
    pub shield_flash: Vec<u8>,
    /// Fire (see `fire`): seconds left burning while above 0; below 0,
    /// seconds of scorched immunity left (counts up to 0).
    pub burn: Vec<f32>,
    /// Hops the fire took to reach this unit from where it was set.
    pub burn_hops: Vec<u8>,
    pub order: Vec<Order>,
    /// Queued Move targets after the current order (Shift-click). Empty for
    /// almost every unit, so it costs no allocation.
    pub waypoints: Vec<Vec<V2>>,
    /// Seconds until the unit's weapon can strike again.
    pub cooldown: Vec<f32>,
    /// Weapon target (unit id bits), 0 for none.
    pub target: Vec<u64>,
    /// Weapon that last damaged the unit, for its death effect.
    pub last_hit: Vec<crate::weapons::WeaponKind>,
    /// Hits taken per wound size, packed three bits each (small, medium,
    /// large; each capped at 7). See `WeaponKind::wound_size`.
    pub wounds: Vec<u16>,
    /// Workers: structure id + 1 of the current job, 0 for none; and the
    /// spot to work from.
    pub job: Vec<u32>,
    pub job_at: Vec<V2>,
    /// Rounds carried, for units that draw ammunition (see
    /// `UnitKind::magazine`).
    pub ammo: Vec<f32>,
    /// Seconds until the unit's ability is ready again, and seconds left of
    /// its effect (see `abilities`).
    pub ability_cd: Vec<f32>,
    pub boost: Vec<f32>,
    /// Scouts: seconds until the next flare.
    pub flare_cd: Vec<f32>,
    /// Tunnelers: has dug in and surfaced already.
    pub surfaced: Vec<bool>,
    /// Hive units: sentry wave id (0: not tracked) and the closest they
    /// came to the Core, meters (see `sentry`).
    pub wave: Vec<u32>,
    pub nearest: Vec<f32>,
    /// Aliens: the side whose base they go for (see `prey`).
    pub prey: Vec<u8>,
    /// Side that hurt the unit last, and the one dealing damage now.
    pub last_side: Vec<u8>,
    pub striker: u8,
    /// Hive units (see `tactics`): the group they march with (0: none),
    /// their place in it (offset from its middle), the route they take (0:
    /// the shortest path) and the waypoint of it they walk to.
    pub pack: Vec<u32>,
    pub lane: Vec<V2>,
    pub route: Vec<u32>,
    pub leg: Vec<u8>,

    // Id table.
    slot_dense: Vec<u32>,
    slot_generation: Vec<u32>,
    free_slots: Vec<u32>,
}

impl Units {
    pub fn len(&self) -> usize {
        self.id.len()
    }

    pub fn is_empty(&self) -> bool {
        self.id.is_empty()
    }

    pub fn spawn(&mut self, kind: UnitKind, pos: V2, heading: f32) -> UnitId {
        let slot = match self.free_slots.pop() {
            Some(s) => s,
            None => {
                self.slot_dense.push(NO_DENSE);
                self.slot_generation.push(0);
                (self.slot_dense.len() - 1) as u32
            }
        };
        let id = UnitId {
            slot,
            generation: self.slot_generation[slot as usize],
        };
        let stats = kind.stats();
        self.slot_dense[slot as usize] = self.id.len() as u32;
        self.id.push(id);
        self.kind.push(kind);
        self.team.push(stats.team);
        self.side.push(match stats.team {
            Team::Hive => crate::miners::ALIENS,
            Team::Colony => crate::miners::PLAYER,
        });
        self.pos.push(pos);
        self.prev_pos.push(pos);
        self.vel.push(V2::ZERO);
        self.heading.push(heading);
        self.prev_heading.push(heading);
        self.hp.push(stats.max_hp);
        self.shield.push(stats.shield);
        self.shield_wait.push(0.0);
        self.shield_flash.push(0);
        self.burn.push(0.0);
        self.burn_hops.push(0);
        self.order.push(Order::Idle);
        self.waypoints.push(Vec::new());
        self.cooldown.push(0.0);
        self.target.push(0);
        self.last_hit.push(crate::weapons::WeaponKind::Claws);
        self.wounds.push(0);
        self.job.push(0);
        self.job_at.push(pos);
        self.ammo.push(kind.magazine().unwrap_or(0.0));
        self.ability_cd.push(0.0);
        self.boost.push(0.0);
        self.flare_cd.push(0.0);
        self.surfaced.push(false);
        self.wave.push(0);
        self.nearest.push(f32::INFINITY);
        self.prey.push(crate::miners::PLAYER);
        self.last_side.push(crate::miners::PLAYER);
        self.pack.push(0);
        self.lane.push(V2::ZERO);
        self.route.push(0);
        self.leg.push(0);
        id
    }

    /// Damages unit `i` with `dmg` from `weapon`: the shield soaks it first
    /// (light rounds count a fiftieth against it, heavy in full, energy two and
    /// a half times), then armor takes `armor` off what reaches the hull (at
    /// least a fiftieth of it gets through). Restarts the shield's regeneration
    /// wait and records the weapon for the death effect.
    pub fn hurt(&mut self, i: usize, dmg: f32, weapon: crate::weapons::WeaponKind) {
        use crate::weapons::DamageClass;
        let st = self.kind[i].stats();
        let mut dmg = dmg.max(0.0);
        if self.shield[i] > 0.0 {
            let mult = match weapon.class() {
                DamageClass::Light => SHIELD_LIGHT,
                DamageClass::Heavy => 1.0,
                DamageClass::Energy => SHIELD_ENERGY,
            };
            let soak = (dmg * mult).min(self.shield[i]);
            self.shield[i] -= soak;
            dmg -= soak / mult;
            if self.shield_flash[i] == 0 {
                self.shield_flash[i] = 1;
            }
            if self.shield[i] <= 0.0 {
                self.shield[i] = 0.0;
                self.shield_flash[i] = 2;
            }
        }
        if st.shield > 0.0 {
            self.shield_wait[i] = crate::kinds::SHIELD_WAIT_S;
        }
        if dmg > 0.0 {
            if st.armor > 0.0 {
                dmg = (dmg - st.armor).max(dmg * ARMOR_FLOOR);
            }
            self.hp[i] -= dmg;
            // A hit the shield soaked leaves no wound.
            let size = weapon.wound_size();
            if size > 0 {
                let shift = (size - 1) * 3;
                if (self.wounds[i] >> shift) & 7 < 7 {
                    self.wounds[i] += 1 << shift;
                }
            }
        }
        self.last_hit[i] = weapon;
        // A fire burns on for whoever lit it.
        if weapon != crate::weapons::WeaponKind::Fire {
            self.last_side[i] = self.striker;
        }
    }

    /// Whether unit `i` carries a weapon or blows up (not nests).
    pub fn armed(&self, i: usize) -> bool {
        self.team[i] == Team::Hive || self.kind[i].weapon().is_some()
    }

    /// Dense index of a live unit.
    pub fn index_of(&self, id: UnitId) -> Option<usize> {
        let s = id.slot as usize;
        if s < self.slot_generation.len()
            && self.slot_generation[s] == id.generation
            && self.slot_dense[s] != NO_DENSE
        {
            Some(self.slot_dense[s] as usize)
        } else {
            None
        }
    }

    /// Removes the unit at dense index `i` by swapping the last unit into it.
    pub fn remove_at(&mut self, i: usize) {
        let dead = self.id[i];
        let last = self.id.len() - 1;
        self.id.swap_remove(i);
        self.kind.swap_remove(i);
        self.team.swap_remove(i);
        self.side.swap_remove(i);
        self.pos.swap_remove(i);
        self.prev_pos.swap_remove(i);
        self.vel.swap_remove(i);
        self.heading.swap_remove(i);
        self.prev_heading.swap_remove(i);
        self.hp.swap_remove(i);
        self.shield.swap_remove(i);
        self.shield_wait.swap_remove(i);
        self.shield_flash.swap_remove(i);
        self.burn.swap_remove(i);
        self.burn_hops.swap_remove(i);
        self.order.swap_remove(i);
        self.waypoints.swap_remove(i);
        self.cooldown.swap_remove(i);
        self.target.swap_remove(i);
        self.last_hit.swap_remove(i);
        self.wounds.swap_remove(i);
        self.job.swap_remove(i);
        self.job_at.swap_remove(i);
        self.ammo.swap_remove(i);
        self.ability_cd.swap_remove(i);
        self.boost.swap_remove(i);
        self.flare_cd.swap_remove(i);
        self.surfaced.swap_remove(i);
        self.wave.swap_remove(i);
        self.nearest.swap_remove(i);
        self.prey.swap_remove(i);
        self.last_side.swap_remove(i);
        self.pack.swap_remove(i);
        self.lane.swap_remove(i);
        self.route.swap_remove(i);
        self.leg.swap_remove(i);
        if i != last {
            let moved = self.id[i];
            self.slot_dense[moved.slot as usize] = i as u32;
        }
        let s = dead.slot as usize;
        self.slot_dense[s] = NO_DENSE;
        self.slot_generation[s] = self.slot_generation[s].wrapping_add(1);
        self.free_slots.push(dead.slot);
    }

    /// Removes every unit for which `keep` returns false. Runs in index order,
    /// so the resulting layout is deterministic.
    pub fn retain(&mut self, mut keep: impl FnMut(&Units, usize) -> bool) {
        let mut i = 0;
        while i < self.len() {
            if keep(self, i) {
                i += 1;
            } else {
                self.remove_at(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_survive_swap_remove_and_reject_dead_units() {
        let mut u = Units::default();
        let a = u.spawn(UnitKind::Drone, V2::new(1.0, 0.0), 0.0);
        let b = u.spawn(UnitKind::Drone, V2::new(2.0, 0.0), 0.0);
        let c = u.spawn(UnitKind::Walker, V2::new(3.0, 0.0), 0.0);
        u.remove_at(u.index_of(a).unwrap());
        assert_eq!(u.index_of(a), None);
        assert_eq!(u.pos[u.index_of(c).unwrap()], V2::new(3.0, 0.0));
        assert_eq!(u.pos[u.index_of(b).unwrap()], V2::new(2.0, 0.0));
        let d = u.spawn(UnitKind::Crew, V2::ZERO, 0.0);
        assert_eq!(d.slot, a.slot);
        assert_ne!(d.generation, a.generation);
        assert_eq!(u.index_of(a), None);
        assert_eq!(UnitId::from_bits(d.to_bits()), d);
    }

    #[test]
    fn wounds_count_hits_by_caliber_and_skip_shielded_hits() {
        use crate::weapons::WeaponKind;
        let mut u = Units::default();
        let w = u.spawn(UnitKind::Walker, V2::ZERO, 0.0);
        let i = u.index_of(w).unwrap();
        for _ in 0..10 {
            u.hurt(i, 1.0, WeaponKind::MachineGun);
        }
        u.hurt(i, 1.0, WeaponKind::Autocannon);
        u.hurt(i, 1.0, WeaponKind::Mortar);
        u.hurt(i, 1.0, WeaponKind::Fire);
        assert_eq!(u.wounds[i], 7 + (1 << 3) + (1 << 6));
        let c = u.spawn(UnitKind::Colossus, V2::ZERO, 0.0);
        let j = u.index_of(c).unwrap();
        assert!(u.shield[j] > 0.0);
        u.hurt(j, 1.0, WeaponKind::MachineGun);
        assert_eq!(u.wounds[j], 0);
    }
}
