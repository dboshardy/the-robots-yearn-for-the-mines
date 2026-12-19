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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum StructKind {
    Core = 0,
    Wall = 1,
    MachineGun = 2,
    Autocannon = 3,
    Mortar = 4,
    Drill = 5,
    MunitionsPlant = 6,
    Factory = 7,
}

impl StructKind {
    pub const ALL: [StructKind; 8] = [
        StructKind::Core,
        StructKind::Wall,
        StructKind::MachineGun,
        StructKind::Autocannon,
        StructKind::Mortar,
        StructKind::Drill,
        StructKind::MunitionsPlant,
        StructKind::Factory,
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
            StructKind::Drill => "drill_large",
            StructKind::MunitionsPlant => "munitions_plant",
            StructKind::Factory => "factory_small",
        }
    }

    pub fn max_hp(self) -> f32 {
        match self {
            StructKind::Core => 20000.0,
            StructKind::Wall => 1500.0,
            StructKind::MachineGun => 700.0,
            StructKind::Autocannon => 900.0,
            StructKind::Mortar => 600.0,
            StructKind::Drill | StructKind::MunitionsPlant => 1200.0,
            StructKind::Factory => 1400.0,
        }
    }

    pub fn weapon(self) -> Option<WeaponKind> {
        match self {
            StructKind::MachineGun => Some(WeaponKind::MachineGun),
            StructKind::Autocannon => Some(WeaponKind::Autocannon),
            StructKind::Mortar => Some(WeaponKind::Mortar),
            _ => None,
        }
    }

    /// Side of the square footprint in navigation cells (walls: 0, they
    /// follow their line).
    pub fn footprint(self) -> usize {
        match self {
            StructKind::Core => 5,
            StructKind::Wall => 0,
            StructKind::MachineGun | StructKind::Autocannon | StructKind::Mortar => 2,
            StructKind::Drill | StructKind::MunitionsPlant => 3,
            StructKind::Factory => 4,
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

/// Height of the wall top, meters. Guns on walls stand here.
pub const WALL_HEIGHT: f32 = 3.6;
/// Longest wall segment one placement draws, meters.
pub const WALL_MAX: f32 = 48.0;
/// Shortest wall segment, meters.
pub const WALL_MIN: f32 = 2.0;
/// Guns on walls cannot fire within this angle of straight back (radians):
/// the firing arc is 270 degrees, centered on the facing.
pub const WALL_GUN_HALF_ARC: f32 = 3.0 * std::f32::consts::FRAC_PI_4;

#[derive(Clone, Debug)]
pub struct Structure {
    pub id: u32,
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
    /// Seconds until the weapon can fire again.
    pub cooldown: f32,
    /// Target unit id bits; 0 for none.
    pub target: u64,
}

impl Structure {
    pub fn max_hp(&self) -> f32 {
        self.kind.max_hp()
    }

    /// Height the structure's weapon fires from.
    pub fn muzzle_height(&self) -> f32 {
        if self.on_wall {
            WALL_HEIGHT + 1.0
        } else {
            1.2
        }
    }

    /// Half the firing arc, radians. Free-standing guns turn all the way.
    pub fn half_arc(&self) -> f32 {
        if self.on_wall {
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
        }
    }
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
