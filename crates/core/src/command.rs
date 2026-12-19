//! Commands from the player or the debug console. Applied at the start of a
//! tick, in the order they were sent.

use crate::kinds::{Team, UnitKind};
use crate::math::V2;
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
    HoldHere { units: Vec<UnitId>, leash: f32 },
    /// Remove every unit of a team (debug).
    KillTeam(Team),
    /// Turn scheduled enemy spawning (trickle and waves) on or off.
    SetSpawning(bool),
    /// Launch a wave of this many units now, split over the spawn nodes.
    Wave(u32),
}
