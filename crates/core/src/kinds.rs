//! Unit kinds and their base stats.
//!
//! Milestone 0 keeps the numbers in code. From milestone 2 they move to the
//! hot-reloadable tuning file in `data/`.

/// Which side a unit fights for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Team {
    Colony = 0,
    Hive = 1,
}

/// Every kind of mobile unit. Structures are a separate system (milestone 2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum UnitKind {
    /// Hive melee drone: tiny, fast, arrives in thousands.
    Drone = 0,
    /// Colony walker: medium mobile combat unit.
    Walker = 1,
    /// Human crew member.
    Crew = 2,
}

impl UnitKind {
    pub const ALL: [UnitKind; 3] = [UnitKind::Drone, UnitKind::Walker, UnitKind::Crew];
    pub const COUNT: usize = Self::ALL.len();

    pub fn from_u8(v: u8) -> Option<UnitKind> {
        Self::ALL.get(v as usize).copied()
    }

    pub fn from_name(name: &str) -> Option<UnitKind> {
        Self::ALL.iter().copied().find(|k| k.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            UnitKind::Drone => "drone",
            UnitKind::Walker => "walker",
            UnitKind::Crew => "crew",
        }
    }

    pub fn stats(self) -> &'static KindStats {
        &STATS[self as usize]
    }
}

/// Base stats shared by every unit of a kind.
#[derive(Clone, Debug)]
pub struct KindStats {
    pub team: Team,
    /// Meters per second.
    pub speed: f32,
    /// Collision and separation radius, meters.
    pub radius: f32,
    /// Radians per second.
    pub turn_rate: f32,
    pub max_hp: f32,
}

const STATS: [KindStats; UnitKind::COUNT] = [
    KindStats {
        team: Team::Hive,
        speed: 6.0,
        radius: 0.45,
        turn_rate: 10.0,
        max_hp: 20.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 3.5,
        radius: 1.6,
        turn_rate: 3.0,
        max_hp: 600.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 2.5,
        radius: 0.4,
        turn_rate: 8.0,
        max_hp: 40.0,
    },
];
