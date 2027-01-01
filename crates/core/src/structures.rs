//! Structures: the Core, walls, guns and buildings.
//!
//! Every structure covers a set of navigation cells. Colony units cannot
//! walk through them; the Hive's flow field treats them as passable at a high
//! cost, so drones go around through gaps when a gap is near and break
//! through when it is not. Guns can stand on wall cells: they take those
//! cells over and sit on top of the wall.

use crate::math::V2;
use crate::terrain::Terrain;
use crate::weapons::WeaponKind;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum StructKind {
    #[default]
    Core = 0,
    Wall = 1,
    MachineGun = 2,
    Autocannon = 3,
    Mortar = 4,
    DrillLarge = 5,
    MunitionsPlant = 6,
    Factory = 7,
    Conveyor = 8,
    Hub = 9,
    DrillSmall = 10,
    CrystalDrill = 11,
    Depot = 12,
    FactoryMedium = 13,
    FactoryLarge = 14,
    /// Detects Hive tunnels in range and predicts their exits (see `hive`).
    Seismic = 15,
    /// A dug line the Hive must climb through (see [`TRENCH_SLOW_SMALL`]);
    /// Colony units in it take less damage.
    Trench = 16,
    /// A rectangle of buried mines that go off under the Hive.
    MineField = 17,
    /// Energy turret: a long beam that breaks Ascendant shields. Needs no
    /// ammunition; costs crystals to build.
    Lancer = 18,
    /// Energy turret: short-range arcs that jump over a group.
    ArcProjector = 19,
    /// A slow, long gun with heavy shells; fed by conveyor like the others.
    HeavyCannon = 20,
    /// A mine field of buried emitters that fire a beam up into what passes.
    LaserField = 21,
    /// A mine field of charges that discharge over a wide circle.
    ArcField = 22,
    /// Rotary-barrel gun: a faster machine gun, fed by conveyor.
    Gatling = 23,
    /// Short-range burning stream that sets the swarm alight; fuel comes as
    /// ammunition.
    Flamethrower = 24,
    /// Generators (see `power`): the kind a landing site suits.
    Reactor = 25,
    SolarArray = 26,
    WindTurbine = 27,
}

impl StructKind {
    pub const ALL: [StructKind; 28] = [
        StructKind::Core,
        StructKind::Wall,
        StructKind::MachineGun,
        StructKind::Autocannon,
        StructKind::Mortar,
        StructKind::DrillLarge,
        StructKind::MunitionsPlant,
        StructKind::Factory,
        StructKind::Conveyor,
        StructKind::Hub,
        StructKind::DrillSmall,
        StructKind::CrystalDrill,
        StructKind::Depot,
        StructKind::FactoryMedium,
        StructKind::FactoryLarge,
        StructKind::Seismic,
        StructKind::Trench,
        StructKind::MineField,
        StructKind::Lancer,
        StructKind::ArcProjector,
        StructKind::HeavyCannon,
        StructKind::LaserField,
        StructKind::ArcField,
        StructKind::Gatling,
        StructKind::Flamethrower,
        StructKind::Reactor,
        StructKind::SolarArray,
        StructKind::WindTurbine,
    ];

    pub fn from_u8(v: u8) -> Option<StructKind> {
        Self::ALL.get(v as usize).copied()
    }

    pub fn from_name(name: &str) -> Option<StructKind> {
        Self::ALL.iter().copied().find(|k| k.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            StructKind::Core => "core",
            StructKind::Wall => "wall",
            StructKind::MachineGun => "machine_gun",
            StructKind::Autocannon => "autocannon",
            StructKind::Mortar => "mortar",
            StructKind::DrillLarge => "drill_large",
            StructKind::MunitionsPlant => "munitions_plant",
            StructKind::Factory => "factory_small",
            StructKind::Conveyor => "conveyor",
            StructKind::Hub => "hub",
            StructKind::DrillSmall => "drill_small",
            StructKind::CrystalDrill => "crystal_drill",
            StructKind::Depot => "depot",
            StructKind::FactoryMedium => "factory_medium",
            StructKind::FactoryLarge => "factory_large",
            StructKind::Seismic => "seismic_sensor",
            StructKind::Trench => "trench",
            StructKind::MineField => "mine_field",
            StructKind::Lancer => "lancer",
            StructKind::ArcProjector => "arc_projector",
            StructKind::HeavyCannon => "heavy_cannon",
            StructKind::LaserField => "laser_field",
            StructKind::ArcField => "arc_field",
            StructKind::Gatling => "gatling",
            StructKind::Flamethrower => "flamethrower",
            StructKind::Reactor => "reactor",
            StructKind::SolarArray => "solar_array",
            StructKind::WindTurbine => "wind_turbine",
        }
    }

    pub fn max_hp(self) -> f32 {
        crate::tuning::get().struct_hp[self as usize]
    }

    /// Walls, conveyors, trenches and mine fields: their cost is by length
    /// or mine count (the tuning file's `[lines]`), not per structure.
    pub fn costs_by_line(self) -> bool {
        matches!(
            self,
            StructKind::Wall | StructKind::Conveyor | StructKind::Trench
        ) || self.is_field()
    }

    /// Mine fields of any charge.
    pub fn is_field(self) -> bool {
        matches!(
            self,
            StructKind::MineField | StructKind::LaserField | StructKind::ArcField
        )
    }

    /// What a field's mines carry.
    pub fn field_weapon(self) -> Option<WeaponKind> {
        match self {
            StructKind::MineField => Some(WeaponKind::Mine),
            StructKind::LaserField => Some(WeaponKind::LaserMine),
            StructKind::ArcField => Some(WeaponKind::ArcMine),
            _ => None,
        }
    }

    /// Ore per mine of a field (0 for other kinds).
    pub fn mine_ore(self) -> f32 {
        let t = crate::tuning::get();
        match self {
            StructKind::MineField => t.mine_ore,
            StructKind::LaserField => t.laser_mine_ore,
            StructKind::ArcField => t.arc_mine_ore,
            _ => 0.0,
        }
    }

    /// Turrets that fire without ammunition (energy weapons).
    pub fn powered(self) -> bool {
        self.weapon()
            .is_some_and(|w| crate::economy::magazine(w) == 0.0)
    }

    pub(crate) fn default_max_hp(self) -> f32 {
        match self {
            StructKind::Core => 20000.0,
            StructKind::Wall => 1500.0,
            StructKind::MachineGun => 700.0,
            StructKind::Autocannon => 900.0,
            StructKind::Mortar => 600.0,
            StructKind::DrillLarge | StructKind::MunitionsPlant => 1200.0,
            StructKind::Factory => 1400.0,
            StructKind::Conveyor => 150.0,
            StructKind::Hub => 500.0,
            StructKind::DrillSmall => 500.0,
            StructKind::CrystalDrill => 700.0,
            StructKind::Depot => 1000.0,
            StructKind::FactoryMedium => 2200.0,
            StructKind::FactoryLarge => 3200.0,
            StructKind::Seismic => 400.0,
            StructKind::Trench => 800.0,
            StructKind::MineField | StructKind::LaserField | StructKind::ArcField => 300.0,
            StructKind::Lancer => 800.0,
            StructKind::ArcProjector => 700.0,
            StructKind::HeavyCannon => 1400.0,
            StructKind::Gatling => 800.0,
            StructKind::Flamethrower => 900.0,
            StructKind::Reactor => 2500.0,
            StructKind::SolarArray => 400.0,
            StructKind::WindTurbine => 600.0,
        }
    }

    /// Lines and areas on the ground that units walk over: trenches and
    /// mine fields. They hold `cell_kind` (so nothing else is built on
    /// them) but no `occupant`.
    pub fn on_ground(self) -> bool {
        self == StructKind::Trench || self.is_field()
    }

    /// Drawn between two points: walls and trenches.
    pub fn is_line(self) -> bool {
        matches!(self, StructKind::Wall | StructKind::Trench)
    }

    /// Ore to build one. Walls and conveyors cost per meter (see
    /// [`WALL_ORE_PER_M`], [`BELT_ORE_PER_M`]).
    pub fn ore_cost(self) -> f32 {
        crate::tuning::get().struct_ore[self as usize]
    }

    pub(crate) fn default_ore_cost(self) -> f32 {
        match self {
            StructKind::Core => 0.0,
            StructKind::Wall | StructKind::Conveyor => 0.0,
            StructKind::Trench
            | StructKind::MineField
            | StructKind::LaserField
            | StructKind::ArcField => 0.0,
            StructKind::MachineGun => 120.0,
            StructKind::Autocannon => 220.0,
            StructKind::Mortar => 180.0,
            StructKind::DrillLarge => 260.0,
            StructKind::MunitionsPlant => 300.0,
            StructKind::Factory => 350.0,
            StructKind::Hub => 60.0,
            StructKind::DrillSmall => 90.0,
            StructKind::CrystalDrill => 200.0,
            StructKind::Depot => 150.0,
            StructKind::FactoryMedium => 900.0,
            StructKind::FactoryLarge => 1600.0,
            StructKind::Seismic => 100.0,
            StructKind::Lancer => 260.0,
            StructKind::ArcProjector => 220.0,
            StructKind::HeavyCannon => 450.0,
            StructKind::Gatling => 280.0,
            StructKind::Flamethrower => 240.0,
            StructKind::Reactor => 1000.0,
            StructKind::SolarArray => 150.0,
            StructKind::WindTurbine => 220.0,
        }
    }

    pub fn weapon(self) -> Option<WeaponKind> {
        match self {
            StructKind::MachineGun => Some(WeaponKind::MachineGun),
            StructKind::Autocannon => Some(WeaponKind::Autocannon),
            StructKind::Mortar => Some(WeaponKind::Mortar),
            StructKind::Lancer => Some(WeaponKind::Lancer),
            StructKind::ArcProjector => Some(WeaponKind::ArcProjector),
            StructKind::HeavyCannon => Some(WeaponKind::HeavyCannon),
            StructKind::Gatling => Some(WeaponKind::Gatling),
            StructKind::Flamethrower => Some(WeaponKind::Flame),
            _ => None,
        }
    }

    /// Side of the square footprint in navigation cells (walls and
    /// conveyors: 0, they follow their line).
    pub fn footprint(self) -> usize {
        match self {
            StructKind::Core => 5,
            StructKind::Wall | StructKind::Conveyor => 0,
            StructKind::Trench
            | StructKind::MineField
            | StructKind::LaserField
            | StructKind::ArcField => 0,
            StructKind::MachineGun
            | StructKind::Autocannon
            | StructKind::Mortar
            | StructKind::Lancer
            | StructKind::ArcProjector
            | StructKind::Gatling
            | StructKind::Flamethrower => 2,
            StructKind::HeavyCannon => 3,
            StructKind::DrillLarge
            | StructKind::MunitionsPlant
            | StructKind::CrystalDrill
            | StructKind::Depot => 3,
            StructKind::Factory | StructKind::Reactor => 4,
            StructKind::SolarArray => 3,
            StructKind::FactoryMedium => 5,
            StructKind::FactoryLarge => 6,
            StructKind::Hub
            | StructKind::DrillSmall
            | StructKind::Seismic
            | StructKind::WindTurbine => 2,
        }
    }

    /// Size of a turret as a link in the conveyor network: 0 small, 1
    /// medium, 2 large. None for anything that is not a turret.
    pub fn turret_size(self) -> Option<usize> {
        match self {
            StructKind::MachineGun | StructKind::Mortar => Some(0),
            StructKind::Autocannon
            | StructKind::Gatling
            | StructKind::Flamethrower
            | StructKind::Lancer
            | StructKind::ArcProjector => Some(1),
            StructKind::HeavyCannon => Some(2),
            _ => None,
        }
    }

    /// Items a second a turret passes on, on each of its two lines.
    pub fn line_rate(self) -> f32 {
        self.turret_size()
            .map_or(0.0, |k| crate::tuning::get().turret_line_rate[k])
    }

    /// Conveyors that may join it. Their lines run either way, so there are
    /// no separate inputs and outputs. The Core is the main hub.
    pub fn ports(self) -> usize {
        match self {
            StructKind::Core => 16,
            StructKind::MachineGun
            | StructKind::Autocannon
            | StructKind::Mortar
            | StructKind::HeavyCannon
            | StructKind::Gatling
            | StructKind::Flamethrower
            | StructKind::Lancer
            | StructKind::ArcProjector => TURRET_PORTS[self.turret_size().unwrap_or(0)],
            StructKind::Hub => 6,
            StructKind::MunitionsPlant => 4,
            StructKind::Depot => 4,
            StructKind::DrillLarge => 2,
            StructKind::DrillSmall | StructKind::CrystalDrill => 1,
            StructKind::Wall
            | StructKind::Conveyor
            | StructKind::Factory
            | StructKind::FactoryMedium
            | StructKind::FactoryLarge
            | StructKind::Seismic
            | StructKind::Trench
            | StructKind::MineField
            | StructKind::LaserField
            | StructKind::ArcField
            | StructKind::Reactor
            | StructKind::SolarArray
            | StructKind::WindTurbine => 0,
        }
    }

    /// Drills must stand on a deposit of this resource.
    /// Crystals to build one, on top of ore.
    pub fn crystal_cost(self) -> f32 {
        crate::tuning::get().struct_crystals[self as usize]
    }

    pub(crate) fn default_crystal_cost(self) -> f32 {
        match self {
            StructKind::FactoryLarge => 200.0,
            StructKind::Lancer => 60.0,
            StructKind::ArcProjector => 40.0,
            _ => 0.0,
        }
    }

    /// Generators: they add to the power supply instead of using it.
    pub fn is_generator(self) -> bool {
        matches!(
            self,
            StructKind::Reactor | StructKind::SolarArray | StructKind::WindTurbine
        )
    }

    /// MW a built generator supplies (0 for other kinds).
    pub fn power_output(self) -> f32 {
        crate::tuning::get().struct_mw_out[self as usize]
    }

    pub(crate) fn default_power_output(self) -> f32 {
        match self {
            StructKind::Reactor => 50.0,
            StructKind::SolarArray => 10.0,
            StructKind::WindTurbine => 15.0,
            _ => 0.0,
        }
    }

    /// MW one uses. Conveyors, electrified walls and energy mines use power
    /// by length or mine count (see `power::load_of`).
    pub(crate) fn default_power_load(self) -> f32 {
        match self {
            StructKind::MachineGun
            | StructKind::Mortar
            | StructKind::Flamethrower
            | StructKind::Hub
            | StructKind::Depot
            | StructKind::Seismic => 1.0,
            StructKind::Autocannon | StructKind::Gatling | StructKind::DrillSmall => 2.0,
            StructKind::HeavyCannon => 3.0,
            StructKind::CrystalDrill | StructKind::Factory => 4.0,
            StructKind::MunitionsPlant => 5.0,
            StructKind::DrillLarge | StructKind::ArcProjector => 6.0,
            StructKind::Lancer | StructKind::FactoryMedium => 8.0,
            StructKind::FactoryLarge => 14.0,
            _ => 0.0,
        }
    }

    /// Units a factory of this kind builds.
    pub fn builds(self) -> &'static [crate::kinds::UnitKind] {
        use crate::kinds::UnitKind;
        match self {
            StructKind::Factory => &[UnitKind::Bot, UnitKind::Scout, UnitKind::AntiSwarm],
            StructKind::FactoryMedium => &[UnitKind::Walker],
            StructKind::FactoryLarge => &[UnitKind::HeavyWalker],
            _ => &[],
        }
    }

    pub fn mines(self) -> Option<crate::map::Resource> {
        match self {
            StructKind::DrillLarge | StructKind::DrillSmall => Some(crate::map::Resource::Ore),
            StructKind::CrystalDrill => Some(crate::map::Resource::Crystal),
            _ => None,
        }
    }

    /// Fraction of claw damage a structure takes: plate and concrete shrug
    /// off most of it.
    pub const CLAW_FACTOR: f32 = 1.0 / 3.0;

    /// Extra walking cost, in meters, the Hive's flow field charges for each
    /// cell of this structure. Tougher structures are worth a longer detour.
    pub fn breach_cost(self) -> f32 {
        20.0 + self.max_hp().min(2000.0) / 10.0
    }
}

/// Conveyors a small, medium and large turret takes, and the items a second
/// it passes on per line. A plain conveyor line carries 4 a second,
/// 7.5 with full power.
pub const TURRET_PORTS: [usize; 3] = [4, 6, 8];
pub const TURRET_LINE_RATE: [f32; 3] = [4.0, 8.0, 16.0];

/// Ore per meter of wall.
pub const WALL_ORE_PER_M: f32 = 4.0;
/// Ore per meter of conveyor; half that where it runs along a wall.
pub const BELT_ORE_PER_M: f32 = 1.0;

/// Ore per meter of trench.
pub const TRENCH_ORE_PER_M: f32 = 2.0;
/// Speed factor for Hive units in a trench: small ones drop in and claw
/// their way out; large ones step across.
pub const TRENCH_SLOW_SMALL: f32 = 0.2;
pub const TRENCH_SLOW_LARGE: f32 = 0.7;
/// Units with at least this radius count as large in a trench, meters.
pub const TRENCH_LARGE_RADIUS: f32 = 1.0;
/// Damage taken by Colony units standing in a trench.
pub const TRENCH_COVER: f32 = 0.5;

/// Ore per mine in a mine field.
pub const MINE_ORE: f32 = 10.0;
/// Ore per laser mine and per electric mine.
pub const LASER_MINE_ORE: f32 = 30.0;
pub const ARC_MINE_ORE: f32 = 20.0;
/// Mine field side limits, meters, and mine spacing.
pub const FIELD_MIN: f32 = 4.0;
pub const FIELD_MAX: f32 = 32.0;
pub const MINE_SPACING: f32 = 4.0;
pub const MINE_SPACING_MIN: f32 = 2.5;
pub const MINE_SPACING_MAX: f32 = 8.0;
/// Most mines one field holds (the front end gets one bit each).
pub const FIELD_MINES_MAX: usize = 192;

/// Height of the wall top, meters. Guns on walls stand here.
pub const WALL_HEIGHT: f32 = 3.6;
/// Longest wall segment one placement draws, meters.
pub const WALL_MAX: f32 = 48.0;
/// Shortest wall segment, meters.
pub const WALL_MIN: f32 = 2.0;
/// Guns on walls cannot fire within this angle of straight back (radians):
/// the firing arc is 270 degrees, centered on the facing.
pub const WALL_GUN_HALF_ARC: f32 = 3.0 * std::f32::consts::FRAC_PI_4;

/// What a gun is told to shoot.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum FireOrder {
    /// Any target in range and arc.
    #[default]
    Free,
    /// Never fire.
    Hold,
    /// This unit (id bits) while it lives and is in reach, then free fire.
    Focus(u64),
    /// Only targets inside a wedge: edges at `from` and `from + sweep`
    /// radians (sweep may be negative), out to `range` meters.
    Field { from: f32, sweep: f32, range: f32 },
    /// Prefer targets within [`COVER_RADIUS`] of the point.
    Cover(V2),
    /// Mortars: shell these points in turn, targets or not.
    Spot { points: Vec<V2>, next: usize },
}

/// Cover point: targets this close to the point come first, meters.
pub const COVER_RADIUS: f32 = 14.0;

impl FireOrder {
    pub fn code(&self) -> u8 {
        match self {
            FireOrder::Free => 0,
            FireOrder::Hold => 1,
            FireOrder::Focus(_) => 2,
            FireOrder::Field { .. } => 3,
            FireOrder::Cover(_) => 4,
            FireOrder::Spot { .. } => 5,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            FireOrder::Free => "free fire",
            FireOrder::Hold => "hold fire",
            FireOrder::Focus(_) => "focus target",
            FireOrder::Field { .. } => "field of fire",
            FireOrder::Cover(_) => "cover point",
            FireOrder::Spot { .. } => "fire at spot",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Structure {
    pub id: u32,
    /// Who owns it: 0 the player, 1 and up the other miners (see `miners`).
    pub side: u8,
    /// Another miner's: the player has seen it.
    pub seen: bool,
    pub kind: StructKind,
    /// Center (point structures) or midpoint (walls).
    pub pos: V2,
    /// Wall end points; equal to `pos` for point structures.
    pub a: V2,
    pub b: V2,
    /// Facing for guns and buildings, radians, same convention as unit
    /// headings.
    pub yaw: f32,
    /// Current gun aim and last tick's.
    pub aim: f32,
    pub prev_aim: f32,
    pub hp: f32,
    pub cells: Vec<usize>,
    /// A gun standing on wall cells.
    pub on_wall: bool,
    /// A gun a wall was built up to: raised on its own tower, turning all
    /// the way round.
    pub tower: bool,
    /// Seconds until the weapon can fire again.
    pub cooldown: f32,
    /// Target unit id bits; 0 for none.
    pub target: u64,
    /// Supply, construction and production state.
    pub eco: crate::economy::Eco,
    /// Guns: what to shoot.
    pub fire: FireOrder,
    /// Upgrade level: turret level, wall durability, hub level, or
    /// conveyor lines (0 to 3). Conveyors also have a speed level.
    pub level: u8,
    pub speed_level: u8,
    /// Walls: add-on, and which of its mines are armed.
    pub addon: crate::upgrades::Addon,
    pub mines: Vec<bool>,
    /// Mine fields: meters between mines.
    pub spacing: f32,
    /// Upgrade in progress.
    pub upgrade: Option<crate::upgrades::UpgradeJob>,
    /// Stat multipliers from upgrades and research.
    pub mods: crate::upgrades::Mods,
    /// Seconds until the gun's ability is ready again, and a barrage in
    /// progress (see `abilities`).
    pub ability_cd: f32,
    pub barrage: Option<crate::abilities::Barrage>,
    /// Double-barreled guns: the next round leaves by the left barrel.
    pub left_barrel: bool,
    /// Loaded ammunition (guns that take other types; see `Ammo::fits`).
    pub ammo: crate::weapons::Ammo,
}

impl Structure {
    /// Rounds one shot uses with the loaded ammunition.
    pub fn rounds_per_shot(&self) -> f32 {
        self.kind
            .weapon()
            .map_or(0.0, |w| crate::economy::ammo_per_shot(w) * self.ammo.cost())
    }

    /// An unbuilt site.
    pub fn new(
        id: u32,
        kind: StructKind,
        pos: V2,
        a: V2,
        b: V2,
        yaw: f32,
        cells: Vec<usize>,
    ) -> Structure {
        let mut eco = crate::economy::Eco {
            cost: kind.ore_cost(),
            ..Default::default()
        };
        eco.status = crate::economy::Status::NeedsKit;
        if kind == StructKind::Depot {
            eco.target[crate::economy::Item::Ore as usize] = crate::economy::DEPOT_ORE;
            eco.target[crate::economy::Item::Ammo as usize] = crate::economy::DEPOT_AMMO;
        }
        Structure {
            id,
            side: crate::miners::PLAYER,
            seen: false,
            kind,
            pos,
            a,
            b,
            yaw,
            aim: yaw,
            prev_aim: yaw,
            hp: kind.max_hp() * 0.1,
            cells,
            on_wall: false,
            tower: false,
            cooldown: 0.0,
            target: 0,
            eco,
            fire: FireOrder::Free,
            level: 0,
            speed_level: 0,
            addon: crate::upgrades::Addon::None,
            mines: Vec::new(),
            spacing: MINE_SPACING,
            upgrade: None,
            mods: crate::upgrades::Mods::default(),
            ability_cd: 0.0,
            barrage: None,
            left_barrel: false,
            ammo: crate::weapons::Ammo::Standard,
        }
    }

    /// Completes construction.
    pub fn finish(&mut self) {
        let e = &mut self.eco;
        e.built = true;
        e.kit = true;
        e.wreck = false;
        e.waits = false;
        e.helped = false;
        e.paid = e.cost;
        e.claimed = 0;
        e.status = crate::economy::Status::Ok;
        self.hp = self.kind.max_hp();
        if self.kind.is_field() {
            self.mines = vec![true; field_mines(self.a, self.b, self.spacing).len()];
        }
    }

    pub fn max_hp(&self) -> f32 {
        self.kind.max_hp() * self.mods.hp
    }

    /// Conveyors that may join it, with hub levels.
    pub fn ports(&self) -> usize {
        if self.kind == StructKind::Hub {
            crate::upgrades::hub_ports(self.level)
        } else {
            self.kind.ports()
        }
    }

    /// Barrel the next round leaves by.
    pub fn barrel(&self) -> crate::muzzle::Barrel {
        let mut b = self.kind.barrel(self.speed_level > 0);
        if self.left_barrel {
            b.side = -b.side;
        }
        b
    }

    /// Height the structure stands at above the ground: guns on walls stand
    /// on top.
    pub fn base_height(&self) -> f32 {
        if self.on_wall {
            WALL_HEIGHT
        } else {
            0.0
        }
    }

    /// Height of the barrel's end above the ground.
    pub fn muzzle_height(&self) -> f32 {
        self.base_height() + self.barrel().up
    }

    /// Half the firing arc, radians. Free-standing guns turn all the way.
    pub fn half_arc(&self) -> f32 {
        if self.on_wall && !self.tower {
            WALL_GUN_HALF_ARC
        } else {
            std::f32::consts::PI
        }
    }
}

/// Why a structure cannot be placed. `as_str` is shown on the ghost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceError {
    OffMap,
    Rock,
    Occupied,
    TooShort,
    TooLong,
    /// Guns may stand on walls, but not over other guns or buildings.
    OnStructure,
    /// Buildings and guns cannot stand on a conveyor.
    OnConveyor,
    /// A drill must stand on a deposit of its resource.
    NoDeposit,
    /// A conveyor must start at a building with a free output or the end of
    /// a conveyor.
    NoStart,
    /// The building at that end has no free port.
    NoPort,
    /// Not enough crystals in the Core's store.
    NoCrystals,
    /// Its load does not fit the power supply.
    NoPower,
    /// Another kind of generator belongs at this landing site.
    WrongSite,
    /// Nothing but conveyors stands on water or ice.
    Water,
    /// A conveyor crosses more water than it can bridge.
    WaterTooWide,
}

impl PlaceError {
    pub fn as_str(self) -> &'static str {
        match self {
            PlaceError::OffMap => "off the map",
            PlaceError::Rock => "on rock",
            PlaceError::Occupied => "overlaps a structure",
            PlaceError::TooShort => "too short",
            PlaceError::TooLong => "too long",
            PlaceError::OnStructure => "guns stand on walls or open ground only",
            PlaceError::OnConveyor => "on a conveyor",
            PlaceError::NoDeposit => "must stand on a deposit",
            PlaceError::NoStart => "one end must be on a building or a conveyor end",
            PlaceError::NoPort => "no free port",
            PlaceError::NoCrystals => "not enough crystals",
            PlaceError::NoPower => "not enough power",
            PlaceError::WrongSite => "this generator does not suit the site",
            PlaceError::Water => "on water",
            PlaceError::WaterTooWide => "too much water to bridge",
        }
    }
}

/// Corners of a mine field dragged from `a` to `b`, snapped to cell
/// edges: (low, high).
pub fn field_rect(t: &Terrain, a: V2, b: V2) -> (V2, V2) {
    let snap = |v: f32, up: bool| {
        let k = (v + t.half) / t.cell;
        let k = if up { k.ceil() } else { k.floor() };
        -t.half + k * t.cell
    };
    let lo = V2::new(snap(a.x.min(b.x), false), snap(a.y.min(b.y), false));
    let hi = V2::new(snap(a.x.max(b.x), true), snap(a.y.max(b.y), true));
    // At least one cell each way.
    let hi = V2::new(hi.x.max(lo.x + t.cell), hi.y.max(lo.y + t.cell));
    (lo, hi)
}

/// Cells inside a snapped mine field rectangle.
pub fn field_cells(t: &Terrain, lo: V2, hi: V2) -> Vec<usize> {
    let mut out = Vec::new();
    let x0 = ((lo.x + t.half) / t.cell).round() as i32;
    let z0 = ((lo.y + t.half) / t.cell).round() as i32;
    let x1 = ((hi.x + t.half) / t.cell).round() as i32;
    let z1 = ((hi.y + t.half) / t.cell).round() as i32;
    for z in z0..z1 {
        for x in x0..x1 {
            push_cell(t, &mut out, (x, z));
        }
    }
    out
}

/// Mine positions in a field from `lo` to `hi`: a grid `spacing` apart,
/// centered, every other row shifted half a step.
pub fn field_mines(lo: V2, hi: V2, spacing: f32) -> Vec<V2> {
    let sp = spacing.clamp(MINE_SPACING_MIN, MINE_SPACING_MAX);
    let w = (hi.x - lo.x).max(0.0);
    let h = (hi.y - lo.y).max(0.0);
    let nx = ((w / sp).floor() as usize).max(1);
    let nz = ((h / sp).floor() as usize).max(1);
    let mut out = Vec::with_capacity(nx * nz);
    for k in 0..nz {
        let z = lo.y + h * (k as f32 + 0.5) / nz as f32;
        let shift = if k % 2 == 1 && nx > 1 { 0.25 } else { 0.0 };
        for i in 0..nx {
            let f = ((i as f32 + 0.5) / nx as f32 + shift / nx as f32).min(1.0);
            out.push(V2::new(lo.x + w * f, z));
            if out.len() == FIELD_MINES_MAX {
                return out;
            }
        }
    }
    out
}

/// Cells a wall from `a` to `b` covers: a 4-connected line, so no diagonal
/// gap is left between two cells that only touch at a corner.
pub fn wall_cells(t: &Terrain, a: V2, b: V2) -> Vec<usize> {
    let mut out: Vec<usize> = Vec::new();
    let len = a.dist(b);
    let steps = ((len / (t.cell * 0.25)).ceil() as usize).max(1);
    let mut last: Option<(i32, i32)> = None;
    for s in 0..=steps {
        let p = a.lerp(b, s as f32 / steps as f32);
        let (x, z) = t.cell_xz(p);
        if let Some((lx, lz)) = last {
            if (x, z) == (lx, lz) {
                continue;
            }
            if x != lx && z != lz {
                // Diagonal step: fill the side cell the line passes closer to.
                let mid = a.lerp(b, (s as f32 - 0.5) / steps as f32);
                let (mx, mz) = t.cell_xz(mid);
                let side = if (mx, mz) == (x, lz) || (mx, mz) == (lx, z) {
                    (mx, mz)
                } else {
                    (x, lz)
                };
                push_cell(t, &mut out, side);
            }
        }
        push_cell(t, &mut out, (x, z));
        last = Some((x, z));
    }
    out
}

fn push_cell(t: &Terrain, out: &mut Vec<usize>, (x, z): (i32, i32)) {
    if x < 0 || z < 0 || x >= t.n as i32 || z >= t.n as i32 {
        out.push(usize::MAX);
        return;
    }
    let c = z as usize * t.n + x as usize;
    if !out.contains(&c) {
        out.push(c);
    }
}

/// Cells of a square footprint of `side` cells centered at `p`, and the
/// snapped center. Even sides center on a cell corner, odd sides on a cell.
pub fn footprint_cells(t: &Terrain, p: V2, side: usize) -> (V2, Vec<usize>) {
    let s = side as i32;
    let (x0, z0) = if s % 2 == 0 {
        let cx = ((p.x + t.half) / t.cell).round() as i32;
        let cz = ((p.y + t.half) / t.cell).round() as i32;
        (cx - s / 2, cz - s / 2)
    } else {
        let (cx, cz) = t.cell_xz(p);
        (cx - s / 2, cz - s / 2)
    };
    let center = V2::new(
        -t.half + (x0 as f32 + s as f32 * 0.5) * t.cell,
        -t.half + (z0 as f32 + s as f32 * 0.5) * t.cell,
    );
    let mut cells = Vec::with_capacity(side * side);
    for z in z0..z0 + s {
        for x in x0..x0 + s {
            push_cell(t, &mut cells, (x, z));
        }
    }
    (center, cells)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagonal_walls_leave_no_corner_gaps() {
        let t = Terrain::flat(40.0);
        let cells = wall_cells(&t, V2::new(-10.0, -9.0), V2::new(11.0, 10.0));
        // Every consecutive pair of cells shares an edge.
        for w in cells.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (ax, az) = ((a % t.n) as i32, (a / t.n) as i32);
            let (bx, bz) = ((b % t.n) as i32, (b / t.n) as i32);
            assert_eq!((ax - bx).abs() + (az - bz).abs(), 1, "{a} {b}");
        }
    }

    #[test]
    fn footprints_snap_and_cover_side_squared_cells() {
        let t = Terrain::flat(40.0);
        let (c, cells) = footprint_cells(&t, V2::new(0.7, -0.3), 2);
        assert_eq!(cells.len(), 4);
        assert_eq!(c, V2::new(0.0, 0.0));
        let (c, cells) = footprint_cells(&t, V2::new(0.7, 0.3), 3);
        assert_eq!(cells.len(), 9);
        assert_eq!(c, V2::new(1.0, 1.0));
    }
}
