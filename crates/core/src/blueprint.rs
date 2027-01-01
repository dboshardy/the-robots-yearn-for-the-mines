//! Blueprints: copy a group of structures and stamp it elsewhere.
//!
//! A blueprint is a list of pieces, each placed relative to the blueprint's
//! anchor (a grid point near the middle of the copied area). Stamping turns
//! it in quarter turns and places every piece as an ordinary construction
//! site, so builders build it and its ore is paid as they do.

use crate::math::V2;
use crate::snapshot::StructView;
use crate::structures::StructKind;
use crate::weapons::Ammo;
use crate::world::{World, GRID_CELL};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub kind: StructKind,
    /// Relative to the anchor. Walls, trenches and conveyors run from `a`
    /// to `b`; mine fields cover the rectangle between them; other kinds
    /// stand at `a` (= `b`).
    pub a: V2,
    pub b: V2,
    /// Facing (radians); mine fields: meters between mines.
    pub yaw: f32,
    pub ammo: Ammo,
}

/// Floats per piece in the flat form the front end uses: kind, ax, az, bx,
/// bz, yaw, ammo.
pub const PIECE_FLOATS: usize = 7;

impl Piece {
    pub fn to_floats(&self) -> [f32; PIECE_FLOATS] {
        [
            self.kind as u8 as f32,
            self.a.x,
            self.a.y,
            self.b.x,
            self.b.y,
            self.yaw,
            self.ammo as u8 as f32,
        ]
    }

    pub fn from_floats(f: &[f32]) -> Option<Piece> {
        if f.len() < PIECE_FLOATS {
            return None;
        }
        let kind = StructKind::from_u8(f[0] as u8)?;
        if kind == StructKind::Core {
            return None;
        }
        Some(Piece {
            kind,
            a: V2::new(f[1], f[2]),
            b: V2::new(f[3], f[4]),
            yaw: f[5],
            ammo: Ammo::from_u8(f[6] as u8).unwrap_or(Ammo::Standard),
        })
    }

    /// This piece turned `turns` quarter turns about the anchor, then moved
    /// to `at`.
    pub fn placed(&self, at: V2, turns: u8) -> Piece {
        let t = turns % 4;
        let rot = |p: V2| match t {
            1 => V2::new(-p.y, p.x),
            2 => V2::new(-p.x, -p.y),
            3 => V2::new(p.y, -p.x),
            _ => p,
        };
        let mut a = rot(self.a) + at;
        let mut b = rot(self.b) + at;
        if self.kind.is_field() {
            // Keep the rectangle as (low corner, high corner).
            let (lo, hi) = (
                V2::new(a.x.min(b.x), a.y.min(b.y)),
                V2::new(a.x.max(b.x), a.y.max(b.y)),
            );
            a = lo;
            b = hi;
        }
        let yaw = if self.kind.is_field() {
            self.yaw
        } else {
            self.yaw + t as f32 * std::f32::consts::FRAC_PI_2
        };
        Piece { a, b, yaw, ..*self }
    }
}

/// Placement order: walls before the guns that stand on them, everything
/// before the conveyors that connect it.
fn order(kind: StructKind) -> u8 {
    match kind {
        StructKind::Wall => 0,
        StructKind::Trench => 1,
        k if k.is_field() => 2,
        StructKind::Conveyor => 4,
        _ => 3,
    }
}

/// Snaps a point to the nearest grid corner.
pub fn snap(p: V2) -> V2 {
    V2::new(
        (p.x / GRID_CELL).round() * GRID_CELL,
        (p.y / GRID_CELL).round() * GRID_CELL,
    )
}

/// Every structure (but the Core) whose center lies in the rectangle from
/// `p` to `q`, relative to the grid point nearest its middle, in placement
/// order.
pub fn copy(views: &[StructView], p: V2, q: V2) -> Vec<Piece> {
    let lo = V2::new(p.x.min(q.x), p.y.min(q.y));
    let hi = V2::new(p.x.max(q.x), p.y.max(q.y));
    let inside = |v: V2| v.x >= lo.x && v.y >= lo.y && v.x <= hi.x && v.y <= hi.y;
    let anchor = snap(lo.lerp(hi, 0.5));
    let mut out: Vec<Piece> = views
        .iter()
        .filter(|s| s.kind != StructKind::Core)
        .map(|s| (s, V2::new(s.a[0], s.a[1]), V2::new(s.b[0], s.b[1])))
        .filter(|(_, a, b)| inside(a.lerp(*b, 0.5)))
        .map(|(s, a, b)| Piece {
            kind: s.kind,
            a: a - anchor,
            b: b - anchor,
            yaw: if s.kind.is_field() { s.spacing } else { s.yaw },
            ammo: s.ammo,
        })
        .collect();
    out.sort_by_key(|pc| order(pc.kind));
    out
}

impl World {
    /// [`copy`] over this world's structures.
    pub fn copy_blueprint(&self, p: V2, q: V2) -> Vec<Piece> {
        copy(&self.own_views(), p, q)
    }

    /// Places every piece of a blueprint turned `turns` quarter turns and
    /// moved to `at` (snapped to the grid). Pieces that do not fit are left
    /// out. Returns how many were placed.
    pub fn stamp(&mut self, pieces: &[Piece], at: V2, turns: u8) -> usize {
        let at = snap(at);
        let mut sorted: Vec<Piece> = pieces.to_vec();
        sorted.sort_by_key(|pc| order(pc.kind));
        let mut placed = Vec::new();
        for pc in sorted {
            let p = pc.placed(at, turns);
            if let Ok(id) = self.place(p.kind, p.a, p.b, p.yaw) {
                placed.push(id);
                if p.kind.weapon().is_some_and(Ammo::fits) {
                    if let Some(Some(s)) = self.structures.get_mut(id as usize) {
                        s.ammo = p.ammo;
                    }
                }
            }
        }
        let n = placed.len();
        self.link_stamped(&placed);
        n
    }

    /// Like Auto placement: stamped nodes that the stamped conveyors do not
    /// join to the Core get a conveyor to the nearest node that can feed
    /// them (drills: that passes their ore on). One is enough for a group
    /// joined among itself.
    fn link_stamped(&mut self, placed: &[u32]) {
        for &id in placed {
            let Some(s) = self.structure(id) else {
                continue;
            };
            let (kind, pos) = (s.kind, s.pos);
            if kind.ports() == 0 {
                continue;
            }
            self.recompute_net();
            if self.on_net(id) {
                continue;
            }
            let views: Vec<StructView> = self
                .own_views()
                .into_iter()
                .filter(|v| v.id != id)
                .collect();
            let Some(plan) =
                crate::economy::plan_link(&self.terrain, &self.cell_kind, &views, kind, pos)
            else {
                continue;
            };
            let _ = self.place(StructKind::Conveyor, plan.a, plan.b, 0.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quarter_turns_move_and_face_pieces_together() {
        let pc = Piece {
            kind: StructKind::MachineGun,
            a: V2::new(4.0, 0.0),
            b: V2::new(4.0, 0.0),
            yaw: 0.0,
            ammo: Ammo::Standard,
        };
        let p = pc.placed(V2::new(10.0, 10.0), 1);
        assert!((p.a.x - 10.0).abs() < 1e-5 && (p.a.y - 14.0).abs() < 1e-5);
        // Facing turns with it: still pointing away from the anchor.
        let face = V2::from_angle(p.yaw);
        assert!(face.dot(p.a - V2::new(10.0, 10.0)) > 0.99 * 4.0);
        let back = pc.placed(V2::ZERO, 4);
        assert_eq!(back.a, pc.a);
    }

    #[test]
    fn fields_stay_low_high_and_keep_spacing() {
        let pc = Piece {
            kind: StructKind::MineField,
            a: V2::new(0.0, 0.0),
            b: V2::new(8.0, 4.0),
            yaw: 5.0,
            ammo: Ammo::Standard,
        };
        let p = pc.placed(V2::ZERO, 1);
        assert!(p.a.x <= p.b.x && p.a.y <= p.b.y);
        assert_eq!(p.yaw, 5.0);
    }

    #[test]
    fn floats_round_trip_and_reject_the_core() {
        let pc = Piece {
            kind: StructKind::Autocannon,
            a: V2::new(1.0, 2.0),
            b: V2::new(1.0, 2.0),
            yaw: 0.5,
            ammo: Ammo::Exploding,
        };
        assert_eq!(Piece::from_floats(&pc.to_floats()), Some(pc));
        let mut f = pc.to_floats();
        f[0] = StructKind::Core as u8 as f32;
        assert_eq!(Piece::from_floats(&f), None);
    }

    use crate::command::Command;
    use crate::upgrades::UpKind;

    fn count(w: &World, kind: StructKind, lo: V2, hi: V2) -> usize {
        w.structures
            .iter()
            .flatten()
            .filter(|s| s.kind == kind)
            .filter(|s| {
                let m = s.a.lerp(s.b, 0.5);
                m.x >= lo.x && m.y >= lo.y && m.x <= hi.x && m.y <= hi.y
            })
            .count()
    }

    #[test]
    fn a_stamped_section_matches_the_copy_turned() {
        let mut w = World::flat(5);
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        // A wall section with two guns on it and a conveyor between them.
        w.place(
            StructKind::Wall,
            V2::new(30.0, -10.0),
            V2::new(30.0, 10.0),
            0.0,
        )
        .unwrap();
        w.place(
            StructKind::MachineGun,
            V2::new(30.0, -6.0),
            V2::new(30.0, -6.0),
            0.0,
        )
        .unwrap();
        let g = w
            .place(
                StructKind::Autocannon,
                V2::new(30.0, 6.0),
                V2::new(30.0, 6.0),
                0.0,
            )
            .unwrap();
        w.structures[g as usize].as_mut().unwrap().ammo = Ammo::Chain;
        w.place(
            StructKind::Conveyor,
            V2::new(30.0, -4.0),
            V2::new(30.0, 4.0),
            0.0,
        )
        .unwrap();
        let (lo, hi) = (V2::new(24.0, -14.0), V2::new(36.0, 14.0));
        let bp = w.copy_blueprint(lo, hi);
        assert_eq!(bp.len(), 4, "{bp:?}");
        assert_eq!(bp[0].kind, StructKind::Wall);
        assert_eq!(bp[3].kind, StructKind::Conveyor);
        // Stamp it a quarter turn round, north of the Core.
        w.apply(&Command::Stamp {
            pieces: bp,
            at: V2::new(0.0, 40.0),
            turns: 1,
        });
        let (lo2, hi2) = (V2::new(-14.0, 34.0), V2::new(14.0, 46.0));
        assert_eq!(count(&w, StructKind::Wall, lo2, hi2), 1);
        assert_eq!(count(&w, StructKind::MachineGun, lo2, hi2), 1);
        assert_eq!(count(&w, StructKind::Autocannon, lo2, hi2), 1);
        // The conveyor between the guns (the Core's supply line ends at the
        // machine gun with a short square stub into its port).
        let between = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == StructKind::Conveyor)
            .filter(|s| (s.a.y - 40.0).abs() < 1.0 && (s.b.y - 40.0).abs() < 1.0)
            .count();
        assert_eq!(between, 1);
        let ac = w
            .structures
            .iter()
            .flatten()
            .find(|s| s.kind == StructKind::Autocannon && s.pos.y > 30.0)
            .unwrap();
        assert_eq!(ac.ammo, Ammo::Chain);
        assert!(!ac.eco.built, "stamped pieces are construction sites");
        // The wall turned with it: it now runs east-west.
        let wall = w
            .structures
            .iter()
            .flatten()
            .find(|s| s.kind == StructKind::Wall && s.pos.y > 30.0)
            .unwrap();
        assert!((wall.a.y - wall.b.y).abs() < 1e-3 && (wall.a.x - wall.b.x).abs() > 10.0);
    }

    #[test]
    fn a_machine_gun_becomes_a_gatling_gun_in_place() {
        let mut w = World::flat(5);
        w.debug = true;
        let c = V2::new(0.0, 0.0);
        w.place_built(StructKind::Core, c, c, 0.0);
        let p = V2::new(12.0, 0.0);
        let id = w.place_built(StructKind::MachineGun, p, p, 0.7).unwrap();
        w.structures[id as usize].as_mut().unwrap().level = 2;
        w.order_upgrade(id, UpKind::Tier);
        for _ in 0..(60 * crate::TICK_HZ) {
            crate::tick::step(&mut w);
            if w.structures[id as usize].as_ref().unwrap().kind == StructKind::Gatling {
                break;
            }
        }
        let s = w.structures[id as usize].as_ref().unwrap();
        assert_eq!(s.kind, StructKind::Gatling);
        assert_eq!((s.pos, s.yaw, s.level), (p, 0.7, 2));
        assert!(s.eco.built);
        assert_eq!(crate::upgrades::upgrade_cost(s, UpKind::Tier), None);
    }

    #[test]
    fn a_stamped_gun_with_no_feed_gets_a_conveyor_like_auto() {
        let mut w = World::flat(5);
        w.apply(&Command::Land(0));
        let core = w.core_pos;
        let pc = Piece {
            kind: StructKind::MachineGun,
            a: V2::ZERO,
            b: V2::ZERO,
            yaw: 0.0,
            ammo: Ammo::Standard,
        };
        let before = w.structures.iter().flatten().count();
        let at = (0..16)
            .map(|k| snap(core + V2::from_angle(k as f32 * 0.4) * 24.0))
            .find(|&p| w.check_place(StructKind::MachineGun, p, p).is_ok())
            .expect("a free spot");
        let n = w.stamp(&[pc], at, 0);
        assert_eq!(n, 1);
        let gun = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == StructKind::MachineGun)
            .max_by_key(|s| s.id)
            .unwrap()
            .id;
        let fed = w.structures.iter().flatten().any(|s| {
            s.eco
                .belt
                .as_ref()
                .is_some_and(|b| b.to == crate::economy::Link::Node(gun))
        });
        assert!(
            fed,
            "{} structures before, {} after",
            before,
            w.structures.iter().flatten().count()
        );
    }
}
