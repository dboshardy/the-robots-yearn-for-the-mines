//! Unit kinds and their base stats.
//!
//! Numbers live in code for now; they move to a tuning file later.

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
    /// Builder bot from the robotics factory: builds and repairs.
    Bot = 3,
    /// Fast unarmed rover.
    Scout = 4,
    /// Treaded light anti-swarm unit with a scatter gun.
    AntiSwarm = 5,
    /// Heavy walker from the large factory.
    HeavyWalker = 6,
}

impl UnitKind {
    pub const ALL: [UnitKind; 7] = [
        UnitKind::Drone,
        UnitKind::Walker,
        UnitKind::Crew,
        UnitKind::Bot,
        UnitKind::Scout,
        UnitKind::AntiSwarm,
        UnitKind::HeavyWalker,
    ];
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
            UnitKind::Bot => "builder_bot",
            UnitKind::Scout => "scout",
            UnitKind::AntiSwarm => "anti_swarm",
            UnitKind::HeavyWalker => "heavy_walker",
        }
    }

    /// The weapon every unit of this kind carries, if any.
    pub fn weapon(self) -> Option<crate::weapons::WeaponKind> {
        use crate::weapons::WeaponKind;
        match self {
            UnitKind::Drone => Some(WeaponKind::Claws),
            UnitKind::Walker => Some(WeaponKind::WalkerGun),
            UnitKind::Crew => Some(WeaponKind::Rifle),
            UnitKind::Bot | UnitKind::Scout => None,
            UnitKind::AntiSwarm => Some(WeaponKind::Scatter),
            UnitKind::HeavyWalker => Some(WeaponKind::Lance),
        }
    }

    /// Rounds a unit carries, for units that draw ammunition; crew rifles
    /// never run dry.
    pub fn magazine(self) -> Option<f32> {
        match self {
            UnitKind::Walker => Some(120.0),
            UnitKind::AntiSwarm => Some(240.0),
            UnitKind::HeavyWalker => Some(60.0),
            _ => None,
        }
    }

    /// Ore, crystals and seconds to build one at a factory.
    pub fn build_cost(self) -> (f32, f32, f32) {
        match self {
            UnitKind::Bot => (60.0, 0.0, 10.0),
            UnitKind::Scout => (50.0, 0.0, 8.0),
            UnitKind::AntiSwarm => (90.0, 0.0, 12.0),
            UnitKind::Walker => (200.0, 0.0, 20.0),
            UnitKind::HeavyWalker => (400.0, 80.0, 30.0),
            _ => (0.0, 0.0, 0.0),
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
    KindStats {
        team: Team::Colony,
        speed: 4.0,
        radius: 0.5,
        turn_rate: 8.0,
        max_hp: 80.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 9.0,
        radius: 0.7,
        turn_rate: 8.0,
        max_hp: 120.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 3.0,
        radius: 1.1,
        turn_rate: 4.0,
        max_hp: 350.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 2.5,
        radius: 2.2,
        turn_rate: 2.0,
        max_hp: 1500.0,
    },
];
