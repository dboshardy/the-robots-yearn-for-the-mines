//! Weapons: stats, and the projectiles they fire.
//!
//! Defenses and Colony units carry a weapon. A shot is a projectile in the
//! core with a flight time; damage lands when it arrives. Hit shapes:
//! the machine gun sweeps (its next target is the nearest one beside its aim), the autocannon
//! hits one target hard, the mortar splashes an area after an arcing flight.

use crate::math::V2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum WeaponKind {
    MachineGun = 0,
    Autocannon = 1,
    Mortar = 2,
    /// Walker main gun: a lighter autocannon.
    WalkerGun = 3,
    /// Crew rifle.
    Rifle = 4,
    /// Hive drone claws (melee; no projectile).
    Claws = 5,
    /// Light anti-swarm unit: short-range scatter gun, small splash.
    Scatter = 6,
    /// Heavy walker: slow, very heavy round.
    Lance = 7,
    /// Wall add-ons. They fire no projectile; these name the cause of
    /// death for effects.
    Claymore = 8,
    Betty = 9,
    Shock = 10,
    Wire = 11,
    /// Hive warrior: acid spit at Colony units and structures.
    Spit = 12,
    /// A breacher going off on a wall.
    Burst = 13,
    /// A buried mine in a mine field (see `upgrades::traps_step`).
    Mine = 14,
    /// Ascendant strider: a beam that hits at once.
    Laser = 15,
    /// Ascendant colossus: a slow, heavy energy bolt with a small splash.
    EnergyCannon = 16,
    /// Colony lancer: a long-range energy beam, one target, high damage.
    Lancer = 17,
    /// Colony arc projector: short-range energy arc that splashes.
    ArcProjector = 18,
    /// Colony heavy cannon: very heavy kinetic shell, small splash.
    HeavyCannon = 19,
    /// Laser mine field: a beam up at one target.
    LaserMine = 20,
    /// Electric mine field: an arc through everything close.
    ArcMine = 21,
    /// Colony Gatling gun: a rotary cluster, very high rate, sweeps.
    Gatling = 22,
    /// Colony flamethrower: a burning stream that hits everything along it
    /// and sets it alight (see `fire`).
    Flame = 23,
    /// Burning (see `fire`). No projectile; names the cause of death.
    Fire = 24,
    /// An exploding round going off (exploding ammunition). No projectile;
    /// names the cause of death.
    Blast = 25,
}

/// Ammunition a kinetic gun can load (see [`Ammo::fits`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Ammo {
    #[default]
    Standard = 0,
    /// Two rounds on a chain: also cuts through the next units behind the
    /// one struck.
    Chain = 1,
    /// Bursts on impact: less on the target, a small blast around it.
    Exploding = 2,
    /// Less on the target, but sets it and those beside it alight.
    Incendiary = 3,
}

impl Ammo {
    pub const ALL: [Ammo; 4] = [
        Ammo::Standard,
        Ammo::Chain,
        Ammo::Exploding,
        Ammo::Incendiary,
    ];

    pub fn from_u8(v: u8) -> Option<Ammo> {
        Self::ALL.get(v as usize).copied()
    }

    pub fn name(self) -> &'static str {
        match self {
            Ammo::Standard => "standard",
            Ammo::Chain => "chain shot",
            Ammo::Exploding => "exploding shot",
            Ammo::Incendiary => "incendiary",
        }
    }

    /// Guns that can load other ammunition than standard.
    pub fn fits(weapon: WeaponKind) -> bool {
        matches!(
            weapon,
            WeaponKind::MachineGun | WeaponKind::Gatling | WeaponKind::Autocannon
        )
    }

    /// Rounds used per shot, relative to standard.
    pub fn cost(self) -> f32 {
        match self {
            Ammo::Standard => 1.0,
            _ => 1.5,
        }
    }
}

/// Chain shot: damage share to the target, and to each unit behind it,
/// up to `CHAIN_EXTRA` units within `CHAIN_REACH` meters past the target.
pub const CHAIN_HIT: f32 = 0.9;
pub const CHAIN_BEHIND: f32 = 0.6;
pub const CHAIN_EXTRA: usize = 2;
pub const CHAIN_REACH: f32 = 2.5;
/// Exploding shot: damage share to the target, and to the rest within
/// the splash of [`WeaponKind::Blast`].
pub const BLAST_HIT: f32 = 0.8;
pub const BLAST_AROUND: f32 = 0.5;
/// Incendiary: damage share to the target; Hive units within
/// `INCENDIARY_RADIUS` meters of the impact catch fire.
pub const INCENDIARY_HIT: f32 = 0.7;
pub const INCENDIARY_RADIUS: f32 = 1.2;
/// Flamethrower: the stream reaches this far past its aim point and burns
/// everything within `FLAME_WIDTH` meters of its line.
pub const FLAME_PAST: f32 = 3.0;
pub const FLAME_WIDTH: f32 = 1.4;

/// How a weapon's damage meets shields and armor (see `World::hurt`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageClass {
    /// Many small rounds: barely touch shields, stopped by armor.
    Light,
    /// Few big rounds or blasts: full damage to shields, beat armor.
    Heavy,
    /// Energy: tear shields down fast.
    Energy,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeaponStats {
    /// Meters.
    pub range: f32,
    /// Targets closer than this cannot be hit (mortar).
    pub min_range: f32,
    /// Rounds per second.
    pub rate: f32,
    /// Damage per round to the struck target.
    pub damage: f32,
    /// Splash radius at the impact point; 0 for none.
    pub splash: f32,
    /// Meters per second, or 0 for a fixed `flight` time (arcing shells).
    pub speed: f32,
    /// Flight time for arcing shells, seconds.
    pub flight: f32,
    /// How fast the gun turns, radians per second.
    pub turn_rate: f32,
    /// When its target dies, the gun takes the nearest target within this
    /// angle of its current aim (radians) before any other, so it walks
    /// across a crowd. 0: the nearest target anywhere.
    pub sweep: f32,
}

impl WeaponKind {
    pub const COUNT: usize = 26;

    pub const ALL: [WeaponKind; WeaponKind::COUNT] = [
        WeaponKind::MachineGun,
        WeaponKind::Autocannon,
        WeaponKind::Mortar,
        WeaponKind::WalkerGun,
        WeaponKind::Rifle,
        WeaponKind::Claws,
        WeaponKind::Scatter,
        WeaponKind::Lance,
        WeaponKind::Claymore,
        WeaponKind::Betty,
        WeaponKind::Shock,
        WeaponKind::Wire,
        WeaponKind::Spit,
        WeaponKind::Burst,
        WeaponKind::Mine,
        WeaponKind::Laser,
        WeaponKind::EnergyCannon,
        WeaponKind::Lancer,
        WeaponKind::ArcProjector,
        WeaponKind::HeavyCannon,
        WeaponKind::LaserMine,
        WeaponKind::ArcMine,
        WeaponKind::Gatling,
        WeaponKind::Flame,
        WeaponKind::Fire,
        WeaponKind::Blast,
    ];

    /// Name in the tuning file: [`Self::name`] with underscores.
    pub fn key(self) -> String {
        self.name().replace(' ', "_")
    }

    pub fn from_u8(v: u8) -> Option<WeaponKind> {
        use WeaponKind::*;
        [
            MachineGun,
            Autocannon,
            Mortar,
            WalkerGun,
            Rifle,
            Claws,
            Scatter,
            Lance,
            Claymore,
            Betty,
            Shock,
            Wire,
            Spit,
            Burst,
            Mine,
            Laser,
            EnergyCannon,
            Lancer,
            ArcProjector,
            HeavyCannon,
            LaserMine,
            ArcMine,
            Gatling,
            Flame,
            Fire,
            Blast,
        ]
        .get(v as usize)
        .copied()
    }

    /// Name for reports.
    pub fn name(self) -> &'static str {
        use WeaponKind::*;
        match self {
            MachineGun => "machine gun",
            Autocannon => "autocannon",
            Mortar => "mortar",
            WalkerGun => "walker gun",
            Rifle => "crew rifle",
            Claws => "Hive claws",
            Scatter => "scatter gun",
            Lance => "lance",
            Claymore => "claymore",
            Betty => "bouncing betty",
            Shock => "electrified wall",
            Wire => "concertina wire",
            Spit => "warrior spit",
            Burst => "breacher blast",
            Mine => "mine field",
            Laser => "strider laser",
            EnergyCannon => "colossus cannon",
            Lancer => "lancer",
            ArcProjector => "arc projector",
            HeavyCannon => "heavy cannon",
            LaserMine => "laser mine",
            ArcMine => "electric mine",
            Gatling => "Gatling gun",
            Flame => "flamethrower",
            Fire => "fire",
            Blast => "exploding shot",
        }
    }

    pub fn class(self) -> DamageClass {
        use WeaponKind::*;
        match self {
            MachineGun | WalkerGun | Rifle | Claws | Scatter | Wire | Claymore | Betty | Spit
            | Gatling | Flame | Fire | Blast => DamageClass::Light,
            Autocannon | Mortar | Lance | Burst | Mine | HeavyCannon => DamageClass::Heavy,
            Shock | Laser | EnergyCannon | Lancer | ArcProjector | LaserMine | ArcMine => {
                DamageClass::Energy
            }
        }
    }

    /// The size of hole a hit leaves on a unit: 0 none (fire, wire), 1 small
    /// (rifle and machine-gun calibers), 2 medium (autocannon class), 3 large
    /// (shells and charges).
    pub fn wound_size(self) -> u16 {
        use WeaponKind::*;
        match self {
            Fire | Flame | Wire => 0,
            MachineGun | Gatling | Rifle | Claws | Scatter | Claymore | Betty | Spit | Shock
            | Laser | ArcProjector | LaserMine | ArcMine => 1,
            Autocannon | WalkerGun | Blast | Lancer | EnergyCannon => 2,
            Mortar | Lance | Burst | Mine | HeavyCannon => 3,
        }
    }

    /// Fired by the enemy side: it hurts Colony units and structures.
    pub fn hostile(self) -> bool {
        matches!(
            self,
            WeaponKind::Claws
                | WeaponKind::Spit
                | WeaponKind::Burst
                | WeaponKind::Laser
                | WeaponKind::EnergyCannon
        )
    }

    pub fn stats(self) -> &'static WeaponStats {
        &crate::tuning::get().weapons[self as usize]
    }
}

pub(crate) const DEFAULT_STATS: [WeaponStats; WeaponKind::COUNT] = [
    // Machine gun: sweep, very high rate, low per hit.
    WeaponStats {
        range: 32.0,
        min_range: 0.0,
        rate: 15.0,
        damage: 10.0,
        splash: 0.0,
        speed: 260.0,
        flight: 0.0,
        turn_rate: 4.0,
        sweep: 0.35,
    },
    // Autocannon: single target, medium rate, high per hit.
    WeaponStats {
        range: 38.0,
        min_range: 0.0,
        rate: 2.5,
        damage: 60.0,
        splash: 0.0,
        speed: 140.0,
        flight: 0.0,
        turn_rate: 2.5,
        sweep: 0.0,
    },
    // Mortar: arcing, splash, minimum range.
    WeaponStats {
        range: 64.0,
        min_range: 12.0,
        rate: 0.33,
        damage: 25.0,
        splash: 2.5,
        speed: 0.0,
        flight: 1.6,
        turn_rate: 1.5,
        sweep: 0.0,
    },
    WeaponStats {
        range: 26.0,
        min_range: 0.0,
        rate: 1.5,
        damage: 40.0,
        splash: 0.0,
        speed: 120.0,
        flight: 0.0,
        turn_rate: 3.0,
        sweep: 0.0,
    },
    WeaponStats {
        range: 16.0,
        min_range: 0.0,
        rate: 2.0,
        damage: 8.0,
        splash: 0.0,
        speed: 200.0,
        flight: 0.0,
        turn_rate: 6.0,
        sweep: 0.0,
    },
    // Claws: reach is the drone radius plus this range.
    WeaponStats {
        range: 0.7,
        min_range: 0.0,
        rate: 1.0,
        damage: 6.0,
        splash: 0.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 10.0,
        sweep: 0.0,
    },
    // Scatter: line across, short range; each shot bursts over a small area.
    WeaponStats {
        range: 16.0,
        min_range: 0.0,
        rate: 3.0,
        damage: 16.0,
        splash: 1.8,
        speed: 150.0,
        flight: 0.0,
        turn_rate: 5.0,
        sweep: 0.3,
    },
    // Lance: heavy walker; one very heavy round.
    WeaponStats {
        range: 42.0,
        min_range: 0.0,
        rate: 0.5,
        damage: 260.0,
        splash: 1.2,
        speed: 180.0,
        flight: 0.0,
        turn_rate: 1.5,
        sweep: 0.0,
    },
    // Claymore: cone outward from the wall (see `addons`).
    WeaponStats {
        range: 12.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 90.0,
        splash: 0.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Bouncing betty: splash around the mine.
    WeaponStats {
        range: 4.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 70.0,
        splash: 5.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Shock: electrified wall, per strike on it.
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 8.0,
        splash: 0.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Wire: concertina, damage per second while crossing.
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 3.0,
        splash: 0.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Spit: warrior's ranged attack, a slow glob.
    WeaponStats {
        range: 18.0,
        min_range: 0.0,
        rate: 0.6,
        damage: 30.0,
        splash: 0.0,
        speed: 35.0,
        flight: 0.0,
        turn_rate: 5.0,
        sweep: 0.0,
    },
    // Burst: breacher explosion (see `hive`).
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 1000.0,
        splash: 4.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Mine: buried charge, splash around it.
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 150.0,
        splash: 4.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Laser: strider beam; arrives almost at once.
    WeaponStats {
        range: 30.0,
        min_range: 0.0,
        rate: 1.5,
        damage: 45.0,
        splash: 0.0,
        speed: 900.0,
        flight: 0.0,
        turn_rate: 3.0,
        sweep: 0.0,
    },
    // Energy cannon: colossus bolt, slow, splashes.
    WeaponStats {
        range: 40.0,
        min_range: 0.0,
        rate: 0.4,
        damage: 260.0,
        splash: 3.0,
        speed: 45.0,
        flight: 0.0,
        turn_rate: 1.5,
        sweep: 0.0,
    },
    // Lancer: long beam, one target.
    WeaponStats {
        range: 44.0,
        min_range: 0.0,
        rate: 0.8,
        damage: 160.0,
        splash: 0.0,
        speed: 900.0,
        flight: 0.0,
        turn_rate: 2.0,
        sweep: 0.0,
    },
    // Arc projector: shorter arc that splashes over a group; just outreaches
    // a strider's laser.
    WeaponStats {
        range: 32.0,
        min_range: 0.0,
        rate: 1.2,
        damage: 55.0,
        splash: 4.0,
        speed: 900.0,
        flight: 0.0,
        turn_rate: 3.0,
        sweep: 0.0,
    },
    // Heavy cannon: slow, very heavy shell.
    WeaponStats {
        range: 50.0,
        min_range: 6.0,
        rate: 0.3,
        damage: 450.0,
        splash: 2.5,
        speed: 110.0,
        flight: 0.0,
        turn_rate: 1.2,
        sweep: 0.0,
    },
    // Laser mine: a beam up at one target over the mine.
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 400.0,
        splash: 0.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Electric mine: an arc through everything close.
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 90.0,
        splash: 6.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Gatling gun: sweeps like the machine gun, a round every tick, each
    // enough for a drone; a little shorter range.
    WeaponStats {
        range: 30.0,
        min_range: 0.0,
        rate: 20.0,
        damage: 20.0,
        splash: 0.0,
        speed: 260.0,
        flight: 0.0,
        turn_rate: 3.5,
        sweep: 0.45,
    },
    // Flamethrower: a short burning stream (see FLAME_PAST, FLAME_WIDTH).
    WeaponStats {
        range: 16.0,
        min_range: 0.0,
        rate: 4.0,
        damage: 6.0,
        splash: 0.0,
        speed: 32.0,
        flight: 0.0,
        turn_rate: 2.5,
        sweep: 0.0,
    },
    // Fire: damage per second while burning (see `fire`).
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 10.0,
        splash: 0.0,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
    // Exploding shot: blast radius (damage comes from the gun; see
    // BLAST_HIT, BLAST_AROUND).
    WeaponStats {
        range: 0.0,
        min_range: 0.0,
        rate: 0.0,
        damage: 0.0,
        splash: 1.8,
        speed: 0.0,
        flight: 0.0,
        turn_rate: 0.0,
        sweep: 0.0,
    },
];

/// A round in flight. Damage lands on arrival.
#[derive(Clone, Copy, Debug)]
pub struct Projectile {
    pub weapon: WeaponKind,
    pub from: V2,
    /// Height the round left the muzzle at.
    pub from_y: f32,
    /// Where it lands.
    pub to: V2,
    /// Struck unit (id bits), for direct-hit weapons. 0: none.
    pub target: u64,
    /// Struck structure id + 1. 0: none.
    pub structure: u32,
    /// Who fired it (see `Units::side`). It never hurts its own side.
    pub side: u8,
    /// Seconds in flight so far, and in total.
    pub t: f32,
    pub flight: f32,
    /// Damage it deals (the weapon's, with upgrades and research).
    pub damage: f32,
    /// Loaded ammunition (standard for all but guns that take others).
    pub ammo: Ammo,
}

impl Projectile {
    /// Position along the flight path (x, height, z) at its current time.
    /// Arcing shells follow a parabola.
    pub fn at(&self, ground_y: f32) -> [f32; 3] {
        let f = (self.t / self.flight).clamp(0.0, 1.0);
        let p = self.from.lerp(self.to, f);
        let y0 = self.from_y + (ground_y - self.from_y) * f;
        let arc = if self.weapon.stats().speed == 0.0 {
            4.0 * f * (1.0 - f) * self.from.dist(self.to) * 0.45
        } else {
            0.0
        };
        [p.x, y0 + arc, p.y]
    }
}
