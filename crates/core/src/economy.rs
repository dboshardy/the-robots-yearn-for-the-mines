//! Resources, conveyors, production, construction and the crew who build.
//!
//! Ore, crystals and ammunition move as single items on conveyors. A
//! conveyor is a straight, directed belt from one node (a building, hub or
//! turret) or belt end to another. Items keep a minimum gap, so a belt
//! carries at most `BELT_SPEED / ITEM_GAP` items a second and backs up when
//! the far end does not take them.
//!
//! Routing has no rules yet: each belt knows which item kinds something
//! downstream can use (`wants`) and which kinds something upstream can send
//! (`provides`); a node only sends an item down a belt that wants it. The
//! masks are recomputed when the network changes.
//!
//! Construction: a placed structure is a site. A worker (crew or builder
//! bot) carries the builder kit to it, then the site builds itself, drawing
//! ore from the Core's store as it goes. Workers also repair damage, and
//! conveyors first.

use std::collections::VecDeque;

use crate::kinds::UnitKind;
use crate::map::Resource;
use crate::math::{point_segment, V2};
use crate::snapshot::StructView;
use crate::structures::{
    wall_cells, PlaceError, StructKind, Structure, BELT_ORE_PER_M, WALL_MAX, WALL_MIN,
};
use crate::terrain::Terrain;
use crate::units::Order;
use crate::weapons::WeaponKind;
use crate::world::{Event, World, NO_STRUCT};
use crate::TICK_DT;

/// Something a conveyor carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Item {
    Ore = 0,
    Crystal = 1,
    /// One crate holds [`AMMO_PER_CRATE`] rounds' worth of ammunition.
    Ammo = 2,
}

pub const ITEMS: usize = 3;
pub const ORE: u8 = 1;
pub const CRYSTAL: u8 = 2;
pub const AMMO: u8 = 4;

impl Item {
    pub const ALL: [Item; ITEMS] = [Item::Ore, Item::Crystal, Item::Ammo];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Belt speed, meters per second.
pub const BELT_SPEED: f32 = 2.0;
/// Minimum gap between items on a belt, meters.
pub const ITEM_GAP: f32 = 0.5;
pub const AMMO_PER_CRATE: f32 = 25.0;
/// Ore a site draws per second while it builds itself.
pub const BUILD_RATE: f32 = 25.0;
/// HP a worker restores per second, and the ore each HP costs.
pub const REPAIR_RATE: f32 = 40.0;
pub const REPAIR_ORE_PER_HP: f32 = 0.05;
/// Ore in the Core's store when the colony lands.
pub const START_ORE: f32 = 1500.0;
/// Items a hub or turret holds while passing them on.
const FORWARD_CAP: u16 = 4;
/// Items a producer holds before its output is blocked.
const OUT_CAP: u16 = 10;
/// Ore a munitions plant holds.
const PLANT_STORE: u16 = 20;
/// Crates a munitions plant makes per second (one ore each).
pub const PLANT_RATE: f32 = 2.0;
/// A worker within this distance of its spot does the job.
const WORK_REACH: f32 = 3.0;
/// Crew run for the Core when a Hive unit is this close.
const FLEE_RANGE: f32 = 14.0;
/// Workers leave damaged structures alone this long after a hit, ticks.
const REPAIR_DELAY: u64 = 60;
/// Builder bot: ore and seconds to make one.
pub const BOT_ORE: f32 = 60.0;
pub const BOT_TIME: f32 = 10.0;
/// Factory queue length.
pub const QUEUE_MAX: usize = 5;

/// Ore per second from a drill at richness 1.
pub fn drill_rate(kind: StructKind) -> f32 {
    match kind {
        StructKind::DrillLarge => 3.0,
        StructKind::DrillSmall => 1.0,
        StructKind::CrystalDrill => 0.6,
        _ => 0.0,
    }
}

/// Magazine size in rounds.
pub fn magazine(weapon: WeaponKind) -> f32 {
    match weapon {
        WeaponKind::MachineGun => 900.0,
        WeaponKind::Autocannon => 400.0,
        WeaponKind::Mortar => 150.0,
        _ => 0.0,
    }
}

/// Rounds of ammunition one shot uses.
pub fn ammo_per_shot(weapon: WeaponKind) -> f32 {
    match weapon {
        WeaponKind::MachineGun => 1.0,
        WeaponKind::Autocannon => 4.0,
        WeaponKind::Mortar => 12.0,
        _ => 0.0,
    }
}

/// What a structure shows above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Status {
    #[default]
    Ok = 0,
    /// The kit is in place and the site is building.
    Building = 1,
    /// Waiting for a worker to bring the builder kit.
    NeedsKit = 2,
    /// The Core's store is out of ore.
    NoOre = 3,
    /// Magazine empty: the gun cannot fire.
    NoAmmo = 4,
    LowAmmo = 5,
    /// No line brings ammunition.
    NoSupply = 6,
    /// No input.
    Starved = 7,
    /// Output has nowhere to go.
    Blocked = 8,
    /// A conveyor whose far end does not take its items.
    BackedUp = 9,
    Depleted = 10,
    /// A conveyor or building with no line where it needs one.
    Unlinked = 11,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Link {
    #[default]
    None,
    Node(u32),
    Belt(u32),
}

#[derive(Clone, Copy, Debug)]
pub struct BeltItem {
    pub kind: Item,
    /// Meters from the start; and last tick's, for drawing.
    pub pos: f32,
    pub prev: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Belt {
    pub from: Link,
    pub to: Link,
    pub len: f32,
    /// Front (closest to the end) first.
    pub items: VecDeque<BeltItem>,
    /// The front item is at the end and was not taken.
    pub stalled: bool,
}

impl Belt {
    pub fn capacity(&self) -> usize {
        (self.len / ITEM_GAP).floor() as usize + 1
    }

    fn can_insert(&self) -> bool {
        self.items.back().is_none_or(|it| it.pos >= ITEM_GAP)
    }
}

/// Economy state of one structure.
#[derive(Clone, Debug, Default)]
pub struct Eco {
    pub built: bool,
    /// A worker delivered the builder kit.
    pub kit: bool,
    /// Ore spent on construction, of `cost`.
    pub paid: f32,
    pub cost: f32,
    /// Rounds in the magazine (guns).
    pub mag: f32,
    /// Input stock per item kind (munitions plant ore).
    pub store: [u16; ITEMS],
    /// Items waiting to leave per kind.
    pub out: [u16; ITEMS],
    /// Conveyors entering and leaving.
    pub ins: Vec<u32>,
    pub outs: Vec<u32>,
    /// Round robin over `outs`.
    pub rr: u32,
    /// Production progress.
    pub timer: f32,
    pub status: Status,
    /// Item bits something downstream can use / upstream can send.
    pub wants: u8,
    pub provides: u8,
    pub belt: Option<Box<Belt>>,
    /// Factory build queue, and progress on its first entry.
    pub queue: Vec<UnitKind>,
    pub queue_paid: bool,
    pub queue_t: f32,
    /// Worker (unit id bits) on the way to this site; 0 for none.
    pub claimed: u64,
    /// Tick of the last hit taken.
    pub last_hit: u64,
    /// Deposit a drill mines.
    pub deposit: Option<usize>,
    /// Seconds without input (plant).
    pub starved_t: f32,
}

impl Eco {
    pub fn progress(&self) -> f32 {
        if self.built || self.cost <= 0.0 {
            1.0
        } else {
            (self.paid / self.cost).clamp(0.0, 1.0)
        }
    }
}

/// Item bits a node uses itself.
fn consumes(kind: StructKind) -> u8 {
    match kind {
        StructKind::Core => ORE | CRYSTAL,
        StructKind::MunitionsPlant => ORE,
        k if k.weapon().is_some() => AMMO,
        _ => 0,
    }
}

/// Item bits a node makes.
fn produces(kind: StructKind) -> u8 {
    match kind {
        StructKind::Core => ORE,
        StructKind::MunitionsPlant => AMMO,
        StructKind::DrillLarge | StructKind::DrillSmall => ORE,
        StructKind::CrystalDrill => CRYSTAL,
        _ => 0,
    }
}

/// Nodes that pass on what they do not use.
fn forwards(kind: StructKind) -> bool {
    matches!(kind, StructKind::Core | StructKind::Hub) || kind.weapon().is_some()
}

pub fn is_worker(kind: UnitKind) -> bool {
    matches!(kind, UnitKind::Crew | UnitKind::Bot)
}

/// Colony money: what the Core has refined and stored.
#[derive(Clone, Copy, Debug, Default)]
pub struct Bank {
    pub ore: f32,
    pub crystals: f32,
}

/// A conveyor placement, resolved against the structures there now.
#[derive(Clone, Debug)]
pub struct BeltPlan {
    pub a: V2,
    pub b: V2,
    pub from: Link,
    pub to: Link,
    pub cells: Vec<usize>,
    pub len: f32,
    pub cost: f32,
}

/// Snap distance for conveyor ends to belt ends, meters.
const BELT_SNAP: f32 = 2.0;

fn half_side(kind: StructKind) -> f32 {
    kind.footprint() as f32 * crate::terrain::NAV_CELL * 0.5
}

/// Building or gun at or next to `p`.
fn node_at(views: &[StructView], p: V2) -> Option<&StructView> {
    views
        .iter()
        .filter(|v| v.kind != StructKind::Wall && v.kind != StructKind::Conveyor)
        .filter(|v| {
            let c = V2::new(v.pos[0], v.pos[2]);
            let h = half_side(v.kind) + 1.0;
            (p.x - c.x).abs() <= h && (p.y - c.y).abs() <= h
        })
        .min_by(|a, b| {
            let da = V2::new(a.pos[0], a.pos[2]).dist2(p);
            let db = V2::new(b.pos[0], b.pos[2]).dist2(p);
            da.total_cmp(&db).then(a.id.cmp(&b.id))
        })
}

/// Resolves a conveyor from `a` to `b`. The start must be on a building
/// with a free output port or at the end of a conveyor that leads nowhere;
/// the end may be on a building with a free input, at the start of a
/// conveyor fed by nothing, or open ground (to continue from later).
pub fn plan_belt(
    t: &Terrain,
    cell_kind: &[u8],
    views: &[StructView],
    a: V2,
    b: V2,
) -> Result<BeltPlan, PlaceError> {
    let (a, from, from_kind) = if let Some(v) = node_at(views, a) {
        if v.free_out == 0 {
            return Err(PlaceError::NoPort);
        }
        (V2::new(v.pos[0], v.pos[2]), Link::Node(v.id), Some(v.kind))
    } else if let Some(v) = views
        .iter()
        .filter(|v| v.kind == StructKind::Conveyor && v.end_free)
        .filter(|v| V2::new(v.b[0], v.b[1]).dist(a) <= BELT_SNAP)
        .min_by(|x, y| {
            let dx = V2::new(x.b[0], x.b[1]).dist2(a);
            let dy = V2::new(y.b[0], y.b[1]).dist2(a);
            dx.total_cmp(&dy).then(x.id.cmp(&y.id))
        })
    {
        (V2::new(v.b[0], v.b[1]), Link::Belt(v.id), None)
    } else {
        return Err(PlaceError::NoStart);
    };
    let (b, to, to_kind) = if let Some(v) = node_at(views, b) {
        if Link::Node(v.id) == from {
            return Err(PlaceError::TooShort);
        }
        if v.free_in == 0 {
            return Err(PlaceError::NoPort);
        }
        (V2::new(v.pos[0], v.pos[2]), Link::Node(v.id), Some(v.kind))
    } else if let Some(v) = views
        .iter()
        .filter(|v| v.kind == StructKind::Conveyor && v.start_free)
        .filter(|v| Link::Belt(v.id) != from)
        .filter(|v| V2::new(v.a[0], v.a[1]).dist(b) <= BELT_SNAP)
        .min_by(|x, y| {
            let dx = V2::new(x.a[0], x.a[1]).dist2(b);
            let dy = V2::new(y.a[0], y.a[1]).dist2(b);
            dx.total_cmp(&dy).then(x.id.cmp(&y.id))
        })
    {
        (V2::new(v.a[0], v.a[1]), Link::Belt(v.id), None)
    } else {
        (b, Link::None, None)
    };
    let len = a.dist(b);
    if len < WALL_MIN {
        return Err(PlaceError::TooShort);
    }
    if len > WALL_MAX {
        return Err(PlaceError::TooLong);
    }
    let inside = |p: V2, at: V2, k: Option<StructKind>| {
        k.is_some_and(|k| {
            let h = half_side(k);
            (p.x - at.x).abs() < h && (p.y - at.y).abs() < h
        })
    };
    let mut cells = Vec::new();
    let mut on_wall = 0usize;
    for c in wall_cells(t, a, b) {
        if c == usize::MAX {
            return Err(PlaceError::OffMap);
        }
        let p = t.cell_center(c);
        if inside(p, a, from_kind) || inside(p, b, to_kind) {
            continue;
        }
        if t.blocked[c] {
            return Err(PlaceError::Rock);
        }
        match cell_kind[c] {
            NO_STRUCT => {}
            k if k == StructKind::Wall as u8 => on_wall += 1,
            _ => return Err(PlaceError::Occupied),
        }
        cells.push(c);
    }
    let wall_share = if cells.is_empty() {
        0.0
    } else {
        on_wall as f32 / cells.len() as f32
    };
    let cost = (len * BELT_ORE_PER_M * (1.0 - 0.5 * wall_share)).ceil();
    Ok(BeltPlan {
        a,
        b,
        from,
        to,
        cells,
        len,
        cost,
    })
}

/// The connection Auto placement would lay for a new node of `kind` at
/// `pos`: a straight conveyor to the nearest node that can feed it (or take
/// its output, for drills). Returns the conveyor's end points.
pub fn plan_link(
    t: &Terrain,
    cell_kind: &[u8],
    views: &[StructView],
    kind: StructKind,
    pos: V2,
) -> Option<BeltPlan> {
    let (ins, outs) = kind.ports();
    if ins == 0 && outs == 0 {
        return None;
    }
    let mut all: Vec<StructView> = views.to_vec();
    let me = StructView {
        id: u32::MAX,
        kind,
        pos: [pos.x, 0.0, pos.y],
        a: [pos.x, pos.y],
        b: [pos.x, pos.y],
        free_in: ins as u8,
        free_out: outs as u8,
        ..StructView::default()
    };
    all.push(me);
    let need = if kind.mines().is_some() {
        None
    } else {
        Some(match kind {
            StructKind::MunitionsPlant => ORE,
            StructKind::Hub => ORE | AMMO | CRYSTAL,
            _ => AMMO,
        })
    };
    let mut cands: Vec<&StructView> = views
        .iter()
        .filter(|v| v.kind != StructKind::Conveyor && v.kind != StructKind::Wall)
        .filter(|v| match need {
            // Feeds the new node: a free output and something to send.
            Some(bits) => {
                v.free_out > 0 && (v.provides & bits != 0 || produces(v.kind) & bits != 0)
            }
            // Takes a drill's output.
            None => v.free_in > 0 && (consumes(v.kind) & ORE != 0 || v.kind == StructKind::Hub),
        })
        .collect();
    cands.sort_by(|x, y| {
        let dx = V2::new(x.pos[0], x.pos[2]).dist2(pos);
        let dy = V2::new(y.pos[0], y.pos[2]).dist2(pos);
        dx.total_cmp(&dy).then(x.id.cmp(&y.id))
    });
    for v in cands.into_iter().take(6) {
        let other = V2::new(v.pos[0], v.pos[2]);
        let (a, b) = if need.is_some() {
            (other, pos)
        } else {
            (pos, other)
        };
        if let Ok(p) = plan_belt(t, cell_kind, &all, a, b) {
            let mine = if need.is_some() { p.to } else { p.from };
            if mine == Link::Node(u32::MAX) {
                return Some(p);
            }
        }
    }
    None
}

impl World {
    fn eco(&self, id: u32) -> Option<&Eco> {
        self.structure(id).map(|s| &s.eco)
    }

    fn eco_mut(&mut self, id: u32) -> Option<&mut Eco> {
        self.structures
            .get_mut(id as usize)
            .and_then(|s| s.as_mut())
            .map(|s| &mut s.eco)
    }

    /// Recomputes which item kinds each node and belt wants and provides.
    pub fn recompute_links(&mut self) {
        let n = self.structures.len();
        let mut wants = vec![0u8; n];
        let mut prov = vec![0u8; n];
        let link_bits = |l: Link, v: &[u8]| match l {
            Link::Node(x) | Link::Belt(x) => v.get(x as usize).copied().unwrap_or(0),
            Link::None => 0,
        };
        for _ in 0..(n + 2) {
            let mut changed = false;
            for id in 0..n {
                let Some(s) = &self.structures[id] else {
                    continue;
                };
                let e = &s.eco;
                let (w, p) = if !e.built {
                    (0, 0)
                } else if let Some(b) = &e.belt {
                    (link_bits(b.to, &wants), link_bits(b.from, &prov))
                } else {
                    let mut w = consumes(s.kind);
                    let mut p = produces(s.kind);
                    if forwards(s.kind) {
                        for &o in &e.outs {
                            w |= wants[o as usize];
                        }
                        for &i in &e.ins {
                            p |= prov[i as usize];
                        }
                    }
                    (w, p)
                };
                if w != wants[id] || p != prov[id] {
                    wants[id] = w;
                    prov[id] = p;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for (id, s) in self.structures.iter_mut().enumerate() {
            if let Some(s) = s {
                s.eco.wants = wants[id];
                s.eco.provides = prov[id];
            }
        }
        self.links_dirty = false;
    }

    /// Creates a conveyor from a plan and links it into the network.
    pub(crate) fn add_belt(&mut self, plan: BeltPlan, built: bool) -> u32 {
        let id = self.structures.len() as u32;
        let belt = Belt {
            from: plan.from,
            to: plan.to,
            len: plan.len,
            items: VecDeque::new(),
            stalled: false,
        };
        let mut s = Structure::new(
            id,
            StructKind::Conveyor,
            plan.a.lerp(plan.b, 0.5),
            plan.a,
            plan.b,
            (plan.b - plan.a).angle(),
            plan.cells.clone(),
        );
        s.eco.cost = plan.cost;
        s.eco.belt = Some(Box::new(belt));
        if built {
            s.finish();
        }
        self.structures.push(Some(s));
        match plan.from {
            Link::Node(n) => {
                if let Some(e) = self.eco_mut(n) {
                    e.outs.push(id);
                }
            }
            Link::Belt(b) => {
                if let Some(bb) = self.eco_mut(b).and_then(|e| e.belt.as_mut()) {
                    bb.to = Link::Belt(id);
                }
            }
            Link::None => {}
        }
        match plan.to {
            Link::Node(n) => {
                if let Some(e) = self.eco_mut(n) {
                    e.ins.push(id);
                }
            }
            Link::Belt(b) => {
                if let Some(bb) = self.eco_mut(b).and_then(|e| e.belt.as_mut()) {
                    bb.from = Link::Belt(id);
                }
            }
            Link::None => {}
        }
        let occ = std::sync::Arc::make_mut(&mut self.belt_occ);
        for &c in &plan.cells {
            occ[c] = id + 1;
        }
        self.links_dirty = true;
        id
    }

    /// Detaches a structure from the conveyor network before it is removed.
    pub(crate) fn unlink(&mut self, s: &Structure) {
        if let Some(b) = &s.eco.belt {
            match b.from {
                Link::Node(n) => {
                    if let Some(e) = self.eco_mut(n) {
                        e.outs.retain(|&x| x != s.id);
                    }
                }
                Link::Belt(x) => {
                    if let Some(bb) = self.eco_mut(x).and_then(|e| e.belt.as_mut()) {
                        bb.to = Link::None;
                    }
                }
                Link::None => {}
            }
            match b.to {
                Link::Node(n) => {
                    if let Some(e) = self.eco_mut(n) {
                        e.ins.retain(|&x| x != s.id);
                    }
                }
                Link::Belt(x) => {
                    if let Some(bb) = self.eco_mut(x).and_then(|e| e.belt.as_mut()) {
                        bb.from = Link::None;
                    }
                }
                Link::None => {}
            }
            let occ = std::sync::Arc::make_mut(&mut self.belt_occ);
            for &c in &s.cells {
                if occ[c] == s.id + 1 {
                    occ[c] = 0;
                }
            }
        }
        for &o in &s.eco.outs {
            if let Some(bb) = self.eco_mut(o).and_then(|e| e.belt.as_mut()) {
                bb.from = Link::None;
            }
        }
        for &i in &s.eco.ins {
            if let Some(bb) = self.eco_mut(i).and_then(|e| e.belt.as_mut()) {
                bb.to = Link::None;
            }
        }
        self.links_dirty = true;
    }

    /// A destroyed conveyor stays as a site to rebuild, links kept.
    pub(crate) fn wreck_belt(&mut self, id: u32) {
        let tick = self.tick;
        let Some(s) = self
            .structures
            .get_mut(id as usize)
            .and_then(|s| s.as_mut())
        else {
            return;
        };
        let at = s.pos;
        s.hp = s.max_hp() * 0.1;
        s.eco.built = false;
        s.eco.kit = false;
        s.eco.paid = 0.0;
        s.eco.claimed = 0;
        s.eco.last_hit = tick;
        if let Some(b) = s.eco.belt.as_mut() {
            b.items.clear();
            b.stalled = false;
        }
        self.links_dirty = true;
        let y = self.terrain.height_at(at);
        self.events.push(Event::StructureDied {
            id,
            kind: StructKind::Conveyor,
            at: [at.x, y, at.y],
        });
    }

    /// Whether `item` can be handed to `link` now; hands it over if so.
    fn deliver(&mut self, link: Link, item: Item) -> bool {
        match link {
            Link::None => false,
            Link::Belt(b) => {
                let Some(Some(s)) = self.structures.get_mut(b as usize) else {
                    return false;
                };
                if !s.eco.built {
                    return false;
                }
                let Some(belt) = s.eco.belt.as_mut() else {
                    return false;
                };
                if !belt.can_insert() {
                    return false;
                }
                belt.items.push_back(BeltItem {
                    kind: item,
                    pos: 0.0,
                    prev: 0.0,
                });
                true
            }
            Link::Node(n) => self.accept(n, item),
        }
    }

    /// A node takes an item off a belt.
    fn accept(&mut self, id: u32, item: Item) -> bool {
        let fwd = self.forward_bits(id);
        let infinite = self.infinite_ammo;
        let Some(Some(s)) = self.structures.get_mut(id as usize) else {
            return false;
        };
        let e = &mut s.eco;
        if !e.built {
            return false;
        }
        let k = item as usize;
        let forward = |e: &mut Eco| {
            if fwd & item.bit() != 0 && e.out.iter().sum::<u16>() < FORWARD_CAP {
                e.out[k] += 1;
                true
            } else {
                false
            }
        };
        match s.kind {
            StructKind::Core => match item {
                Item::Ore => {
                    self.bank.ore += 1.0;
                    true
                }
                Item::Crystal => {
                    self.bank.crystals += 1.0;
                    true
                }
                Item::Ammo => forward(e),
            },
            StructKind::MunitionsPlant => {
                if item == Item::Ore && e.store[k] < PLANT_STORE {
                    e.store[k] += 1;
                    true
                } else {
                    false
                }
            }
            StructKind::Hub => forward(e),
            kind if kind.weapon().is_some() => {
                let cap = magazine(kind.weapon().expect("armed"));
                if item == Item::Ammo && (e.mag + AMMO_PER_CRATE <= cap || infinite) {
                    e.mag = (e.mag + AMMO_PER_CRATE).min(cap);
                    true
                } else {
                    forward(e)
                }
            }
            _ => false,
        }
    }

    /// Item bits any of a node's outgoing belts wants.
    fn forward_bits(&self, id: u32) -> u8 {
        self.eco(id).map_or(0, |e| {
            e.outs
                .iter()
                .filter_map(|&o| self.eco(o))
                .fold(0, |m, b| m | b.wants)
        })
    }

    /// Serial economy work after combat: construction, production, belts,
    /// factories, statuses.
    pub fn economy_step(&mut self) {
        if self.links_dirty {
            self.recompute_links();
        }
        if self.debug {
            self.bank.ore = self.bank.ore.max(1_000_000.0);
            self.bank.crystals = self.bank.crystals.max(1_000_000.0);
        }
        self.construct();
        self.produce();
        self.move_belts();
        self.emit();
        self.factories();
        if self.links_dirty {
            self.recompute_links();
        }
        self.statuses();
    }

    fn construct(&mut self) {
        let debug = self.debug;
        let mut finished = false;
        for s in self.structures.iter_mut().flatten() {
            if s.eco.built {
                continue;
            }
            if debug {
                self.bank.ore -= (s.eco.cost - s.eco.paid).max(0.0).min(self.bank.ore);
                s.finish();
                finished = true;
                continue;
            }
            if !s.eco.kit {
                s.eco.status = Status::NeedsKit;
                continue;
            }
            let left = (s.eco.cost - s.eco.paid).max(0.0);
            let spend = (BUILD_RATE * TICK_DT).min(left).min(self.bank.ore.max(0.0));
            s.eco.paid += spend;
            self.bank.ore -= spend;
            s.hp = (s.hp + s.max_hp() * 0.9 * spend / s.eco.cost.max(1.0)).min(s.max_hp());
            if s.eco.paid >= s.eco.cost - 1e-3 {
                s.finish();
                finished = true;
            } else {
                s.eco.status = if spend <= 0.0 {
                    Status::NoOre
                } else {
                    Status::Building
                };
            }
        }
        if finished {
            self.links_dirty = true;
            self.recompute_links();
        }
    }

    fn produce(&mut self) {
        for i in 0..self.structures.len() {
            let Some(s) = self.structures[i].as_mut() else {
                continue;
            };
            if !s.eco.built {
                continue;
            }
            match s.kind {
                StructKind::DrillLarge | StructKind::DrillSmall | StructKind::CrystalDrill => {
                    let item = if s.kind == StructKind::CrystalDrill {
                        Item::Crystal
                    } else {
                        Item::Ore
                    };
                    let Some(d) = s.eco.deposit.and_then(|d| self.deposits.get_mut(d)) else {
                        continue;
                    };
                    let k = item as usize;
                    if s.eco.out[k] < OUT_CAP && d.amount >= 1.0 {
                        s.eco.timer += drill_rate(s.kind) * d.richness * TICK_DT;
                        while s.eco.timer >= 1.0 && s.eco.out[k] < OUT_CAP && d.amount >= 1.0 {
                            s.eco.timer -= 1.0;
                            s.eco.out[k] += 1;
                            d.amount -= 1.0;
                        }
                    }
                }
                StructKind::MunitionsPlant => {
                    let (o, a) = (Item::Ore as usize, Item::Ammo as usize);
                    if s.eco.store[o] > 0 && s.eco.out[a] < OUT_CAP {
                        s.eco.starved_t = 0.0;
                        s.eco.timer += PLANT_RATE * TICK_DT;
                        while s.eco.timer >= 1.0 && s.eco.store[o] > 0 && s.eco.out[a] < OUT_CAP {
                            s.eco.timer -= 1.0;
                            s.eco.store[o] -= 1;
                            s.eco.out[a] += 1;
                        }
                    } else if s.eco.store[o] == 0 {
                        s.eco.starved_t += TICK_DT;
                    }
                }
                _ => {}
            }
        }
    }

    fn move_belts(&mut self) {
        let step = BELT_SPEED * TICK_DT;
        for id in 0..self.structures.len() {
            let belt = match self.structures[id].as_mut() {
                Some(s) if s.eco.built && s.eco.belt.is_some() => s.eco.belt.take(),
                _ => continue,
            };
            let Some(mut belt) = belt else { continue };
            let len = belt.len;
            let mut limit = len;
            for it in belt.items.iter_mut() {
                it.prev = it.pos;
                it.pos = (it.pos + step).min(limit).max(it.pos);
                limit = it.pos - ITEM_GAP;
            }
            belt.stalled = false;
            if let Some(front) = belt.items.front().copied() {
                if front.pos >= len - 1e-3 {
                    if self.deliver(belt.to, front.kind) {
                        belt.items.pop_front();
                    } else {
                        belt.stalled = true;
                    }
                }
            }
            if let Some(s) = self.structures[id].as_mut() {
                s.eco.belt = Some(belt);
            }
        }
    }

    /// Nodes put items onto their outgoing belts, round robin.
    fn emit(&mut self) {
        for id in 0..self.structures.len() as u32 {
            let (outs, rr, kind) = match self.structure(id) {
                Some(s) if s.eco.built && !s.eco.outs.is_empty() => {
                    (s.eco.outs.clone(), s.eco.rr, s.kind)
                }
                _ => continue,
            };
            let n = outs.len();
            for k in 0..n {
                let bid = outs[(rr as usize + k) % n];
                let Some(b) = self.structure(bid) else {
                    continue;
                };
                let ready =
                    b.eco.built && b.eco.belt.as_ref().is_some_and(|belt| belt.can_insert());
                if !ready {
                    continue;
                }
                let wants = b.eco.wants;
                let s = self.structure(id).expect("listed node exists");
                // Stock first (products and items passing through), then
                // ore from the Core's store.
                let mut pick = Item::ALL
                    .into_iter()
                    .find(|it| s.eco.out[*it as usize] > 0 && wants & it.bit() != 0);
                let from_bank = pick.is_none()
                    && kind == StructKind::Core
                    && wants & ORE != 0
                    && self.bank.ore >= 1.0;
                if from_bank {
                    pick = Some(Item::Ore);
                }
                let Some(item) = pick else {
                    continue;
                };
                if from_bank {
                    self.bank.ore -= 1.0;
                } else if let Some(e) = self.eco_mut(id) {
                    e.out[item as usize] -= 1;
                }
                if let Some(belt) = self.eco_mut(bid).and_then(|e| e.belt.as_mut()) {
                    belt.items.push_back(BeltItem {
                        kind: item,
                        pos: 0.0,
                        prev: 0.0,
                    });
                }
                if let Some(e) = self.eco_mut(id) {
                    e.rr = e.rr.wrapping_add(1);
                }
            }
        }
    }

    fn factories(&mut self) {
        let debug = self.debug;
        let mut spawns: Vec<(UnitKind, V2, f32)> = Vec::new();
        for s in self.structures.iter_mut().flatten() {
            if s.kind != StructKind::Factory || !s.eco.built || s.eco.queue.is_empty() {
                continue;
            }
            if !s.eco.queue_paid {
                if self.bank.ore >= BOT_ORE {
                    self.bank.ore -= BOT_ORE;
                    s.eco.queue_paid = true;
                } else {
                    s.eco.status = Status::NoOre;
                    continue;
                }
            }
            s.eco.queue_t += TICK_DT * if debug { 10.0 } else { 1.0 };
            if s.eco.queue_t >= BOT_TIME {
                let kind = s.eco.queue.remove(0);
                s.eco.queue_paid = false;
                s.eco.queue_t = 0.0;
                let out = V2::from_angle(s.yaw) * 6.0;
                spawns.push((kind, s.pos + out, s.yaw));
            }
        }
        for (kind, p, h) in spawns {
            let p = self.open_point(p);
            self.units.spawn(kind, p, h);
        }
    }

    fn statuses(&mut self) {
        let infinite = self.infinite_ammo;
        for s in self.structures.iter_mut().flatten() {
            let e = &mut s.eco;
            if !e.built {
                if !e.kit && e.status != Status::NeedsKit {
                    e.status = Status::NeedsKit;
                }
                continue;
            }
            e.status = match s.kind {
                StructKind::Conveyor => {
                    let b = e.belt.as_ref().expect("conveyor has a belt");
                    if b.to == Link::None {
                        Status::Unlinked
                    } else if b.stalled && b.items.len() + 1 >= b.capacity() {
                        Status::BackedUp
                    } else {
                        Status::Ok
                    }
                }
                StructKind::DrillLarge | StructKind::DrillSmall | StructKind::CrystalDrill => {
                    let k = if s.kind == StructKind::CrystalDrill {
                        Item::Crystal
                    } else {
                        Item::Ore
                    } as usize;
                    if e.deposit.is_some_and(|d| self.deposits[d].amount < 1.0) {
                        Status::Depleted
                    } else if e.outs.is_empty() {
                        Status::Unlinked
                    } else if e.out[k] >= OUT_CAP {
                        Status::Blocked
                    } else {
                        Status::Ok
                    }
                }
                StructKind::MunitionsPlant => {
                    if e.out[Item::Ammo as usize] >= OUT_CAP {
                        Status::Blocked
                    } else if e.starved_t > 2.0 {
                        Status::Starved
                    } else {
                        Status::Ok
                    }
                }
                StructKind::Factory if !e.queue.is_empty() && !e.queue_paid => Status::NoOre,
                kind if kind.weapon().is_some() => {
                    let w = kind.weapon().expect("armed");
                    if infinite {
                        Status::Ok
                    } else if e.mag < ammo_per_shot(w) {
                        Status::NoAmmo
                    } else if e.provides & AMMO == 0 {
                        Status::NoSupply
                    } else if e.mag < magazine(w) * 0.3 {
                        Status::LowAmmo
                    } else {
                        Status::Ok
                    }
                }
                StructKind::Hub => {
                    if e.out.iter().sum::<u16>() >= FORWARD_CAP {
                        Status::Blocked
                    } else {
                        Status::Ok
                    }
                }
                _ => Status::Ok,
            };
        }
    }

    /// Where a worker should stand to work on a structure.
    fn work_spot(&self, s: &Structure, from: V2) -> V2 {
        let p = if s.kind == StructKind::Wall || s.kind == StructKind::Conveyor {
            let (_, t) = point_segment(from, s.a, s.b);
            let q = s.a.lerp(s.b, t);
            q + (from - q).norm() * 1.5
        } else {
            s.pos + (from - s.pos).norm() * (half_side(s.kind) + 1.5)
        };
        self.open_point(p)
    }

    /// Serial worker logic before steering: crew flee, jobs are handed
    /// out, and workers at their spot deliver kits and repair.
    pub fn workers_step(&mut self) {
        let tick = self.tick;
        // Drop claims whose worker died or moved on.
        let mut claims: Vec<(u32, u64)> = Vec::new();
        for s in self.structures.iter().flatten() {
            if s.eco.claimed != 0 {
                claims.push((s.id, s.eco.claimed));
            }
        }
        for (id, c) in claims {
            let ok = self
                .units
                .index_of(crate::units::UnitId::from_bits(c))
                .is_some_and(|i| self.units.job[i] == id + 1);
            if !ok {
                if let Some(e) = self.eco_mut(id) {
                    e.claimed = 0;
                }
            }
        }

        // Crew run for the Core when the Hive is close.
        if tick.is_multiple_of(5) {
            let core = self.core_id.map(|_| self.core_pos);
            for i in 0..self.units.len() {
                if self.units.kind[i] != UnitKind::Crew {
                    continue;
                }
                let p = self.units.pos[i];
                let u = &self.units;
                let near = self.grid.nearest(p, FLEE_RANGE, &u.pos, |j| {
                    j < u.len() && u.team[j] == crate::kinds::Team::Hive
                });
                if near.is_some() {
                    if let Some(c) = core {
                        if p.dist(c) > 12.0 {
                            let t = self.open_point(c + (p - c).norm() * 8.0);
                            self.units.order[i] = Order::Move(t);
                            self.units.waypoints[i].clear();
                            self.units.job[i] = 0;
                        }
                    }
                }
            }
        }

        // Work at the spot.
        let debug = self.debug;
        for i in 0..self.units.len() {
            let job = self.units.job[i];
            if job == 0 || self.units.order[i] != Order::Idle {
                continue;
            }
            let id = job - 1;
            let at = self.units.job_at[i];
            let near = self.units.pos[i].dist(at) <= WORK_REACH;
            let Some(s) = self
                .structures
                .get_mut(id as usize)
                .and_then(|s| s.as_mut())
            else {
                self.units.job[i] = 0;
                continue;
            };
            if !near {
                // Could not get there.
                self.units.job[i] = 0;
                s.eco.claimed = 0;
                continue;
            }
            if !s.eco.built {
                s.eco.kit = true;
                s.eco.claimed = 0;
                self.units.job[i] = 0;
            } else if s.hp < s.max_hp() {
                let mut heal = REPAIR_RATE * TICK_DT;
                heal = heal.min(s.max_hp() - s.hp);
                if !debug {
                    heal = heal.min(self.bank.ore.max(0.0) / REPAIR_ORE_PER_HP);
                    self.bank.ore -= heal * REPAIR_ORE_PER_HP;
                }
                s.hp += heal;
                if s.hp >= s.max_hp() - 1e-3 || heal <= 0.0 {
                    s.eco.claimed = 0;
                    self.units.job[i] = 0;
                }
            } else {
                s.eco.claimed = 0;
                self.units.job[i] = 0;
            }
        }

        // Hand out jobs a few times a second.
        if !tick.is_multiple_of(10) {
            return;
        }
        let mut jobs: Vec<(u8, u32)> = Vec::new();
        for s in self.structures.iter().flatten() {
            if s.eco.claimed != 0 {
                continue;
            }
            let belt = s.kind == StructKind::Conveyor;
            if !s.eco.built {
                if !s.eco.kit && !debug {
                    jobs.push((if belt { 0 } else { 1 }, s.id));
                }
            } else if s.hp < s.max_hp() * 0.95 && tick.saturating_sub(s.eco.last_hit) > REPAIR_DELAY
            {
                jobs.push((if belt { 2 } else { 3 }, s.id));
            }
        }
        if jobs.is_empty() {
            return;
        }
        jobs.sort_unstable();
        let mut free: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                is_worker(self.units.kind[i])
                    && self.units.job[i] == 0
                    && self.units.order[i] == Order::Idle
            })
            .collect();
        for (_, id) in jobs {
            if free.is_empty() {
                break;
            }
            let s = self.structure(id).expect("listed structure exists");
            let (k, _) = free
                .iter()
                .enumerate()
                .map(|(k, &i)| (k, self.units.pos[i].dist2(s.pos)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .expect("free is not empty");
            let i = free.swap_remove(k);
            let spot = self.work_spot(s, self.units.pos[i]);
            self.units.job[i] = id + 1;
            self.units.job_at[i] = spot;
            self.units.order[i] = Order::Move(spot);
            self.units.waypoints[i].clear();
            let bits = self.units.id[i].to_bits();
            if let Some(e) = self.eco_mut(id) {
                e.claimed = bits;
            }
        }
    }

    /// Queue a unit at a factory.
    pub fn queue_unit(&mut self, factory: u32, kind: UnitKind) {
        if let Some(Some(s)) = self.structures.get_mut(factory as usize) {
            if s.kind == StructKind::Factory && s.eco.queue.len() < QUEUE_MAX {
                s.eco.queue.push(kind);
            }
        }
    }

    /// Remove the last queued unit; refunds it if it was paid for.
    pub fn cancel_unit(&mut self, factory: u32) {
        if let Some(Some(s)) = self.structures.get_mut(factory as usize) {
            if s.kind == StructKind::Factory && !s.eco.queue.is_empty() {
                s.eco.queue.pop();
                if s.eco.queue.is_empty() && s.eco.queue_paid {
                    s.eco.queue_paid = false;
                    s.eco.queue_t = 0.0;
                    self.bank.ore += BOT_ORE;
                }
            }
        }
    }

    /// Total rounds in magazines and the most they hold.
    pub fn ammo_totals(&self) -> (f32, f32) {
        self.structures
            .iter()
            .flatten()
            .filter_map(|s| s.kind.weapon().map(|w| (s.eco.mag, magazine(w))))
            .fold((0.0, 0.0), |(a, b), (m, c)| (a + m, b + c))
    }
}

/// Whether a drill of `kind` may stand at `p`, and on which deposit.
pub fn deposit_for(deposits: &[crate::map::Deposit], kind: StructKind, p: V2) -> Option<usize> {
    let want: Resource = kind.mines()?;
    deposits
        .iter()
        .position(|d| d.kind == want && d.pos.dist(p) <= d.radius)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::tick::step;

    fn landed() -> World {
        let mut w = World::flat(5);
        w.apply(&Command::Land(0));
        w
    }

    fn ids(w: &World, kind: StructKind) -> Vec<u32> {
        w.structures
            .iter()
            .flatten()
            .filter(|s| s.kind == kind)
            .map(|s| s.id)
            .collect()
    }

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * crate::TICK_HZ as f32) as usize {
            step(w);
        }
    }

    /// The conveyor whose start is node `from` and end is node `to`.
    fn belt_between(w: &World, from: u32, to: u32) -> Option<u32> {
        w.structures.iter().flatten().find_map(|s| {
            let b = s.eco.belt.as_ref()?;
            (b.from == Link::Node(from) && b.to == Link::Node(to)).then_some(s.id)
        })
    }

    #[test]
    fn landing_builds_a_small_supplied_base() {
        let w = landed();
        assert!(w.core_id.is_some());
        assert_eq!(ids(&w, StructKind::MachineGun).len(), 2);
        assert_eq!(ids(&w, StructKind::Conveyor).len(), 4);
        assert!(ids(&w, StructKind::Wall).is_empty());
        let mg = ids(&w, StructKind::MachineGun);
        for id in &mg {
            let e = &w.structure(*id).unwrap().eco;
            assert!(e.built && e.provides & AMMO != 0, "gun {id} not supplied");
        }
        assert!(w.spawner.enabled);
        assert!(w.spawner.next_wave_in(w.tick).unwrap() >= 299.0);
        assert_eq!(w.count_team(crate::kinds::Team::Hive), 0);
    }

    #[test]
    fn ore_flows_to_the_core_and_ammunition_to_the_guns() {
        let mut w = landed();
        let mg = ids(&w, StructKind::MachineGun);
        for id in &mg {
            w.structures[*id as usize].as_mut().unwrap().eco.mag = 0.0;
        }
        let ore0 = w.bank.ore;
        run(&mut w, 60.0);
        let items: usize = w
            .structures
            .iter()
            .flatten()
            .filter_map(|s| s.eco.belt.as_ref())
            .map(|b| b.items.len())
            .sum();
        assert!(items > 0, "nothing on the belts");
        for id in &mg {
            let m = w.structure(*id).unwrap().eco.mag;
            assert!(m >= 200.0, "gun {id} magazine {m}");
        }
        // The drill makes 3 ore/s; the plant uses up to 2/s while the
        // magazines fill. The store must not have fallen much.
        assert!(w.bank.ore > ore0 - 50.0, "ore {} from {ore0}", w.bank.ore);
    }

    #[test]
    fn guns_go_silent_when_the_line_is_cut_and_fire_again_once_repaired() {
        let mut w = landed();
        let plant = ids(&w, StructKind::MunitionsPlant)[0];
        let mg = ids(&w, StructKind::MachineGun);
        let (mg1, mg2) = (mg[0], mg[1]);
        let line = belt_between(&w, plant, mg1).expect("plant feeds the first gun");
        // Cut the line and empty the magazines.
        w.apply(&Command::Demolish(line));
        for id in &mg {
            w.structures[*id as usize].as_mut().unwrap().eco.mag = 0.0;
        }
        // Drones in range, held in place.
        let shots = |w: &mut World, secs: f32| -> usize {
            let mut n = 0;
            for _ in 0..(secs * crate::TICK_HZ as f32) as usize {
                w.apply(&Command::KillTeam(crate::kinds::Team::Hive));
                w.apply(&Command::Spawn {
                    kind: UnitKind::Drone,
                    center: V2::new(40.0, 0.0),
                    count: 3,
                    spread: 2.0,
                });
                step(w);
                n += w
                    .events
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            Event::Shot {
                                weapon: WeaponKind::MachineGun,
                                ..
                            }
                        )
                    })
                    .count();
            }
            n
        };
        assert_eq!(shots(&mut w, 20.0), 0, "guns fired with empty magazines");
        let s = w.structure(mg1).unwrap();
        assert_eq!(s.eco.status, Status::NoAmmo);
        assert_eq!(s.eco.provides & AMMO, 0);
        // Lay the line again; crew bring the kit and it builds.
        let a = w.structure(plant).unwrap().pos;
        let b = w.structure(mg1).unwrap().pos;
        w.apply(&Command::Place {
            kind: StructKind::Conveyor,
            a,
            b,
            yaw: 0.0,
        });
        w.apply(&Command::KillTeam(crate::kinds::Team::Hive));
        run(&mut w, 40.0);
        let new_line = belt_between(&w, plant, mg1).expect("line laid again");
        assert!(w.structure(new_line).unwrap().eco.built, "line not rebuilt");
        assert!(w.structure(mg1).unwrap().eco.mag > 0.0);
        assert!(shots(&mut w, 10.0) > 0, "guns silent after the repair");
        assert!(w.structure(mg2).is_some());
    }

    #[test]
    fn conveyors_need_a_start_and_free_ports() {
        let mut w = landed();
        let core = w.core_id.unwrap();
        let cp = w.structure(core).unwrap().pos;
        // Open ground to open ground: no start.
        let r = w.place(
            StructKind::Conveyor,
            V2::new(-40.0, -40.0),
            V2::new(-30.0, -40.0),
            0.0,
        );
        assert_eq!(r, Err(PlaceError::NoStart));
        // A drill has no inputs: a line cannot end there.
        let drill = ids(&w, StructKind::DrillLarge)[0];
        let dp = w.structure(drill).unwrap().pos;
        let mid = cp + V2::new(-20.0, 10.0);
        let first = w.place(StructKind::Conveyor, cp, mid, 0.0).unwrap();
        // Continuing from the end of a conveyor joins it.
        let second = w
            .place(StructKind::Conveyor, mid, mid + V2::new(0.0, 12.0), 0.0)
            .unwrap();
        let b1 = w.structure(first).unwrap().eco.belt.as_ref().unwrap();
        assert_eq!(b1.to, Link::Belt(second));
        let r = w.place(StructKind::Conveyor, mid + V2::new(0.0, 12.0), dp, 0.0);
        assert_eq!(r, Err(PlaceError::NoPort), "a drill takes no input");
        // A machine gun has two inputs; the plant feeds one already.
        let mg = ids(&w, StructKind::MachineGun)[1];
        let gp = w.structure(mg).unwrap().pos;
        assert!(w.place(StructKind::Conveyor, cp, gp, 0.0).is_ok());
        let r = w.place(StructKind::Conveyor, cp + V2::new(0.0, -3.0), gp, 0.0);
        assert_eq!(r, Err(PlaceError::NoPort));
    }

    #[test]
    fn crew_carry_the_kit_and_the_site_builds_from_the_store() {
        let mut w = landed();
        let p = V2::new(-30.0, 30.0);
        let id = w.place(StructKind::MachineGun, p, p, 0.0).unwrap();
        let ore0 = w.bank.ore;
        assert!(!w.structure(id).unwrap().eco.built);
        run(&mut w, 30.0);
        let s = w.structure(id).unwrap();
        assert!(s.eco.kit, "no worker brought the kit");
        assert!(s.eco.built, "site not finished: {:?}", s.eco.status);
        // The gun cost 120 ore; the drill keeps adding ore meanwhile.
        assert!(s.eco.mag == 0.0);
        assert!(w.bank.ore < ore0 + 3.0 * 30.0 + 10.0 - 120.0 + 60.0);
    }

    #[test]
    fn sites_wait_for_ore_and_debug_mode_builds_at_once() {
        let mut w = landed();
        w.bank.ore = 0.0;
        // Starve the store: no drill output reaches the Core.
        let drill = ids(&w, StructKind::DrillLarge)[0];
        w.apply(&Command::Demolish(drill));
        w.bank.ore = 0.0;
        let p = V2::new(-30.0, 30.0);
        let id = w.place(StructKind::Autocannon, p, p, 0.0).unwrap();
        run(&mut w, 30.0);
        let s = w.structure(id).unwrap();
        assert!(!s.eco.built);
        assert_eq!(s.eco.status, Status::NoOre);
        w.apply(&Command::Debug(true));
        step(&mut w);
        assert!(w.structure(id).unwrap().eco.built);
        assert!(w.bank.ore > 100_000.0);
    }

    #[test]
    fn the_factory_builds_a_bot_that_works() {
        let mut w = landed();
        let f = ids(&w, StructKind::Factory)[0];
        w.apply(&Command::QueueUnit {
            factory: f,
            kind: UnitKind::Bot,
        });
        let before = w.bank.ore;
        run(&mut w, BOT_TIME + 1.0);
        let bots = (0..w.units.len())
            .filter(|&i| w.units.kind[i] == UnitKind::Bot)
            .count();
        assert_eq!(bots, 1);
        assert!(w.bank.ore < before + 3.0 * (BOT_TIME + 1.0));
    }

    #[test]
    fn drones_wreck_conveyors_and_crew_rebuild_them() {
        let mut w = landed();
        let plant = ids(&w, StructKind::MunitionsPlant)[0];
        let core = w.core_id.unwrap();
        let line = belt_between(&w, core, plant).unwrap();
        w.structures[line as usize].as_mut().unwrap().hp = 0.0;
        // Destroyed this tick: becomes a wreck to rebuild.
        step(&mut w);
        let s = w.structure(line).expect("wreck kept");
        assert!(!s.eco.built);
        run(&mut w, 30.0);
        assert!(w.structure(line).unwrap().eco.built, "wreck not rebuilt");
    }
}
