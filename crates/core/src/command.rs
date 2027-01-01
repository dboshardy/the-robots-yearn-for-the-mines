//! Commands from the player or the debug console. Applied at the start of a
//! tick, in the order they were sent.

use crate::kinds::{Team, UnitKind};
use crate::math::V2;
use crate::structures::StructKind;
use crate::units::{Order, UnitId};

#[derive(Clone, Debug)]
pub enum Command {
    /// Spawn `count` units of `kind` scattered in a disc around `center`.
    Spawn {
        kind: UnitKind,
        center: V2,
        count: u32,
        spread: f32,
    },
    /// Give every listed unit the same order. Dead ids are ignored. With
    /// `queue`, a Move is added as a waypoint after a unit's current Move
    /// instead of replacing it.
    Order {
        units: Vec<UnitId>,
        order: Order,
        queue: bool,
    },
    /// Hold ground where each unit stands now.
    HoldHere {
        units: Vec<UnitId>,
        leash: f32,
    },
    /// Research a topic at the Core.
    Research(crate::upgrades::Research),
    CancelResearch,
    /// Load a gun with another ammunition type (guns that take them).
    SetAmmo {
        id: u32,
        ammo: crate::weapons::Ammo,
    },
    /// Upgrade a structure, or fit a wall add-on.
    Upgrade {
        id: u32,
        what: crate::upgrades::UpKind,
    },
    CancelUpgrade(u32),
    /// Each listed unit uses its ability if it has one and it is ready.
    Ability(Vec<UnitId>),
    /// A scout throws a flare that reveals a point for a while.
    Flare {
        unit: UnitId,
        at: V2,
    },
    /// A mortar shells a point (Barrage ability).
    Barrage {
        id: u32,
        at: V2,
    },
    /// Walk back to the Core.
    Retreat(Vec<UnitId>),
    /// Set a gun's fire order.
    FireOrder {
        id: u32,
        order: crate::structures::FireOrder,
    },
    /// Focus a gun on the Hive unit nearest `at` (within 6 m).
    FocusAt {
        id: u32,
        at: V2,
    },
    /// Hub routing: what passes, and whether outputs fill in order.
    HubRule {
        id: u32,
        filter: u8,
        priority: bool,
    },
    /// What a conveyor carries (item bits; all bits for anything).
    BeltFilter {
        id: u32,
        filter: u8,
    },
    /// A depot's target stock: ore, and ammunition crates.
    DepotTarget {
        id: u32,
        ore: u16,
        ammo: u16,
    },
    /// Remove every unit of a team (debug).
    KillTeam(Team),
    /// Build a structure. Walls run from `a` to `b`; other kinds stand at
    /// `a` facing `yaw`. Invalid placements are ignored.
    Place {
        kind: StructKind,
        a: V2,
        b: V2,
        yaw: f32,
    },
    /// Place a blueprint's pieces turned `turns` quarter turns, anchored at
    /// `at` (see `blueprint`).
    Stamp {
        pieces: Vec<crate::blueprint::Piece>,
        at: V2,
        turns: u8,
    },
    /// Remove a structure by id.
    Demolish(u32),
    /// The milestone 2 test base around the Core: a wall ring with guns.
    Fortress,
    /// The milestone 6 test line toward the nearest nest: machine guns, and
    /// with `true` also lancers, arc projectors and a heavy cannon. All
    /// built; guns never run dry.
    TestLine(bool),
    /// Milestone 7 test: one built gun of a kind 20 m from the Core toward
    /// the nearest nest, loaded with `ammo`; guns never run dry.
    TestGun(crate::structures::StructKind, crate::weapons::Ammo),
    /// Leave a won battle: the quota is taken and the rest is kept (see
    /// `World::leave`). Ignored while the player may not leave.
    Leave,
    /// Land the colony at a site (index into the map's sites).
    Land(usize),
    /// Debug mode: endless resources and instant construction.
    Debug(bool),
    /// Add a unit to a factory's queue.
    QueueUnit {
        factory: u32,
        kind: UnitKind,
    },
    /// Remove the last unit from a factory's queue.
    CancelUnit(u32),
    /// Turn scheduled enemy spawning (trickle and waves) on or off.
    SetSpawning(bool),
    /// Launch a wave of this many units now, split over the spawn nodes.
    Wave(u32),
    /// Move every spawn node's next scheduled wave to this many seconds
    /// from now (testing).
    WaveIn(f32),
    /// Spawning grows by `factor` every `every_s` seconds; 0 turns it off.
    Escalation {
        every_s: f32,
        factor: f32,
    },
    /// Use these wave curves from now on (their time counts from when
    /// spawning started); `None` goes back to the scripted waves.
    WavePlan(Option<crate::waves::WavePlan>),
    /// Makes the Hive change its attack now (see `tactics`).
    Tactic(crate::tactics::Tactic),
    /// How strongly the sentry adjusts wave sizes.
    Difficulty(crate::sentry::Difficulty),
}

impl Command {
    /// The structure it changes, if it is about one.
    pub fn structure(&self) -> Option<u32> {
        match *self {
            Command::SetAmmo { id, .. }
            | Command::Upgrade { id, .. }
            | Command::CancelUpgrade(id)
            | Command::Barrage { id, .. }
            | Command::FireOrder { id, .. }
            | Command::FocusAt { id, .. }
            | Command::HubRule { id, .. }
            | Command::BeltFilter { id, .. }
            | Command::DepotTarget { id, .. }
            | Command::Demolish(id)
            | Command::QueueUnit { factory: id, .. }
            | Command::CancelUnit(id) => Some(id),
            _ => None,
        }
    }
}
