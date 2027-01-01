//! Unit kinds and their base stats.
//!
//! The numbers here are defaults; the tuning file can change them (see
//! [`crate::tuning`]).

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
    /// Hive breacher: runs at the nearest wall section and explodes on it.
    Breacher = 7,
    /// Hive warrior: commands nearby drones; spits and claws.
    Warrior = 8,
    /// Hive tunneler: digs under the defenses and surfaces with a group.
    Tunneler = 9,
    /// Hive nest: a spawn node on the map. It never moves; destroying it
    /// stops its spawning (see `World::nests`).
    Nest = 10,
    /// Ascendant strider: a tall shielded walker with a laser.
    Strider = 11,
    /// Ascendant colossus: a huge shielded walker with an energy cannon.
    Colossus = 12,
    /// Ascendant spawn structure: its waves walk out of it.
    Gate = 13,
}

/// Which enemy race a kind belongs to; Colony kinds have none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Race {
    Colony,
    Hive,
    Ascendant,
}

/// The races a map's enemy can be.
pub const ALIENS: [Race; 2] = [Race::Hive, Race::Ascendant];

impl Race {
    pub fn key(self) -> &'static str {
        match self {
            Race::Colony => "colony",
            Race::Hive => "hive",
            Race::Ascendant => "ascendant",
        }
    }

    /// The enemy race of a key; the Colony is none.
    pub fn alien_from_key(key: &str) -> Option<Race> {
        ALIENS.into_iter().find(|r| r.key() == key)
    }

    /// The enemy on a map whose mission file names none: even odds.
    pub fn alien_from_seed(seed: u64) -> Race {
        ALIENS[(crate::math::mix64(seed ^ 0xa11e) >> 32) as usize % ALIENS.len()]
    }

    /// The unit its waves are counted in.
    pub fn lead(self) -> UnitKind {
        match self {
            Race::Ascendant => UnitKind::Strider,
            _ => UnitKind::Drone,
        }
    }

    /// The structure its waves come from.
    pub fn nest(self) -> UnitKind {
        match self {
            Race::Ascendant => UnitKind::Gate,
            _ => UnitKind::Nest,
        }
    }
}

impl UnitKind {
    pub const ALL: [UnitKind; 14] = [
        UnitKind::Drone,
        UnitKind::Walker,
        UnitKind::Crew,
        UnitKind::Bot,
        UnitKind::Scout,
        UnitKind::AntiSwarm,
        UnitKind::HeavyWalker,
        UnitKind::Breacher,
        UnitKind::Warrior,
        UnitKind::Tunneler,
        UnitKind::Nest,
        UnitKind::Strider,
        UnitKind::Colossus,
        UnitKind::Gate,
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
            UnitKind::Breacher => "breacher",
            UnitKind::Warrior => "warrior",
            UnitKind::Tunneler => "tunneler",
            UnitKind::Nest => "nest",
            UnitKind::Strider => "strider",
            UnitKind::Colossus => "colossus",
            UnitKind::Gate => "gate",
        }
    }

    /// The weapon every unit of this kind carries, if any.
    pub fn weapon(self) -> Option<crate::weapons::WeaponKind> {
        use crate::weapons::WeaponKind;
        match self {
            UnitKind::Drone | UnitKind::Warrior | UnitKind::Tunneler => Some(WeaponKind::Claws),
            UnitKind::Breacher | UnitKind::Nest | UnitKind::Gate => None,
            UnitKind::Walker => Some(WeaponKind::WalkerGun),
            UnitKind::Crew => Some(WeaponKind::Rifle),
            UnitKind::Bot | UnitKind::Scout => None,
            UnitKind::AntiSwarm => Some(WeaponKind::Scatter),
            UnitKind::HeavyWalker => Some(WeaponKind::Lance),
            UnitKind::Strider => Some(WeaponKind::Laser),
            UnitKind::Colossus => Some(WeaponKind::EnergyCannon),
        }
    }

    /// Rounds a unit carries, for units that draw ammunition; crew rifles
    /// never run dry.
    pub fn magazine(self) -> Option<f32> {
        let m = crate::tuning::get().magazine[self as usize];
        (m > 0.0).then_some(m)
    }

    pub(crate) fn default_magazine(self) -> Option<f32> {
        match self {
            UnitKind::Walker => Some(120.0),
            UnitKind::AntiSwarm => Some(240.0),
            UnitKind::HeavyWalker => Some(60.0),
            _ => None,
        }
    }

    /// Ore, crystals and seconds to build one at a factory.
    pub fn build_cost(self) -> (f32, f32, f32) {
        crate::tuning::get().unit_cost[self as usize]
    }

    pub(crate) fn default_build_cost(self) -> (f32, f32, f32) {
        match self {
            UnitKind::Bot => (60.0, 0.0, 10.0),
            UnitKind::Scout => (80.0, 10.0, 10.0),
            UnitKind::AntiSwarm => (180.0, 15.0, 18.0),
            UnitKind::Walker => (400.0, 50.0, 30.0),
            UnitKind::HeavyWalker => (800.0, 150.0, 45.0),
            _ => (0.0, 0.0, 0.0),
        }
    }

    /// Damage per claw strike, for Hive kinds that claw.
    pub fn claw_damage(self) -> f32 {
        let base = crate::weapons::WeaponKind::Claws.stats().damage;
        match self {
            UnitKind::Warrior => base * 3.0,
            UnitKind::Tunneler => base * 2.0,
            _ => base,
        }
    }

    pub fn is_hive(self) -> bool {
        self.stats().team == Team::Hive
    }

    pub fn race(self) -> Race {
        match self {
            k if k.is_ascendant() => Race::Ascendant,
            k if k.is_hive() => Race::Hive,
            _ => Race::Colony,
        }
    }

    /// Ascendant kinds: shielded, fire from range (see `World::ascendant_fire`).
    pub fn is_ascendant(self) -> bool {
        matches!(
            self,
            UnitKind::Strider | UnitKind::Colossus | UnitKind::Gate
        )
    }

    /// Fixed structures waves come from: Hive nests and Ascendant gates.
    pub fn is_nest(self) -> bool {
        matches!(self, UnitKind::Nest | UnitKind::Gate)
    }

    pub fn stats(self) -> &'static KindStats {
        &crate::tuning::get().units[self as usize]
    }
}

/// Base stats shared by every unit of a kind.
#[derive(Clone, Debug, PartialEq)]
pub struct KindStats {
    pub team: Team,
    /// Meters per second.
    pub speed: f32,
    /// Collision and separation radius, meters.
    pub radius: f32,
    /// Radians per second.
    pub turn_rate: f32,
    pub max_hp: f32,
    /// Damage taken off each hit to the hull, after shields (see `World::hurt`).
    pub armor: f32,
    /// Shield points, and their regeneration per second once the unit has
    /// not been hit for `SHIELD_WAIT_S`.
    pub shield: f32,
    pub shield_regen: f32,
}

pub(crate) const DEFAULT_STATS: [KindStats; UnitKind::COUNT] = [
    KindStats {
        team: Team::Hive,
        speed: 6.0,
        radius: 0.45,
        turn_rate: 10.0,
        max_hp: 20.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 3.5,
        radius: 1.6,
        turn_rate: 3.0,
        max_hp: 600.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 2.5,
        radius: 0.4,
        turn_rate: 8.0,
        max_hp: 40.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 4.0,
        radius: 0.5,
        turn_rate: 8.0,
        max_hp: 80.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 9.0,
        radius: 0.7,
        turn_rate: 8.0,
        max_hp: 120.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 3.0,
        radius: 1.1,
        turn_rate: 4.0,
        max_hp: 350.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    KindStats {
        team: Team::Colony,
        speed: 2.5,
        radius: 2.2,
        turn_rate: 2.0,
        max_hp: 1500.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    // Breacher: a swollen drone, quick, fragile.
    KindStats {
        team: Team::Hive,
        speed: 5.0,
        radius: 0.8,
        turn_rate: 8.0,
        max_hp: 70.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    // Warrior: big, slower than drones; the horde around it keeps its pace.
    KindStats {
        team: Team::Hive,
        speed: 4.2,
        radius: 1.2,
        turn_rate: 5.0,
        max_hp: 500.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    // Tunneler: armored digger.
    KindStats {
        team: Team::Hive,
        speed: 3.5,
        radius: 1.1,
        turn_rate: 4.0,
        max_hp: 300.0,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    // Nest: a fixed Hive spawn node. The radius is the largest the
    // separation grid allows; the model is drawn wider.
    KindStats {
        team: Team::Hive,
        speed: 0.0,
        radius: 2.2,
        turn_rate: 0.0,
        max_hp: NEST_HP,
        armor: 0.0,
        shield: 0.0,
        shield_regen: 0.0,
    },
    // Strider: tall, armored, shielded; stops to fire its laser.
    KindStats {
        team: Team::Hive,
        speed: 3.0,
        radius: 1.6,
        turn_rate: 3.0,
        max_hp: 900.0,
        armor: 9.0,
        shield: 500.0,
        shield_regen: 25.0,
    },
    // Colossus: the largest walker the separation grid allows.
    KindStats {
        team: Team::Hive,
        speed: 2.0,
        radius: 2.2,
        turn_rate: 1.5,
        max_hp: 3200.0,
        armor: 16.0,
        shield: 1500.0,
        shield_regen: 60.0,
    },
    // Gate: a fixed Ascendant spawn node, armored and shielded.
    KindStats {
        team: Team::Hive,
        speed: 0.0,
        radius: 2.2,
        turn_rate: 0.0,
        max_hp: 4000.0,
        armor: 9.0,
        shield: 2000.0,
        shield_regen: 25.0,
    },
];

/// Seconds without a hit before a shield regenerates.
pub const SHIELD_WAIT_S: f32 = 3.0;

/// Hit points of a Hive nest.
pub const NEST_HP: f32 = 6000.0;
