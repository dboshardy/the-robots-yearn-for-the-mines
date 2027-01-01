//! Conveyor crossings. Every conveyor has an ammunition line and a resource
//! line, so a new one that crosses a built one joins it through an
//! interleaver: a hub placed at the crossing that splits both conveyors, so
//! items pass between the branches. A conveyor with a filter set, or one
//! crossed too close to an end, is bridged over and stays separate.

use crate::economy::{plan_belt, BeltItem, BeltPlan, Link};
use crate::math::V2;
use crate::structures::{footprint_cells, StructKind, WALL_MIN};
use crate::world::{World, NO_STRUCT};

/// Where segment `a`-`b` crosses `c`-`d`: the fractions along each, both
/// strictly inside.
pub fn seg_cross(a: V2, b: V2, c: V2, d: V2) -> Option<(f32, f32)> {
    let r = b - a;
    let s = d - c;
    let den = r.cross(s);
    if den.abs() < 1e-6 {
        return None;
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    (t > 0.0 && t < 1.0 && u > 0.0 && u < 1.0).then_some((t, u))
}

impl World {
    /// The first built conveyor `plan` crosses that has no filter set, with
    /// room for an interleaver: (conveyor, crossing point).
    fn interleave_at(&self, plan: &BeltPlan) -> Option<(u32, V2)> {
        let h = StructKind::Hub.footprint() as f32 * crate::terrain::NAV_CELL * 0.5;
        let room = h + WALL_MIN + 1.0;
        let mut best: Option<(f32, u32, V2)> = None;
        for s in self.structures.iter().flatten() {
            if s.side != self.side || s.kind != StructKind::Conveyor || !s.eco.built {
                continue;
            }
            if plan.from == Link::Belt(s.id) || plan.to == Link::Belt(s.id) {
                continue;
            }
            // Lines from or to the same node meet there already.
            let ends = s
                .eco
                .belt
                .as_ref()
                .map(|b| [b.from, b.to])
                .unwrap_or_default();
            let node = |l: Link| matches!(l, Link::Node(_));
            if ends
                .iter()
                .any(|&e| node(e) && (e == plan.from || e == plan.to))
            {
                continue;
            }
            let Some((t, _)) = seg_cross(plan.a, plan.b, s.a, s.b) else {
                continue;
            };
            // A new conveyor carries everything; a filtered one stays apart.
            if s.eco.block != 0 {
                continue;
            }
            let p = plan.a.lerp(plan.b, t);
            if [plan.a, plan.b, s.a, s.b].iter().any(|e| e.dist(p) < room) {
                continue;
            }
            if best.is_none_or(|(bt, _, _)| t < bt) {
                best = Some((t, s.id, p));
            }
        }
        let (_, id, p) = best?;
        // The hub's cells: open ground, or under the conveyor it splits.
        let (_, cells) = footprint_cells(&self.terrain, p, StructKind::Hub.footprint());
        let free = cells.iter().all(|&c| {
            c != usize::MAX
                && !self.terrain.blocked[c]
                && !self.terrain.wet[c]
                && self.cell_kind[c] == NO_STRUCT
                && (self.belt_occ[c] == 0 || self.belt_occ[c] == id + 1)
        });
        let ore = StructKind::Hub.ore_cost();
        (free && (self.debug || self.bank.ore >= ore)).then_some((id, p))
    }

    /// Lays `plan`, joining a crossed conveyor through an
    /// interleaver when there is room. Returns the new conveyor: the parts
    /// at the plan's start and at its end, the same one if it is whole.
    pub(crate) fn lay_belt(&mut self, plan: BeltPlan) -> (u32, u32) {
        let Some((old, p)) = self.interleave_at(&plan) else {
            let id = self.add_belt(plan, false);
            return (id, id);
        };
        // Take the crossed line out, keeping its items, upgrades and health.
        let o = self.structures[old as usize]
            .take()
            .expect("crossed conveyor");
        self.unlink(&o);
        let (oa, ob) = (o.a, o.b);
        // The interleaver: a hub, built at once, paid from the store.
        // Joining lines never fails for lack of power.
        let metered = std::mem::replace(&mut self.power.metered, false);
        let placed = self.place(StructKind::Hub, p, p, 0.0);
        self.power.metered = metered;
        let hub = match placed {
            Ok(h) => h,
            Err(_) => {
                // Put the line back as it was, and bridge instead.
                let back = plan_belt(&self.terrain, &self.cell_kind, &self.own_views(), oa, ob);
                if let Ok(back) = back {
                    let id = self.add_belt(back, true);
                    self.copy_belt(&o, id, 0.0, f32::MAX);
                }
                let id = self.add_belt(plan, false);
                return (id, id);
            }
        };
        if !self.debug {
            self.bank.ore -= StructKind::Hub.ore_cost();
        }
        if let Some(h) = self.structures[hub as usize].as_mut() {
            h.finish();
        }
        // The crossed line, in two built halves, joined to what it was.
        let (of, ot) = match o.eco.belt.as_ref() {
            Some(b) => (b.from, b.to),
            None => (Link::None, Link::None),
        };
        let mut cut = 0.0;
        if let Some(p1) = self.plan_half(hub, oa, of, true) {
            cut = p1.len;
            let id = self.add_belt(p1, true);
            self.copy_belt(&o, id, 0.0, cut);
        }
        if let Some(p2) = self.plan_half(hub, ob, ot, false) {
            let id = self.add_belt(p2, true);
            let start = o.a.dist(ob) - self.structure(id).map_or(0.0, |s| s.a.dist(s.b));
            self.copy_belt(&o, id, start.max(cut), f32::MAX);
        }
        // The new line, in two halves to build.
        let first = self
            .plan_half(hub, plan.a, plan.from, true)
            .map(|p| self.add_belt(p, false));
        let last = self
            .plan_half(hub, plan.b, plan.to, false)
            .map(|p| self.add_belt(p, false));
        self.links_dirty = true;
        self.mods_dirty = true;
        let first = first.or(last).unwrap_or(hub);
        (first, last.unwrap_or(first))
    }

    /// Gives conveyor `id` the upgrades and health of `o`, and the items `o`
    /// carried between `from` and `to` meters along it.
    fn copy_belt(&mut self, o: &crate::structures::Structure, id: u32, from: f32, to: f32) {
        let Some(s) = self.structures[id as usize].as_mut() else {
            return;
        };
        s.level = o.level;
        s.speed_level = o.speed_level;
        s.hp = o.hp;
        s.eco.block = o.eco.block;
        let (Some(ob), Some(b)) = (o.eco.belt.as_ref(), s.eco.belt.as_mut()) else {
            return;
        };
        let (len, olen) = (b.len, ob.len);
        for (new, old) in b.lines.iter_mut().zip(&ob.lines) {
            new.flow = old.flow;
            // Positions count from where the line runs from.
            let along = |p: f32| if old.flow < 0 { olen - p } else { p };
            let back = |p: f32| {
                let at = (p - from).clamp(0.0, len);
                if old.flow < 0 {
                    len - at
                } else {
                    at
                }
            };
            new.items = old
                .items
                .iter()
                .filter(|it| along(it.pos) >= from && along(it.pos) < to)
                .map(|it| BeltItem {
                    kind: it.kind,
                    pos: back(along(it.pos)),
                    prev: back(along(it.prev)),
                })
                .collect();
        }
    }
}
