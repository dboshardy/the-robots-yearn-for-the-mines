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
    /// Give every listed unit the same order. Dead ids are ignored.
    Order { units: Vec<UnitId>, order: Order },
    /// Remove every unit of a team (debug).
    KillTeam(Team),
}
