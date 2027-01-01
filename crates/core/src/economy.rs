//! Resources, conveyors, production, construction and the crew who build.
//!
//! Ore, crystals and ammunition move as single items on conveyors. A
//! conveyor is a straight belt from one node (a building, hub or turret) or
//! belt end to another. It has two lines side by side: one for ammunition,
//! one for ore and crystals. Each runs whichever way the network needs (see
//! `lines`) and backs up on its own. Items keep a minimum gap, so a line
//! carries at most `BELT_SPEED / ITEM_GAP` items a second and backs up when
//! the far end does not take them. Turrets pass both lines on; how many
//! items a second depends on the turret's size.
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
//!
//! The network (conveyors and hubs) joined to the Core needs no kit: it
//! builds outward from the nearest finished part, one piece after another,
//! and faster while a worker stands by it. A conveyor the Hive destroyed
//! still waits for a worker to start its repair.

use std::collections::VecDeque;

use crate::kinds::UnitKind;
use crate::map::Resource;
use crate::math::{point_segment, V2};
use crate::miners::PLAYER;
use crate::power::Tier;
use crate::snapshot::StructView;
use crate::structures::{wall_cells, PlaceError, StructKind, Structure, WALL_MAX, WALL_MIN};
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
pub const ALL_ITEMS: u8 = ORE | CRYSTAL | AMMO;

impl Item {
    pub const ALL: [Item; ITEMS] = [Item::Ore, Item::Crystal, Item::Ammo];

    pub fn bit(self) -> u8 {
        1 << self as u8
    }

    /// The conveyor line it rides on.
    pub fn line(self) -> usize {
        match self {
            Item::Ammo => LINE_AMMO,
            Item::Ore | Item::Crystal => LINE_RES,
        }
    }
}

/// Lines on every conveyor: ammunition, and resources (ore and crystals).
pub const LINES: usize = 2;
pub const LINE_AMMO: usize = 0;
pub const LINE_RES: usize = 1;
/// Item bits each line carries.
pub const LINE_BITS: [u8; LINES] = [AMMO, ORE | CRYSTAL];
/// How far each line runs from the middle of the belt, meters.
pub const LINE_OFFSET: f32 = 0.28;

/// Belt speed, meters per second.
pub const BELT_SPEED: f32 = 2.0;
/// Minimum gap between items on a belt, meters.
pub const ITEM_GAP: f32 = 0.5;
pub const AMMO_PER_CRATE: f32 = 25.0;
/// Ore a site draws per second while it builds itself.
pub const BUILD_RATE: f32 = 25.0;
/// Meters of conveyor built per second with no worker near.
pub const BELT_BUILD_SPEED: f32 = 4.0;
/// How many times faster the network builds with a worker near. Hubs build
/// at [`BUILD_RATE`] with a worker, and this many times slower without.
pub const WORKER_BUILD_FACTOR: f32 = 3.0;
/// A worker this close to a conveyor's line or a hub's edge speeds it up,
/// meters.
pub const HELP_REACH: f32 = 6.0;
/// HP a worker restores per second, and the ore each HP costs.
pub const REPAIR_RATE: f32 = 40.0;
pub const REPAIR_ORE_PER_HP: f32 = 0.05;
/// Ore in the Core's store when the colony lands.
pub const START_ORE: f32 = 1500.0;
/// Items per line a hub or turret holds while passing them on.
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
/// Sites this close to the Core build from its store, meters.
pub const CORE_REACH: f32 = 64.0;
/// Sites this close to a depot build from the depot's stock, and guns this
/// close draw ammunition from it, meters.
pub const DEPOT_REACH: f32 = 32.0;
/// A new depot's target stock: ore, and ammunition crates.
pub const DEPOT_ORE: u16 = 300;
pub const DEPOT_AMMO: u16 = 24;
/// Crates a depot hands out per resupply pass (every half second).
const RESUPPLY_CRATES: u16 = 2;
/// Guns below this magazine fill are resupplied by a depot.
const RESUPPLY_BELOW: f32 = 0.7;

/// What a site's area needs, shown on the Core and on depots.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum SiteStatus {
    #[default]
    None = 0,
    /// Built, and ammunition arrives by conveyor.
    SelfSustaining = 1,
    /// Guns or the depot run low with no line bringing ammunition.
    NeedsSupply = 2,
    /// Sites in the area are still being built.
    UnderConstruction = 3,
}

impl SiteStatus {
    pub fn name(self) -> &'static str {
        match self {
            SiteStatus::None => "",
            SiteStatus::SelfSustaining => "self-sustaining",
            SiteStatus::NeedsSupply => "needs supply",
            SiteStatus::UnderConstruction => "under construction",
        }
    }
}

/// Where a site draws construction ore from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    /// The Core's store.
    Bank,
    /// A depot's stock.
    Depot(u32),
}

/// Production over the last minute, by second.
#[derive(Clone, Debug, Default)]
pub struct Prod {
    /// Ore mined, crystals mined, rounds made, rounds fired, ore spent on
    /// construction and repair, this second.
    pub now: [f32; PROD_STATS],
    pub hist: VecDeque<[f32; PROD_STATS]>,
    /// Since landing.
    pub total: [f32; PROD_STATS],
    /// Totals per whole minute, oldest first, the last [`PROD_MINUTES`];
    /// and the minute being counted, with its seconds so far.
    pub minutes: VecDeque<[f32; PROD_STATS]>,
    pub minute: [f32; PROD_STATS],
    pub minute_s: u32,
}

/// Whole minutes kept in [`Prod::minutes`].
pub const PROD_MINUTES: usize = 30;

pub const PROD_STATS: usize = 5;
/// Entries in [`World::ratios`].
pub const RATIOS: usize = 5;
pub const P_ORE: usize = 0;
pub const P_CRYSTAL: usize = 1;
pub const P_AMMO_MADE: usize = 2;
pub const P_AMMO_USED: usize = 3;
pub const P_ORE_SPENT: usize = 4;

impl Prod {
    pub fn add(&mut self, k: usize, v: f32) {
        self.now[k] += v;
        self.total[k] += v;
    }

    /// Closes a second.
    pub fn roll(&mut self) {
        self.hist.push_back(self.now);
        if self.hist.len() > 60 {
            self.hist.pop_front();
        }
        for k in 0..PROD_STATS {
            self.minute[k] += self.now[k];
        }
        self.minute_s += 1;
        if self.minute_s >= 60 {
            self.minutes.push_back(self.minute);
            if self.minutes.len() > PROD_MINUTES {
                self.minutes.pop_front();
            }
            self.minute = [0.0; PROD_STATS];
            self.minute_s = 0;
        }
        self.now = [0.0; PROD_STATS];
    }

    /// Totals over the last minute.
    pub fn last_minute(&self) -> [f32; PROD_STATS] {
        let mut out = self.now;
        for h in &self.hist {
            for k in 0..PROD_STATS {
                out[k] += h[k];
            }
        }
        out
    }
}

/// Minutes a large drill at richness 1 takes to empty a landing site's vein.
pub const LARGE_DRILL_MINUTES: f32 = 20.0;

/// Ore per second from a drill at richness 1, at full power. `vein` is the
/// ore the map's landing site veins started with: a large drill empties that
/// much in `large_drill_minutes` (tuning file).
pub fn drill_rate(kind: StructKind, vein: f32) -> f32 {
    match kind {
        StructKind::DrillLarge => vein / (crate::tuning::get().large_drill_minutes * 60.0),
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
        WeaponKind::HeavyCannon => 120.0,
        WeaponKind::Gatling => 2000.0,
        WeaponKind::Flame => 600.0,
        _ => 0.0,
    }
}

/// Rounds of ammunition one shot uses.
pub fn ammo_per_shot(weapon: WeaponKind) -> f32 {
    match weapon {
        WeaponKind::MachineGun => 1.0,
        WeaponKind::Autocannon => 4.0,
        WeaponKind::Mortar => 12.0,
        WeaponKind::HeavyCannon => 10.0,
        WeaponKind::Gatling => 2.0,
        WeaponKind::Flame => 1.0,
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
    /// A site with neither the Core nor a depot in reach to build from.
    OutOfReach = 12,
    /// The colony is short of power: it works slowly or not at all.
    NoPower = 13,
    /// Output is full and no conveyor leaving carries it to anything that
    /// takes it.
    NoRoute = 14,
    /// A conveyor or hub the finished network has not reached yet.
    Waiting = 15,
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

/// One of a conveyor's two lines.
#[derive(Clone, Debug, Default)]
pub struct Line {
    /// 1 runs from the conveyor's start to its end, -1 back; 0 not in use.
    pub flow: i8,
    /// Set when the direction changed and strays are not cleared yet.
    pub turned: bool,
    /// Front (closest to where it runs to) first; positions count from
    /// where the line runs from.
    pub items: VecDeque<BeltItem>,
    /// The front item is at the end and was not taken.
    pub stalled: bool,
    /// Items delivered since the last rate update, items per minute
    /// delivered (smoothed over about 5 s), and the share of recent time
    /// the front item waited at the end (smoothed the same way).
    pub moved: u16,
    pub rate: f32,
    pub stall: f32,
}

impl Line {
    /// Turns the line to run `flow` on a conveyor `len` meters long; items
    /// on it stay where they are.
    pub(crate) fn set_flow(&mut self, flow: i8, len: f32) {
        if flow == self.flow {
            return;
        }
        if (flow < 0) != (self.flow < 0) {
            self.items = self
                .items
                .iter()
                .rev()
                .map(|it| BeltItem {
                    kind: it.kind,
                    pos: len - it.pos,
                    prev: len - it.pos,
                })
                .collect();
        }
        self.flow = flow;
        self.turned = true;
    }

    fn can_insert(&self, gap: f32) -> bool {
        self.flow != 0 && self.items.back().is_none_or(|it| it.pos >= gap)
    }

    fn push(&mut self, kind: Item) {
        self.items.push_back(BeltItem {
            kind,
            pos: 0.0,
            prev: 0.0,
        });
    }
}

#[derive(Clone, Debug, Default)]
pub struct Belt {
    pub from: Link,
    pub to: Link,
    pub len: f32,
    /// Ammunition and resources (`LINE_AMMO`, `LINE_RES`).
    pub lines: [Line; LINES],
    /// Meters per second, and the gap between items on a line (smaller with
    /// parallel belts).
    pub speed: f32,
    pub gap: f32,
    /// Deck along the belt (see `Terrain::deck_path`): the height and
    /// sideways zigzag where items ride.
    pub deck: crate::terrain::DeckPath,
}

impl Belt {
    pub fn capacity(&self) -> usize {
        (self.len / self.gap).floor() as usize + 1
    }

    /// Most items per minute each line can carry.
    pub fn max_rate(&self) -> f32 {
        self.speed / self.gap * 60.0
    }

    /// Where a line runs from and to; None when it is not in use.
    fn ends(&self, line: usize) -> Option<(Link, Link)> {
        match self.lines[line].flow {
            0 => None,
            f if f > 0 => Some((self.from, self.to)),
            _ => Some((self.to, self.from)),
        }
    }
}

/// Economy state of one structure.
#[derive(Clone, Debug, Default)]
pub struct Eco {
    pub built: bool,
    /// A worker delivered the builder kit.
    pub kit: bool,
    /// Conveyors and hubs: the finished network has not reached it yet.
    pub waits: bool,
    /// Conveyors: it is built from its end toward its start.
    pub from_end: bool,
    /// Conveyors: destroyed by the Hive; a worker has to start the repair.
    pub wreck: bool,
    /// Conveyors and hubs being built: a worker stands by.
    pub helped: bool,
    /// Ore spent on construction, of `cost`.
    pub paid: f32,
    pub cost: f32,
    /// Rounds in the magazine (guns).
    pub mag: f32,
    /// Input stock per item kind (munitions plant ore).
    pub store: [u16; ITEMS],
    /// Items waiting to leave per kind.
    pub out: [u16; ITEMS],
    /// Conveyors whose end and start is here. Their lines run either way.
    pub ins: Vec<u32>,
    pub outs: Vec<u32>,
    /// Round robin over the conveyors, per line.
    pub rr: [u32; LINES],
    /// Turrets: items per line it may pass on now (see
    /// `StructKind::line_rate`).
    pub pass: [f32; LINES],
    /// Production progress.
    pub timer: f32,
    pub status: Status,
    /// Item bits something downstream can use / upstream can send.
    pub wants: u8,
    pub provides: u8,
    /// Item bits something downstream other than the Core uses: what the
    /// Core sends ore from its store for.
    pub draws: u8,
    /// Item bits that can be had here if something asks for them.
    pub reach: u8,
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
    /// Item bits this hub or conveyor does not let through.
    pub block: u8,
    /// Hubs: fill outputs in order instead of splitting evenly.
    pub priority: bool,
    /// Depots: ore in stock, and target stock per item kind (ore, unused,
    /// ammunition crates). Crates in stock are `store[Ammo]`.
    pub ore: f32,
    pub target: [u16; ITEMS],
    /// Depots: item bits wanted now (below target).
    pub hungry: u8,
    /// Depots: ore fell below half its target and is not back at it yet;
    /// the Core's lines turn toward it (see `lines`).
    pub low: bool,
    /// Core and depots: the state of their area.
    pub site: SiteStatus,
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
pub(crate) fn consumes(kind: StructKind) -> u8 {
    match kind {
        StructKind::Core => ORE | CRYSTAL,
        StructKind::MunitionsPlant => ORE,
        k if k.weapon().is_some() && !k.powered() => AMMO,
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
pub(crate) fn forwards(kind: StructKind) -> bool {
    matches!(kind, StructKind::Core | StructKind::Hub | StructKind::Depot)
        || kind.weapon().is_some()
}

/// Depot wants with some slack, so a full depot does not flip on and off
/// with every item.
fn hunger(e: &Eco) -> u8 {
    let mut h = 0;
    let want = |have: f32, target: u16, on: bool| {
        let t = target as f32;
        have < t * 0.8 || (on && have < t)
    };
    if want(e.ore, e.target[Item::Ore as usize], e.hungry & ORE != 0) {
        h |= ORE;
    }
    let crates = e.store[Item::Ammo as usize] as f32;
    if want(crates, e.target[Item::Ammo as usize], e.hungry & AMMO != 0) {
        h |= AMMO;
    }
    h
}

/// Items of one line a node holds to pass on.
fn held(e: &Eco, line: usize) -> u16 {
    Item::ALL
        .iter()
        .filter(|it| it.line() == line)
        .map(|it| e.out[*it as usize])
        .sum()
}

/// Conveyors and hubs: they build outward from the finished network.
pub fn is_network(kind: StructKind) -> bool {
    matches!(kind, StructKind::Conveyor | StructKind::Hub)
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

/// A wall end within this distance of a node on the network builds from it.
const WALL_NODE_JOIN: f32 = 4.0;

/// Snap distance for conveyor ends to belt ends, meters.
const BELT_SNAP: f32 = 2.0;
/// Most water a conveyor can bridge, meters (counted in crossed cells).
pub const BELT_WATER_SPAN: f32 = 24.0;

fn half_side(kind: StructKind) -> f32 {
    kind.footprint() as f32 * crate::terrain::NAV_CELL * 0.5
}

/// How far outside a footprint a conveyor end still snaps to it.
pub const PORT_SNAP: f32 = 3.0;

/// Building or gun at or within `PORT_SNAP` of `p`.
fn node_at(views: &[StructView], p: V2) -> Option<&StructView> {
    views
        .iter()
        .filter(|v| v.kind != StructKind::Wall && v.kind != StructKind::Conveyor)
        .filter(|v| !v.kind.on_ground())
        .filter(|v| {
            let c = V2::new(v.pos[0], v.pos[2]);
            let h = half_side(v.kind) + PORT_SNAP;
            (p.x - c.x).abs() <= h && (p.y - c.y).abs() <= h
        })
        .min_by(|a, b| {
            let da = V2::new(a.pos[0], a.pos[2]).dist2(p);
            let db = V2::new(b.pos[0], b.pos[2]).dist2(p);
            da.total_cmp(&db).then(a.id.cmp(&b.id))
        })
}

/// The port on a node's footprint edge where a conveyor toward `toward`
/// attaches. Each side has three slots: the middle and a quarter from
/// either corner. The side facing `toward` comes first, then the two beside
/// it, then the back; on a side, the free slot closest to the straight
/// line wins. A slot is taken when another conveyor already ends within
/// 0.75 m of it. None when every slot is taken.
pub fn port_point(views: &[StructView], kind: StructKind, center: V2, toward: V2) -> Option<V2> {
    port_slots(views, kind, center, toward).into_iter().next()
}

/// Every free port slot, best first (see [`port_point`]).
fn port_slots(views: &[StructView], kind: StructKind, center: V2, toward: V2) -> Vec<V2> {
    let h = half_side(kind);
    let d = toward - center;
    let taken = |p: V2| {
        views.iter().any(|v| {
            v.kind == StructKind::Conveyor
                && (V2::new(v.a[0], v.a[1]).dist(p) < 0.75
                    || V2::new(v.b[0], v.b[1]).dist(p) < 0.75)
        })
    };
    let mut sides = [
        V2::new(1.0, 0.0),
        V2::new(-1.0, 0.0),
        V2::new(0.0, 1.0),
        V2::new(0.0, -1.0),
    ];
    sides.sort_by(|x, y| y.dot(d).total_cmp(&x.dot(d)));
    let mut out = Vec::new();
    for n in sides {
        let along = V2::new(-n.y, n.x);
        // Where the straight line from the center crosses this side.
        let facing = n.dot(d);
        let t = if facing > 1e-4 {
            along.dot(d) * (h / facing)
        } else {
            0.0
        };
        let mut side: Vec<(f32, V2)> = [-0.5f32, 0.0, 0.5]
            .into_iter()
            .map(|k| ((k * h - t).abs(), center + n * h + along * (k * h)))
            .filter(|&(_, p)| !taken(p))
            .collect();
        side.sort_by(|x, y| x.0.total_cmp(&y.0));
        out.extend(side.into_iter().map(|(_, p)| p));
    }
    out
}

/// Straight run out of a port before a conveyor may turn, meters.
pub const PORT_STUB: f32 = 3.0;

/// Outward normal of the footprint side a port point lies on.
fn port_normal(center: V2, port: V2) -> V2 {
    let d = port - center;
    if d.x.abs() >= d.y.abs() {
        V2::new(d.x.signum(), 0.0)
    } else {
        V2::new(0.0, d.y.signum())
    }
}

/// A conveyor between `a` and `b` laid so that it enters and leaves every
/// building port at 90 degrees: a straight stub out of each port, then a
/// straight run between the stubs. One piece when the line already meets
/// its ports square; up to three chained conveyors otherwise.
pub fn plan_route(
    t: &Terrain,
    cell_kind: &[u8],
    views: &[StructView],
    a: V2,
    b: V2,
) -> Result<Vec<BeltPlan>, PlaceError> {
    let p = plan_belt(t, cell_kind, views, a, b)?;
    let node = |l: Link| match l {
        Link::Node(id) => views
            .iter()
            .find(|v| v.id == id)
            .map(|v| (V2::new(v.pos[0], v.pos[2]), v.kind)),
        _ => None,
    };
    let (na, nb) = (node(p.from), node(p.to));
    let (pa, mut pb) = (p.a, p.b);
    // Facing ports a little out of line: slide the far one along its side
    // so the conveyor runs straight between them.
    if let (Some((ca, _)), Some((cb, kb))) = (na, nb) {
        let (n1, n2) = (port_normal(ca, pa), port_normal(cb, pb));
        let along = V2::new(-n1.y, n1.x);
        let off = along.dot(pa - pb);
        let slid = pb + along * off;
        if n1.dot(n2) < -0.999
            && off.abs() < 1.5
            && along.dot(slid - cb).abs() <= half_side(kb) * 0.75
        {
            pb = slid;
        }
    }
    let dir = (pb - pa) * (1.0 / pa.dist(pb).max(1e-3));
    let square = |n: V2, d: V2| n.dot(d) > 0.999;
    let mut pts = vec![pa];
    if let Some((c, _)) = na {
        let n = port_normal(c, pa);
        if !square(n, dir) {
            pts.push(pa + n * PORT_STUB);
        }
    }
    if let Some((c, _)) = nb {
        let n = port_normal(c, pb);
        if !square(n, dir * -1.0) {
            pts.push(pb + n * PORT_STUB);
        }
    }
    pts.push(pb);
    if pts.len() == 2 && pb == p.b {
        return Ok(vec![p]);
    }
    // Too close to turn: the middle run would be shorter than a conveyor.
    if pts.windows(2).any(|w| w[0].dist(w[1]) < WALL_MIN) {
        return Ok(vec![p]);
    }
    let last = pts.len() - 2;
    (0..=last)
        .map(|i| {
            let from = if i == 0 { p.from } else { Link::None };
            let to = if i == last { p.to } else { Link::None };
            let an = if i == 0 { na } else { None };
            let bn = if i == last { nb } else { None };
            belt_segment(t, cell_kind, pts[i], pts[i + 1], from, to, an, bn)
        })
        .collect()
}

/// Resolves a conveyor between `a` and `b`. One end must be on a building
/// with a free port or at the end of a conveyor that leads nowhere; the
/// other may be too, or on open ground (to continue from later). Its lines
/// find their own directions, so which end comes first does not matter.
pub fn plan_belt(
    t: &Terrain,
    cell_kind: &[u8],
    views: &[StructView],
    a: V2,
    b: V2,
) -> Result<BeltPlan, PlaceError> {
    // Drawn from open ground, or onto the loose end of a conveyor: the same
    // conveyor laid from the other end.
    let loose = |p: V2| {
        node_at(views, p).is_none()
            && views.iter().any(|v| {
                v.kind == StructKind::Conveyor
                    && v.end_free
                    && V2::new(v.b[0], v.b[1]).dist(p) <= BELT_SNAP
            })
    };
    let node = |p: V2| node_at(views, p).is_some();
    if (loose(b) && !loose(a)) || (node(b) && !node(a) && !loose(a)) {
        plan_belt_from(t, cell_kind, views, b, a)
    } else {
        plan_belt_from(t, cell_kind, views, a, b)
    }
}

fn plan_belt_from(
    t: &Terrain,
    cell_kind: &[u8],
    views: &[StructView],
    a: V2,
    b: V2,
) -> Result<BeltPlan, PlaceError> {
    let (a, from, from_kind) = if let Some(v) = node_at(views, a) {
        if v.free_ports == 0 {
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
        if v.free_ports == 0 {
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
    // Node ends attach at a free port on the footprint edge.
    let (ca, cb) = (a, b);
    let a = match from_kind {
        Some(k) => port_point(views, k, ca, cb).ok_or(PlaceError::NoPort)?,
        None => a,
    };
    let b = match to_kind {
        // Of the free slots, the first whose line crosses no conveyor, so
        // lines between the same buildings run side by side.
        Some(k) => {
            let slots = port_slots(views, k, cb, ca);
            // Checked between the stubs, where the conveyor runs.
            let sa = if from_kind.is_some() {
                a + port_normal(ca, a) * PORT_STUB
            } else {
                a
            };
            let crosses = |q: V2| {
                let sq = q + port_normal(cb, q) * PORT_STUB;
                views.iter().any(|v| {
                    v.kind == StructKind::Conveyor && {
                        let (c, d) = (V2::new(v.a[0], v.a[1]), V2::new(v.b[0], v.b[1]));
                        crate::crossings::seg_cross(sa, sq, c, d)
                            .is_some_and(|(s, u)| s > 0.01 && s < 0.99 && u > 0.01 && u < 0.99)
                    }
                })
            };
            let first = *slots.first().ok_or(PlaceError::NoPort)?;
            slots.into_iter().find(|&q| !crosses(q)).unwrap_or(first)
        }
        None => b,
    };
    belt_segment(
        t,
        cell_kind,
        a,
        b,
        from,
        to,
        from_kind.map(|k| (ca, k)),
        to_kind.map(|k| (cb, k)),
    )
}

/// Checks one straight conveyor from `a` to `b` and prices it. `an` and
/// `bn` are the buildings (center, kind) its ends attach to: cells under
/// them are not part of the conveyor.
#[allow(clippy::too_many_arguments)]
fn belt_segment(
    t: &Terrain,
    cell_kind: &[u8],
    a: V2,
    b: V2,
    from: Link,
    to: Link,
    an: Option<(V2, StructKind)>,
    bn: Option<(V2, StructKind)>,
) -> Result<BeltPlan, PlaceError> {
    let len = a.dist(b);
    if len < WALL_MIN {
        return Err(PlaceError::TooShort);
    }
    if len > WALL_MAX {
        return Err(PlaceError::TooLong);
    }
    let inside = |p: V2, n: Option<(V2, StructKind)>| {
        n.is_some_and(|(at, k)| {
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
        if inside(p, an) || inside(p, bn) {
            continue;
        }
        if t.blocked[c] && !t.wet[c] {
            return Err(PlaceError::Rock);
        }
        match cell_kind[c] {
            NO_STRUCT => {}
            k if k == StructKind::Wall as u8 => on_wall += 1,
            _ => return Err(PlaceError::Occupied),
        }
        cells.push(c);
    }
    // Water under the line, sampled every meter.
    let samples = len.ceil() as usize;
    let wet = (0..samples)
        .filter(|&i| t.is_wet(a.lerp(b, (i as f32 + 0.5) / samples as f32)))
        .count() as f32
        * (len / samples as f32);
    if wet > BELT_WATER_SPAN {
        return Err(PlaceError::WaterTooWide);
    }
    let wall_share = if cells.is_empty() {
        0.0
    } else {
        on_wall as f32 / cells.len() as f32
    };
    let cost = (len * crate::tuning::get().belt_ore_per_m * (1.0 - 0.5 * wall_share)).ceil();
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
    let ports = kind.ports();
    if ports == 0 {
        return None;
    }
    let mut all: Vec<StructView> = views.to_vec();
    let me = StructView {
        id: u32::MAX,
        kind,
        pos: [pos.x, 0.0, pos.y],
        a: [pos.x, pos.y],
        b: [pos.x, pos.y],
        free_ports: ports as u8,
        ..StructView::default()
    };
    all.push(me);
    let need = if kind.mines().is_some() {
        None
    } else {
        Some(match kind {
            StructKind::MunitionsPlant => ORE,
            StructKind::Hub => ORE | AMMO | CRYSTAL,
            StructKind::Depot => ORE | AMMO,
            // Energy turrets take nothing: they join to pass items on.
            k if k.powered() => ALL_ITEMS,
            _ => AMMO,
        })
    };
    // Best first: nodes that can send what it needs (for drills: that pass
    // ore on to the Core), then others joined to the Core, then any that
    // passes items on (an outpost not joined yet). Then the nearest.
    let rank = |v: &StructView| -> Option<u8> {
        let passes = forwards(v.kind);
        match need {
            Some(bits) if (v.reach | produces(v.kind)) & bits != 0 => Some(0),
            None if passes && v.built && v.on_net => Some(0),
            _ if passes && v.on_net => Some(1),
            _ if passes => Some(2),
            None if consumes(v.kind) & ORE != 0 => Some(3),
            _ => None,
        }
    };
    let far = WALL_MAX + 2.0 * half_side(StructKind::Core);
    let mut cands: Vec<(u8, f32, &StructView)> = views
        .iter()
        .filter(|v| v.free_ports > 0)
        .filter_map(|v| {
            let d = V2::new(v.pos[0], v.pos[2]).dist(pos);
            (d <= far).then_some((rank(v)?, d, v))
        })
        .collect();
    cands.sort_by(|x, y| {
        x.0.cmp(&y.0)
            .then(x.1.total_cmp(&y.1))
            .then(x.2.id.cmp(&y.2.id))
    });
    for (_, _, v) in cands.into_iter().take(12) {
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

    /// Points every conveyor line the way the network needs it, then
    /// recomputes what each node and belt wants and provides.
    pub fn recompute_links(&mut self) {
        self.recompute_net();
        let turned = self.orient_lines();
        self.recompute_wants();
        if turned {
            self.clear_strays();
        }
        self.links_dirty = false;
    }

    /// Recomputes which item kinds each node and belt wants and provides.
    fn recompute_wants(&mut self) {
        let n = self.structures.len();
        let mut wants = vec![0u8; n];
        let mut prov = vec![0u8; n];
        let mut draws = vec![0u8; n];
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
                let (mut w, mut p, mut d) = (0, 0, 0);
                if !e.built {
                    // Nothing yet.
                } else if let Some(b) = &e.belt {
                    for (line, bits) in LINE_BITS.iter().enumerate() {
                        if let Some((from, to)) = b.ends(line) {
                            w |= link_bits(to, &wants) & bits;
                            d |= link_bits(to, &draws) & bits;
                            p |= link_bits(from, &prov) & bits;
                        }
                    }
                } else {
                    w = if s.kind == StructKind::Depot {
                        e.hungry
                    } else {
                        consumes(s.kind)
                    };
                    d = if s.kind == StructKind::Core { 0 } else { w };
                    p = produces(s.kind);
                    if forwards(s.kind) {
                        for (c, line, leaves) in self.node_lines(id as u32) {
                            if leaves {
                                w |= wants[c as usize] & LINE_BITS[line];
                                d |= draws[c as usize] & LINE_BITS[line];
                            } else {
                                p |= prov[c as usize] & LINE_BITS[line];
                            }
                        }
                    }
                    if s.kind == StructKind::Core {
                        d = 0;
                    }
                }
                let (w, p, d) = (w & !e.block, p & !e.block, d & !e.block);
                if w != wants[id] || p != prov[id] || d != draws[id] {
                    wants[id] = w;
                    prov[id] = p;
                    draws[id] = d;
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
                s.eco.draws = draws[id];
            }
        }
    }

    /// The lines in use at a node: (conveyor, line, whether it runs away
    /// from the node).
    fn node_lines(&self, id: u32) -> impl Iterator<Item = (u32, usize, bool)> + '_ {
        let conns = self.eco(id).into_iter().flat_map(|e| {
            let outs = e.outs.iter().map(|&c| (c, true));
            outs.chain(e.ins.iter().map(|&c| (c, false)))
        });
        conns.flat_map(move |(c, starts)| {
            let b = self.eco(c).and_then(|e| e.belt.as_deref());
            (0..LINES).filter_map(move |line| match b?.lines[line].flow {
                0 => None,
                f => Some((c, line, (f > 0) == starts)),
            })
        })
    }

    /// The part of a line between `end` and the interleaver `hub` that was
    /// put on it. `link` is what the line meets at `end`; `inbound`: the
    /// part runs from there to the hub.
    pub(crate) fn plan_half(
        &self,
        hub: u32,
        end: V2,
        link: Link,
        inbound: bool,
    ) -> Option<BeltPlan> {
        let node = |id: u32| self.structure(id).map(|s| (s.pos, s.kind));
        let (at, kind) = node(hub)?;
        let port = port_point(&self.own_views(), kind, at, end)?;
        let far = match link {
            Link::Node(n) => node(n),
            _ => None,
        };
        let (t, k, near) = (&self.terrain, &self.cell_kind, Some((at, kind)));
        let to = Link::Node(hub);
        if inbound {
            belt_segment(t, k, end, port, link, to, far, near).ok()
        } else {
            belt_segment(t, k, port, end, to, link, near, far).ok()
        }
    }

    /// Creates a conveyor from a plan and links it into the network.
    pub(crate) fn add_belt(&mut self, plan: BeltPlan, built: bool) -> u32 {
        let id = self.structures.len() as u32;
        let belt = Belt {
            from: plan.from,
            to: plan.to,
            len: plan.len,
            lines: Default::default(),
            speed: BELT_SPEED,
            gap: ITEM_GAP,
            deck: self.terrain.deck_path(plan.a, plan.b),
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
        s.side = self.side;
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
        self.mods_dirty = true;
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
        s.eco.wreck = true;
        s.eco.paid = 0.0;
        s.eco.claimed = 0;
        s.eco.last_hit = tick;
        if let Some(b) = s.eco.belt.as_mut() {
            for l in &mut b.lines {
                l.items.clear();
                l.stalled = false;
            }
        }
        let side = s.side;
        self.links_dirty = true;
        if side != PLAYER && !self.fog.visible(at) {
            return;
        }
        if side == PLAYER {
            self.report_lost(StructKind::Conveyor, at);
        }
        let y = self.terrain.height_at(at);
        self.events.push(Event::StructureDied {
            id,
            kind: StructKind::Conveyor,
            side,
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
                let gap = belt.gap;
                let line = &mut belt.lines[item.line()];
                if !line.can_insert(gap) {
                    return false;
                }
                line.push(item);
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
        let side = s.side;
        let e = &mut s.eco;
        if !e.built {
            return false;
        }
        let k = item as usize;
        let line = item.line();
        // Turrets pass on only so many items a second.
        let turret = s.kind.weapon().is_some();
        let forward = |e: &mut Eco| {
            if fwd & item.bit() != 0
                && held(e, line) < FORWARD_CAP
                && (!turret || e.pass[line] >= 1.0)
            {
                e.out[k] += 1;
                if turret {
                    e.pass[line] -= 1.0;
                }
                true
            } else {
                false
            }
        };
        match s.kind {
            StructKind::Core => match item {
                Item::Ore => {
                    self.bank_mut(side).ore += 1.0;
                    true
                }
                Item::Crystal => {
                    self.bank_mut(side).crystals += 1.0;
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
            StructKind::Hub => item.bit() & e.block == 0 && forward(e),
            // Depots stop asking for an item at its target, but take what
            // is already on the way, up to twice the target, so a belt is
            // never left blocked by items sent before a rule changed.
            StructKind::Depot => match item {
                Item::Ore if e.ore < (e.target[k] as f32 * 2.0).max(1.0) => {
                    e.ore += 1.0;
                    true
                }
                Item::Ammo if e.store[k] < e.target[k].saturating_mul(2).max(1) => {
                    e.store[k] += 1;
                    true
                }
                _ => forward(e),
            },
            kind if kind.weapon().is_some() => {
                let cap = magazine(kind.weapon().expect("armed"));
                if item == Item::Ammo && cap > 0.0 && (e.mag + AMMO_PER_CRATE <= cap || infinite) {
                    e.mag = (e.mag + AMMO_PER_CRATE).min(cap);
                    true
                } else {
                    forward(e)
                }
            }
            _ => false,
        }
    }

    /// Item bits any of the lines leaving a node wants.
    pub(crate) fn forward_bits(&self, id: u32) -> u8 {
        self.node_lines(id)
            .filter(|&(_, _, leaves)| leaves)
            .fold(0, |m, (c, line, _)| {
                m | (self.eco(c).map_or(0, |b| b.wants) & LINE_BITS[line])
            })
    }

    /// Serial economy work after combat: construction, production, belts,
    /// factories, statuses.
    pub fn economy_step(&mut self) {
        if self.debug {
            self.bank.ore = self.bank.ore.max(1_000_000.0);
            self.bank.crystals = self.bank.crystals.max(1_000_000.0);
        }
        self.check_win();
        let mut hungry_changed = false;
        for s in self.structures.iter_mut().flatten() {
            if s.kind == StructKind::Depot {
                let h = hunger(&s.eco);
                if h != s.eco.hungry {
                    s.eco.hungry = h;
                    hungry_changed = true;
                }
                let target = s.eco.target[Item::Ore as usize] as f32;
                let low = s.eco.ore < target * 0.5 || (s.eco.low && s.eco.ore < target);
                if low != s.eco.low && s.eco.built {
                    s.eco.low = low;
                    self.links_dirty = true;
                }
            }
        }
        if self.links_dirty {
            self.recompute_links();
        } else if hungry_changed {
            self.recompute_wants();
        }
        self.each_side(|w| {
            w.power_step();
            w.construct();
            w.produce();
        });
        self.move_belts();
        self.emit();
        self.each_side(|w| {
            w.factories();
            if w.tick.is_multiple_of(10) {
                w.resupply();
                w.refill_units();
            }
            w.upgrade_step();
            if w.tick.is_multiple_of(crate::TICK_HZ as u64) && w.landed.is_some() {
                w.prod.roll();
            }
        });
        if self.mods_dirty {
            self.each_side(World::refresh_mods);
            self.mods_dirty = false;
        }
        if self.traps_dirty {
            self.rebuild_traps();
        }
        if self.links_dirty {
            self.recompute_links();
        }
        self.each_side(World::statuses);
    }

    /// Which structures the conveyor network joins to the Core, by id:
    /// conveyors (built or not) and the nodes at their ends, followed both
    /// ways from the Core.
    pub(crate) fn recompute_net(&mut self) {
        let n = self.structures.len();
        let mut adj: Vec<Vec<u32>> = vec![Vec::new(); n];
        for s in self.structures.iter().flatten() {
            if let Some(b) = &s.eco.belt {
                for l in [b.from, b.to] {
                    if let Link::Node(x) | Link::Belt(x) = l {
                        if (x as usize) < n {
                            adj[s.id as usize].push(x);
                            adj[x as usize].push(s.id);
                        }
                    }
                }
            }
        }
        let mut on = vec![false; n];
        let mut stack = self.core_ids();
        while let Some(id) = stack.pop() {
            if std::mem::replace(&mut on[id as usize], true) {
                continue;
            }
            stack.extend(
                adj[id as usize]
                    .iter()
                    .copied()
                    .filter(|x| !on[*x as usize]),
            );
        }
        self.on_net = on;
        self.recompute_growth(&adj);
    }

    /// Where the network can grow: follows it outward from the Core through
    /// finished conveyors and hubs (and any other building, finished or
    /// not), and notes for each unfinished conveyor and hub whether it is
    /// reached and, for conveyors, from which end. Reached from both ends, it
    /// grows from the one fewer steps from the Core. Conveyors not joined
    /// to the Core grow from a finished end, once a worker starts them.
    fn recompute_growth(&mut self, adj: &[Vec<u32>]) {
        let mut via: Vec<Option<u32>> = vec![None; self.structures.len()];
        let cores = self.core_ids();
        let mut queue: std::collections::VecDeque<u32> = cores.iter().copied().collect();
        while let Some(id) = queue.pop_front() {
            if !self
                .structure(id)
                .is_some_and(|s| s.eco.built || !is_network(s.kind))
            {
                continue;
            }
            for &x in &adj[id as usize] {
                if via[x as usize].is_none() && !cores.contains(&x) {
                    via[x as usize] = Some(id);
                    queue.push_back(x);
                }
            }
        }
        for id in 0..self.structures.len() as u32 {
            let Some(s) = self.structure(id) else {
                continue;
            };
            if s.eco.built || !is_network(s.kind) {
                continue;
            }
            let ends = s.eco.belt.as_ref().map(|b| (b.from, b.to));
            let from = via[id as usize];
            let waits = self.on_net(id) && from.is_none();
            let done = |l: Link| match l {
                Link::None => false,
                Link::Node(x) | Link::Belt(x) => self.eco(x).is_some_and(|e| e.built),
            };
            let from_end = ends.is_some_and(|(a, b)| match from {
                Some(x) => b == Link::Node(x) || b == Link::Belt(x),
                None => done(b) && !done(a),
            });
            let e = self.eco_mut(id).expect("site exists");
            e.waits = waits;
            // A piece already started keeps its direction.
            if e.paid <= 0.0 {
                e.from_end = from_end;
            }
        }
    }

    /// Whether a structure is joined to the Core by conveyor.
    pub fn on_net(&self, id: u32) -> bool {
        self.on_net.get(id as usize).copied().unwrap_or(false)
    }

    /// Where a site of `kind` at `p` draws ore from. Conveyors and depots
    /// build from the Core's store anywhere: they are how the colony
    /// reaches out. So does any site the conveyor network joins to the
    /// Core. Everything else needs the Core or a built depot in reach; of
    /// several depots, the best stocked.
    pub fn source_for(&self, kind: StructKind, p: V2) -> Option<Source> {
        if matches!(kind, StructKind::Conveyor | StructKind::Depot) || self.debug {
            return Some(Source::Bank);
        }
        let here = self
            .structures
            .iter()
            .flatten()
            .find(|s| s.kind == kind && s.pos == p);
        if let Some(h) = here {
            if self.on_net(h.id) {
                return Some(Source::Bank);
            }
            // A wall builds from the network when an end meets a gun or
            // building on it.
            if kind == StructKind::Wall
                && self.structures.iter().flatten().any(|o| {
                    o.side == self.side
                        && o.kind != StructKind::Wall
                        && o.kind != StructKind::Conveyor
                        && self.on_net(o.id)
                        && (o.pos.dist(h.a) <= WALL_NODE_JOIN || o.pos.dist(h.b) <= WALL_NODE_JOIN)
                })
            {
                return Some(Source::Bank);
            }
        }
        if self.core_id.is_some() && p.dist(self.core_pos) <= CORE_REACH {
            return Some(Source::Bank);
        }
        self.structures
            .iter()
            .flatten()
            .filter(|d| d.side == self.side && d.kind == StructKind::Depot && d.eco.built)
            .filter(|d| d.pos.dist(p) <= DEPOT_REACH)
            .max_by(|a, b| a.eco.ore.total_cmp(&b.eco.ore).then(b.id.cmp(&a.id)))
            .map(|d| Source::Depot(d.id))
    }

    /// Ore available at a source.
    pub(crate) fn source_ore(&self, src: Source) -> f32 {
        match src {
            Source::Bank => self.bank.ore.max(0.0),
            Source::Depot(id) => self.eco(id).map_or(0.0, |e| e.ore.max(0.0)),
        }
    }

    pub(crate) fn spend(&mut self, src: Source, ore: f32) {
        match src {
            Source::Bank => self.bank.ore -= ore,
            Source::Depot(id) => {
                if let Some(e) = self.eco_mut(id) {
                    e.ore -= ore;
                }
            }
        }
        self.prod.add(P_ORE_SPENT, ore);
    }

    fn construct(&mut self) {
        let debug = self.debug;
        let mut finished = false;
        let workers: Vec<V2> = (0..self.units.len())
            .filter(|&i| self.my_worker(i))
            .map(|i| self.units.pos[i])
            .collect();
        for id in 0..self.structures.len() as u32 {
            let (kind, pos) = match self.structure(id) {
                Some(s) if s.side == self.side && !s.eco.built => (s.kind, s.pos),
                _ => continue,
            };
            if debug {
                let s = self.structures[id as usize].as_mut().expect("site exists");
                self.bank.ore -= (s.eco.cost - s.eco.paid).max(0.0).min(self.bank.ore);
                s.finish();
                finished = true;
                continue;
            }
            let src = self.source_for(kind, pos);
            let network = is_network(kind);
            if network {
                let joined = self.on_net(id);
                let s = self.structures[id as usize].as_mut().expect("site exists");
                s.eco.helped = false;
                if s.eco.waits && !s.eco.wreck {
                    s.eco.status = Status::Waiting;
                    continue;
                }
                // The network brings its own materials.
                s.eco.kit |= joined && !s.eco.wreck;
            }
            let s = self.structures[id as usize].as_ref().expect("site exists");
            if !s.eco.kit {
                let st = if src.is_none() {
                    Status::OutOfReach
                } else {
                    Status::NeedsKit
                };
                self.eco_mut(id).expect("site exists").status = st;
                continue;
            }
            let Some(src) = src else {
                self.eco_mut(id).expect("site exists").status = Status::OutOfReach;
                continue;
            };
            let left = (s.eco.cost - s.eco.paid).max(0.0);
            let mut rate = BUILD_RATE;
            let mut helped = false;
            if network {
                let reach = HELP_REACH
                    + if kind == StructKind::Hub {
                        half_side(kind)
                    } else {
                        0.0
                    };
                helped = workers
                    .iter()
                    .any(|&p| point_segment(p, s.a, s.b).0 <= reach);
                let t = crate::tuning::get();
                let factor = t.worker_build_factor;
                rate = match &s.eco.belt {
                    Some(b) => s.eco.cost / b.len.max(0.1) * t.belt_build_speed,
                    None => BUILD_RATE / factor,
                } * if helped { factor } else { 1.0 };
            }
            let spend = (rate * TICK_DT).min(left).min(self.source_ore(src));
            self.spend(src, spend);
            let s = self.structures[id as usize].as_mut().expect("site exists");
            s.eco.paid += spend;
            s.eco.helped = helped;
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
            // A finished trench starts slowing the Hive.
            self.traps_dirty = true;
            self.recompute_links();
        }
    }

    /// Depots hand ammunition crates to guns in reach that run low.
    fn resupply(&mut self) {
        if self.infinite_ammo {
            return;
        }
        let depots: Vec<(u32, V2)> = self
            .structures
            .iter()
            .flatten()
            .filter(|d| d.side == self.side && d.kind == StructKind::Depot && d.eco.built)
            .filter(|d| d.eco.store[Item::Ammo as usize] > 0)
            .map(|d| (d.id, d.pos))
            .collect();
        for (did, dp) in depots {
            let mut left = RESUPPLY_CRATES;
            let mut guns: Vec<(f32, u32)> = self
                .structures
                .iter()
                .flatten()
                .filter(|g| g.side == self.side && g.eco.built && !g.kind.powered())
                .filter(|g| g.pos.dist(dp) <= DEPOT_REACH)
                .filter_map(|g| {
                    let w = g.kind.weapon()?;
                    let fill = g.eco.mag / magazine(w);
                    (fill < RESUPPLY_BELOW).then_some((fill, g.id))
                })
                .collect();
            guns.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (_, gid) in guns {
                let have = self.eco(did).map_or(0, |e| e.store[Item::Ammo as usize]);
                if left == 0 || have == 0 {
                    break;
                }
                if let Some(e) = self.eco_mut(gid) {
                    e.mag += AMMO_PER_CRATE;
                }
                if let Some(e) = self.eco_mut(did) {
                    e.store[Item::Ammo as usize] -= 1;
                }
                left -= 1;
            }
        }
    }

    /// Rated supply and demand per minute, for the production panel:
    /// [ore drills can mine, crystals drills can mine, ore munitions plants
    /// can turn into ammunition, rounds plants can make, rounds every gun
    /// would use firing nonstop]. Only built structures count; drills on
    /// spent deposits count nothing.
    pub fn ratios(&self) -> [f32; RATIOS] {
        let mut r = [0.0; RATIOS];
        let powered = self.power.share(Tier::Production);
        let mine = |s: &&Structure| s.side == self.side && s.eco.built;
        for s in self.structures.iter().flatten().filter(mine) {
            match s.kind {
                StructKind::DrillLarge | StructKind::DrillSmall | StructKind::CrystalDrill => {
                    let Some(d) = s.eco.deposit.and_then(|d| self.deposits.get(d)) else {
                        continue;
                    };
                    if d.amount < 1.0 {
                        continue;
                    }
                    let k = if s.kind == StructKind::CrystalDrill {
                        1
                    } else {
                        0
                    };
                    r[k] += drill_rate(s.kind, self.map.vein) * d.richness * powered * 60.0;
                }
                StructKind::MunitionsPlant => {
                    r[2] += PLANT_RATE * powered * 60.0;
                    r[3] += PLANT_RATE * powered * AMMO_PER_CRATE * 60.0;
                }
                k => {
                    if let Some(w) = k.weapon() {
                        r[4] += w.stats().rate * s.mods.rate * s.rounds_per_shot() * 60.0;
                    }
                }
            }
        }
        r
    }

    fn produce(&mut self) {
        let mut mined = [0.0f32; ITEMS];
        let vein = self.map.vein;
        let powered = self.power.share(Tier::Production);
        let mut made = 0.0;
        for i in 0..self.structures.len() {
            let Some(s) = self.structures[i].as_mut() else {
                continue;
            };
            if s.side != self.side || !s.eco.built {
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
                        s.eco.timer += drill_rate(s.kind, vein) * d.richness * powered * TICK_DT;
                        while s.eco.timer >= 1.0 && s.eco.out[k] < OUT_CAP && d.amount >= 1.0 {
                            s.eco.timer -= 1.0;
                            s.eco.out[k] += 1;
                            d.amount -= 1.0;
                            mined[k] += 1.0;
                        }
                        // A spent drill no longer needs the way to the Core.
                        if d.amount < 1.0 {
                            self.links_dirty = true;
                        }
                    }
                }
                StructKind::MunitionsPlant => {
                    let (o, a) = (Item::Ore as usize, Item::Ammo as usize);
                    if s.eco.store[o] > 0 && s.eco.out[a] < OUT_CAP {
                        s.eco.starved_t = 0.0;
                        s.eco.timer += PLANT_RATE * powered * TICK_DT;
                        while s.eco.timer >= 1.0 && s.eco.store[o] > 0 && s.eco.out[a] < OUT_CAP {
                            s.eco.timer -= 1.0;
                            s.eco.store[o] -= 1;
                            s.eco.out[a] += 1;
                            made += AMMO_PER_CRATE;
                        }
                    } else if s.eco.store[o] == 0 {
                        s.eco.starved_t += TICK_DT;
                    }
                }
                _ => {}
            }
        }
        self.prod.add(P_ORE, mined[Item::Ore as usize]);
        self.prod.add(P_CRYSTAL, mined[Item::Crystal as usize]);
        self.prod.add(P_AMMO_MADE, made);
    }

    fn move_belts(&mut self) {
        // Rates update once a second.
        let second = self.tick.is_multiple_of(crate::TICK_HZ as u64);
        for s in self.structures.iter_mut().flatten() {
            if s.kind.weapon().is_some() && s.eco.built {
                let add = s.kind.line_rate() * TICK_DT;
                for p in &mut s.eco.pass {
                    *p = (*p + add).min(1.0 + add);
                }
            }
        }
        for id in 0..self.structures.len() {
            let belt = match self.structures[id].as_mut() {
                Some(s) if s.eco.built && s.eco.belt.is_some() => s.eco.belt.take(),
                _ => continue,
            };
            let Some(mut belt) = belt else { continue };
            let len = belt.len;
            let step = belt.speed * TICK_DT;
            let gap = belt.gap;
            for k in 0..LINES {
                let to = belt.ends(k).map_or(Link::None, |(_, to)| to);
                let line = &mut belt.lines[k];
                let mut limit = len;
                for it in line.items.iter_mut() {
                    it.prev = it.pos;
                    it.pos = (it.pos + step).min(limit).max(it.pos);
                    limit = it.pos - gap;
                }
                line.stalled = false;
                if let Some(front) = line.items.front().copied() {
                    if front.pos >= len - 1e-3 {
                        if self.deliver(to, front.kind) {
                            line.items.pop_front();
                            line.moved = line.moved.saturating_add(1);
                        } else {
                            line.stalled = true;
                        }
                    }
                }
                let stalled = if line.stalled { 1.0 } else { 0.0 };
                line.stall += (stalled - line.stall) * (TICK_DT / 5.0);
                if second {
                    line.rate += (line.moved as f32 * 60.0 - line.rate) * 0.2;
                    line.moved = 0;
                }
            }
            if let Some(s) = self.structures[id].as_mut() {
                s.eco.belt = Some(belt);
            }
        }
    }

    /// Nodes put items onto the lines leaving them, round robin.
    fn emit(&mut self) {
        for id in 0..self.structures.len() as u32 {
            let (kind, side) = match self.structure(id) {
                Some(s) if s.eco.built && s.eco.belt.is_none() => (s.kind, s.side),
                _ => continue,
            };
            let leaving: Vec<(u32, usize)> = self
                .node_lines(id)
                .filter(|&(_, _, leaves)| leaves)
                .map(|(c, line, _)| (c, line))
                .collect();
            for line in 0..LINES {
                let outs: Vec<u32> = leaving
                    .iter()
                    .filter(|&&(_, l)| l == line)
                    .map(|&(c, _)| c)
                    .collect();
                self.emit_line(id, kind, side, line, &outs);
            }
        }
    }

    /// Offers a node's items for one line to the conveyors in `outs`.
    fn emit_line(&mut self, id: u32, kind: StructKind, side: u8, line: usize, outs: &[u32]) {
        let n = outs.len();
        // Priority: always offer to the first output first.
        let rr = self
            .eco(id)
            .map_or(0, |e| if e.priority { 0 } else { e.rr[line] });
        for k in 0..n {
            let bid = outs[(rr as usize + k) % n];
            let Some(b) = self.eco(bid) else {
                continue;
            };
            let ready = b.built
                && b.belt
                    .as_ref()
                    .is_some_and(|belt| belt.lines[line].can_insert(belt.gap));
            if !ready {
                continue;
            }
            let (wants, draws) = (b.wants & LINE_BITS[line], b.draws);
            let e = self.eco(id).expect("listed node exists");
            // Stock first (products and items passing through), then ore
            // from the Core's store.
            let mut pick = Item::ALL
                .into_iter()
                .find(|it| e.out[*it as usize] > 0 && wants & it.bit() != 0);
            let from_bank = pick.is_none()
                && kind == StructKind::Core
                && wants & draws & ORE != 0
                && self.bank_mut(side).ore >= 1.0;
            if from_bank {
                pick = Some(Item::Ore);
            }
            let Some(item) = pick else {
                continue;
            };
            if from_bank {
                self.bank_mut(side).ore -= 1.0;
            } else if let Some(e) = self.eco_mut(id) {
                e.out[item as usize] -= 1;
            }
            if let Some(belt) = self.eco_mut(bid).and_then(|e| e.belt.as_mut()) {
                belt.lines[line].push(item);
            }
            if let Some(e) = self.eco_mut(id) {
                e.rr[line] = e.rr[line].wrapping_add(1);
            }
        }
    }

    fn factories(&mut self) {
        let debug = self.debug;
        let powered = self.power.share(Tier::Production);
        let mut spawns: Vec<(UnitKind, V2, f32)> = Vec::new();
        for s in self.structures.iter_mut().flatten() {
            if s.side != self.side || s.kind.builds().is_empty() {
                continue;
            }
            if !s.eco.built || s.eco.queue.is_empty() {
                continue;
            }
            let (ore, crystals, secs) = s.eco.queue[0].build_cost();
            if !s.eco.queue_paid {
                if self.bank.ore >= ore && self.bank.crystals >= crystals {
                    self.bank.ore -= ore;
                    self.bank.crystals -= crystals;
                    s.eco.queue_paid = true;
                } else {
                    s.eco.status = Status::NoOre;
                    continue;
                }
            }
            s.eco.queue_t += TICK_DT * powered * if debug { 10.0 } else { 1.0 };
            if s.eco.queue_t >= secs {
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
            if let Some(s) = self.units.side.last_mut() {
                *s = self.side;
            }
        }
    }

    fn statuses(&mut self) {
        let power = self.power;
        let infinite = self.infinite_ammo;
        // Depots with crates in stock: guns in their reach are supplied.
        let stocked: Vec<V2> = self
            .structures
            .iter()
            .flatten()
            .filter(|d| d.side == self.side && d.kind == StructKind::Depot && d.eco.built)
            .filter(|d| d.eco.store[Item::Ammo as usize] > 0)
            .map(|d| d.pos)
            .collect();
        // Per node: item bits the conveyors leaving it carry away.
        let leaving: Vec<u8> = (0..self.structures.len() as u32)
            .map(|id| {
                self.node_lines(id)
                    .filter(|&(_, _, leaves)| leaves)
                    .map(|(c, line, _)| self.eco(c).map_or(0, |b| b.wants & LINE_BITS[line]))
                    .fold(0, |a, b| a | b)
            })
            .collect();
        for s in self.structures.iter_mut().flatten() {
            if s.side != self.side {
                continue;
            }
            let carried = leaving[s.id as usize];
            let full = |item: Item| {
                if carried & item.bit() == 0 {
                    Status::NoRoute
                } else {
                    Status::Blocked
                }
            };
            let depot_near = stocked.iter().any(|d| d.dist(s.pos) <= DEPOT_REACH);
            let e = &mut s.eco;
            if !e.built {
                if !e.kit
                    && !matches!(
                        e.status,
                        Status::NeedsKit | Status::OutOfReach | Status::Waiting
                    )
                {
                    e.status = Status::NeedsKit;
                }
                continue;
            }
            e.status = match s.kind {
                StructKind::Conveyor => {
                    let b = e.belt.as_ref().expect("conveyor has a belt");
                    if b.to == Link::None || b.from == Link::None {
                        Status::Unlinked
                    } else if b
                        .lines
                        .iter()
                        .any(|l| l.stalled && l.items.len() + 1 >= b.capacity())
                    {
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
                    } else if e.outs.is_empty() && e.ins.is_empty() {
                        Status::Unlinked
                    } else if e.out[k] >= OUT_CAP {
                        full(if s.kind == StructKind::CrystalDrill {
                            Item::Crystal
                        } else {
                            Item::Ore
                        })
                    } else {
                        Status::Ok
                    }
                }
                StructKind::MunitionsPlant => {
                    if e.out[Item::Ammo as usize] >= OUT_CAP {
                        full(Item::Ammo)
                    } else if e.starved_t > 2.0 {
                        Status::Starved
                    } else {
                        Status::Ok
                    }
                }
                k if !k.builds().is_empty() && !e.queue.is_empty() && !e.queue_paid => {
                    Status::NoOre
                }
                kind if kind.weapon().is_some() => {
                    let w = kind.weapon().expect("armed");
                    if infinite || kind.powered() {
                        Status::Ok
                    } else if e.mag < ammo_per_shot(w) {
                        Status::NoAmmo
                    } else if e.provides & AMMO == 0 && !depot_near {
                        Status::NoSupply
                    } else if e.mag < magazine(w) * 0.3 {
                        Status::LowAmmo
                    } else {
                        Status::Ok
                    }
                }
                StructKind::Hub => {
                    if let Some(l) = (0..LINES).find(|&l| held(e, l) >= FORWARD_CAP) {
                        if carried & LINE_BITS[l] == 0 {
                            Status::NoRoute
                        } else {
                            Status::Blocked
                        }
                    } else {
                        Status::Ok
                    }
                }
                _ => Status::Ok,
            };
            // Short of power: shown where it changes what the structure
            // does (guns that fire ammunition do not need it).
            let needs = match s.kind {
                k if k.powered() || k == StructKind::Seismic => true,
                StructKind::LaserField | StructKind::ArcField => true,
                StructKind::MunitionsPlant => true,
                k => k.mines().is_some() || !k.builds().is_empty(),
            };
            if e.status == Status::Ok && needs && power.share(crate::power::tier(s.kind)) < 0.995 {
                e.status = Status::NoPower;
            }
        }
        self.site_statuses();
    }

    /// The state of the area around the Core and each depot.
    fn site_statuses(&mut self) {
        let hubs: Vec<(u32, V2, f32)> = self
            .structures
            .iter()
            .flatten()
            .filter(|s| s.side == self.side)
            .filter(|s| s.kind == StructKind::Core || s.kind == StructKind::Depot)
            .map(|s| {
                let r = if s.kind == StructKind::Core {
                    CORE_REACH
                } else {
                    DEPOT_REACH
                };
                (s.id, s.pos, r)
            })
            .collect();
        for (id, at, r) in hubs {
            let mut building = false;
            let mut short = false;
            for s in self.structures.iter().flatten() {
                if s.side != self.side || s.pos.dist(at) > r {
                    continue;
                }
                if !s.eco.built {
                    building = true;
                }
                if s.kind.weapon().is_some()
                    && s.eco.built
                    && matches!(s.eco.status, Status::NoAmmo | Status::NoSupply)
                {
                    short = true;
                }
            }
            let me = self.structure(id).expect("listed");
            if me.kind == StructKind::Depot {
                let e = &me.eco;
                let crates = e.store[Item::Ammo as usize];
                let target = e.target[Item::Ammo as usize];
                // A depot is self-sustaining only with a line that brings
                // ammunition, or a full stock.
                if !e.built {
                    building = true;
                } else if e.provides & AMMO == 0 && crates < target {
                    short = true;
                }
            }
            let site = if building {
                SiteStatus::UnderConstruction
            } else if short {
                SiteStatus::NeedsSupply
            } else {
                SiteStatus::SelfSustaining
            };
            if let Some(e) = self.eco_mut(id) {
                e.site = site;
            }
        }
    }

    /// Where a worker should stand to work on a structure.
    fn work_spot(&self, s: &Structure, from: V2) -> V2 {
        let p = if s.kind.is_line() || s.kind == StructKind::Conveyor {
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
        self.each_side(World::side_workers);
    }

    fn side_workers(&mut self) {
        let tick = self.tick;
        // Drop claims whose worker died or moved on.
        let mut claims: Vec<(u32, u64)> = Vec::new();
        for s in self.structures.iter().flatten() {
            if s.side == self.side && s.eco.claimed != 0 {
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

        // Crew run for the Core when an enemy is close.
        if tick.is_multiple_of(5) {
            let core = self.core_id.map(|_| self.core_pos);
            for i in 0..self.units.len() {
                if self.units.side[i] != self.side || self.units.kind[i] != UnitKind::Crew {
                    continue;
                }
                let p = self.units.pos[i];
                let u = &self.units;
                let near = self.grid.nearest(p, FLEE_RANGE, &u.pos, |j| {
                    j < u.len() && u.side[j] != self.side && u.armed(j)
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
            if job == 0 || self.units.side[i] != self.side || self.units.order[i] != Order::Idle {
                continue;
            }
            let id = job - 1;
            let src = self
                .structure(id)
                .and_then(|s| self.source_for(s.kind, s.pos));
            let src_ore = src.map_or(0.0, |x| self.source_ore(x));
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
                s.eco.wreck = false;
                // Workers stay by conveyors and hubs until they are built.
                if !is_network(s.kind) || s.eco.waits {
                    s.eco.claimed = 0;
                    self.units.job[i] = 0;
                }
            } else if let Some(u) = s.upgrade.as_mut().filter(|u| !u.kit) {
                u.kit = true;
                s.eco.claimed = 0;
                self.units.job[i] = 0;
            } else if s.hp < s.max_hp() {
                let mut heal = REPAIR_RATE * TICK_DT;
                heal = heal.min(s.max_hp() - s.hp);
                if !debug {
                    heal = heal.min(src_ore / REPAIR_ORE_PER_HP);
                }
                s.hp += heal;
                let done = s.hp >= s.max_hp() - 1e-3 || heal <= 0.0;
                if done {
                    s.eco.claimed = 0;
                    self.units.job[i] = 0;
                }
                if let (false, Some(src)) = (debug, src) {
                    self.spend(src, heal * REPAIR_ORE_PER_HP);
                }
            } else {
                s.eco.claimed = 0;
                self.units.job[i] = 0;
                if s.mines.contains(&false) {
                    self.rearm(id, src);
                }
            }
        }

        // Hand out jobs a few times a second.
        if !tick.is_multiple_of(10) {
            return;
        }
        let mut jobs: Vec<(u8, u32)> = Vec::new();
        for s in self.structures.iter().flatten() {
            if s.side != self.side || s.eco.claimed != 0 {
                continue;
            }
            let belt = s.kind == StructKind::Conveyor;
            if !s.eco.built {
                // Just placed: not known yet whether the network reaches it.
                let unknown = is_network(s.kind) && self.links_dirty;
                if debug || unknown {
                    continue;
                }
                if is_network(s.kind) && self.on_net(s.id) && !s.eco.wreck {
                    // Builds on its own: help after sites that cannot start
                    // without a worker.
                    if !s.eco.waits {
                        jobs.push((2, s.id));
                    }
                } else if !s.eco.kit {
                    jobs.push((if belt { 0 } else { 1 }, s.id));
                }
            } else if s.upgrade.is_some_and(|u| !u.kit) {
                jobs.push((1, s.id));
            } else if s.hp < s.max_hp() * 0.95 && tick.saturating_sub(s.eco.last_hit) > REPAIR_DELAY
            {
                jobs.push((if belt { 2 } else { 3 }, s.id));
            } else if s.mines.contains(&false) && tick.saturating_sub(s.eco.last_hit) > REPAIR_DELAY
            {
                // Spent mines: rearm once the Hive has moved off.
                let u = &self.units;
                let quiet = self
                    .grid
                    .nearest(s.pos, 15.0, &u.pos, |j| {
                        j < u.len() && u.side[j] != self.side
                    })
                    .is_none();
                if quiet && (debug || self.source_for(s.kind, s.pos).is_some()) {
                    jobs.push((4, s.id));
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        jobs.sort_unstable();
        let mut free: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                self.my_worker(i) && self.units.job[i] == 0 && self.units.order[i] == Order::Idle
            })
            .collect();
        // Workers helping a conveyor or hub that builds on its own leave it
        // for a site that cannot start without them.
        let mut helpers: Vec<usize> = (0..self.units.len())
            .filter(|&i| {
                let job = self.units.job[i];
                job != 0
                    && self.my_worker(i)
                    && self.structure(job - 1).is_some_and(|s| {
                        is_network(s.kind) && !s.eco.built && !s.eco.wreck && self.on_net(s.id)
                    })
            })
            .collect();
        for (rank, id) in jobs {
            if free.is_empty() && rank <= 1 {
                free.append(&mut helpers);
            }
            if free.is_empty() || (rank > 1 && free.iter().all(|&i| self.units.job[i] != 0)) {
                break;
            }
            let s = self.structure(id).expect("listed structure exists");
            let (k, _) = free
                .iter()
                .enumerate()
                .filter(|&(_, &i)| rank <= 1 || self.units.job[i] == 0)
                .map(|(k, &i)| (k, self.units.pos[i].dist2(s.pos)))
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .expect("a worker is free");
            let i = free.swap_remove(k);
            let spot = self.work_spot(s, self.units.pos[i]);
            let left = self.units.job[i];
            self.units.job[i] = id + 1;
            self.units.job_at[i] = spot;
            self.units.order[i] = Order::Move(spot);
            self.units.waypoints[i].clear();
            let bits = self.units.id[i].to_bits();
            if left != 0 {
                if let Some(e) = self.eco_mut(left - 1) {
                    e.claimed = 0;
                }
            }
            if let Some(e) = self.eco_mut(id) {
                e.claimed = bits;
            }
        }
    }

    /// Whether unit `i` is a worker of the side being stepped.
    fn my_worker(&self, i: usize) -> bool {
        self.units.side[i] == self.side && is_worker(self.units.kind[i])
    }

    /// Queue a unit at a factory. Combat units need their combat robotics
    /// level first (except in debug mode).
    pub fn queue_unit(&mut self, factory: u32, kind: UnitKind) {
        if !self.debug && !self.research.unlocks(kind) {
            return;
        }
        if let Some(Some(s)) = self.structures.get_mut(factory as usize) {
            if s.kind.builds().contains(&kind) && s.eco.queue.len() < QUEUE_MAX {
                s.eco.queue.push(kind);
            }
        }
    }

    /// Remove the last queued unit; refunds it if it was paid for.
    pub fn cancel_unit(&mut self, factory: u32) {
        if let Some(Some(s)) = self.structures.get_mut(factory as usize) {
            if !s.kind.builds().is_empty() && !s.eco.queue.is_empty() {
                let last = s.eco.queue.pop().expect("not empty");
                if s.eco.queue.is_empty() && s.eco.queue_paid {
                    s.eco.queue_paid = false;
                    s.eco.queue_t = 0.0;
                    let (ore, crystals, _) = last.build_cost();
                    self.bank.ore += ore;
                    self.bank.crystals += crystals;
                }
            }
        }
    }

    /// Total rounds in magazines and the most they hold.
    pub fn ammo_totals(&self) -> (f32, f32) {
        self.structures
            .iter()
            .flatten()
            .filter(|s| s.side == self.side)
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

    /// The conveyor that ends at node `to` on a run of chained conveyors
    /// starting at node `from`.
    fn belt_between(w: &World, from: u32, to: u32) -> Option<u32> {
        w.structures.iter().flatten().find_map(|s| {
            let b = s.eco.belt.as_ref()?;
            if b.from != Link::Node(from) {
                return None;
            }
            let (mut id, mut end) = (s.id, b.to);
            while let Link::Belt(next) = end {
                id = next;
                end = w.structure(next)?.eco.belt.as_ref()?.to;
            }
            (end == Link::Node(to)).then_some(id)
        })
    }

    #[test]
    fn belts_measure_their_rate_and_the_base_reports_its_ratios() {
        let mut w = landed();
        run(&mut w, 30.0);
        let busiest = w
            .structures
            .iter()
            .flatten()
            .filter_map(|s| s.eco.belt.as_ref())
            .flat_map(|b| b.lines.iter().map(|l| (l.rate, b.max_rate(), l.stall)))
            .fold(
                (0.0f32, 0.0f32, 0.0f32),
                |m, v| if v.0 > m.0 { v } else { m },
            );
        assert!(busiest.0 > 10.0, "{busiest:?}");
        assert!(busiest.0 <= busiest.1 + 1.0 && (0.0..=1.0).contains(&busiest.2));
        let r = w.ratios();
        // One large drill, one munitions plant, two machine guns.
        assert!(r[0] > 0.0 && r[1] == 0.0);
        assert_eq!(r[2], PLANT_RATE * 60.0);
        assert_eq!(r[3], PLANT_RATE * AMMO_PER_CRATE * 60.0);
        let mg = WeaponKind::MachineGun.stats().rate * 60.0 * 2.0;
        assert!((r[4] - mg).abs() < 1.0, "{} vs {mg}", r[4]);
    }

    #[test]
    fn production_keeps_whole_minutes() {
        let mut p = Prod::default();
        for s in 0..150 {
            p.add(P_ORE, 1.0);
            if s % 2 == 0 {
                p.add(P_AMMO_MADE, 2.0);
            }
            p.roll();
        }
        assert_eq!(p.minutes.len(), 2);
        assert_eq!(p.minutes[0][P_ORE], 60.0);
        assert_eq!(p.minutes[1][P_AMMO_MADE], 60.0);
        assert_eq!(p.minute_s, 30);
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
            .flat_map(|b| b.lines.iter().map(|l| l.items.len()))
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
    fn conveyors_bridge_narrow_water_and_nothing_else_stands_on_it() {
        // A pond south of the Core (north is -z), `z0` to `z1` meters out.
        let flood = |z0: f32, z1: f32| {
            let mut t = crate::terrain::Terrain::flat(crate::world::MAP_HALF);
            t.water_level = Some(-1.0);
            for c in 0..t.n * t.n {
                let p = t.cell_center(c);
                let wet = p.y < -z0 && p.y > -z1 && p.x.abs() < 20.0;
                t.wet[c] = wet;
                t.blocked[c] = wet;
            }
            let mut w = World::with_terrain(5, t);
            w.apply(&Command::Land(0));
            let cp = w.structure(w.core_id.unwrap()).unwrap().pos;
            (w, cp)
        };
        // 26 m of water under a 45 m conveyor: too wide.
        let (mut w, cp) = flood(14.0, 40.0);
        let r = w.place(StructKind::Conveyor, cp, cp + V2::new(0.0, -45.0), 0.0);
        assert_eq!(r, Err(PlaceError::WaterTooWide));
        assert_eq!(
            w.check_place(
                StructKind::Wall,
                cp + V2::new(-10.0, -20.0),
                cp + V2::new(10.0, -20.0)
            )
            .map(|_| ()),
            Err(PlaceError::Water)
        );
        // 14 m: bridged, the deck a meter above the water.
        let (mut w, cp) = flood(14.0, 28.0);
        let id = w
            .place(StructKind::Conveyor, cp, cp + V2::new(0.0, -45.0), 0.0)
            .unwrap();
        let deck = &w.structure(id).unwrap().eco.belt.as_ref().unwrap().deck;
        let (y, _) = deck.point(21.0);
        assert!(y >= -1.0 + crate::terrain::WATER_DECK - 1e-3, "{y}");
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
        // A large drill takes two conveyors; one leads to the Core already.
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
        assert!(r.is_ok(), "a line may be drawn to a drill: {r:?}");
        let r = w.place(StructKind::Conveyor, dp + V2::new(0.0, 12.0), dp, 0.0);
        assert_eq!(r, Err(PlaceError::NoPort));
        // A machine gun takes four; one leads to the other gun already.
        let mg = ids(&w, StructKind::MachineGun)[1];
        let gp = w.structure(mg).unwrap().pos;
        for _ in 0..3 {
            assert!(w.place(StructKind::Conveyor, cp, gp, 0.0).is_ok());
        }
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

    /// Removes every worker, so nothing speeds construction up.
    fn no_workers(w: &mut World) {
        for i in (0..w.units.len()).rev() {
            if is_worker(w.units.kind[i]) {
                w.units.remove_at(i);
            }
        }
    }

    /// Core at the origin with a chain of two hubs to its east, laid from
    /// the far end: (Core, near conveyor, near hub, far conveyor, far hub).
    fn chain() -> (World, [u32; 5]) {
        let mut w = World::flat(5);
        w.bank.ore = 5000.0;
        let core = w
            .place_built(StructKind::Core, V2::ZERO, V2::ZERO, 0.0)
            .unwrap();
        let (n, f) = (V2::new(40.0, 0.0), V2::new(80.0, 0.0));
        let far = put(&mut w, StructKind::Hub, f, f);
        let near = put(&mut w, StructKind::Hub, n, n);
        let far_belt = put(&mut w, StructKind::Conveyor, f, n);
        let near_belt = put(&mut w, StructKind::Conveyor, n, V2::ZERO);
        (w, [core, near_belt, near, far_belt, far])
    }

    #[test]
    fn the_network_builds_outward_from_the_core_without_workers() {
        let (mut w, ids) = chain();
        no_workers(&mut w);
        let mut done: Vec<u32> = Vec::new();
        for _ in 0..60 * crate::TICK_HZ {
            step(&mut w);
            let going = ids
                .iter()
                .filter(|&&i| {
                    let e = &w.structure(i).unwrap().eco;
                    !e.built && e.paid > 0.0
                })
                .count();
            assert!(going <= 1, "pieces of one chain build one at a time");
            for &i in &ids {
                if w.structure(i).unwrap().eco.built && !done.contains(&i) {
                    done.push(i);
                }
            }
        }
        assert_eq!(done, ids, "built in order from the Core");
    }

    #[test]
    fn a_conveyor_grows_from_the_end_the_network_reaches() {
        let (mut w, ids) = chain();
        no_workers(&mut w);
        step(&mut w);
        let near = w.structure(ids[1]).unwrap();
        // Both were drawn from the far side toward the Core.
        assert_eq!(near.eco.belt.as_ref().unwrap().to, Link::Node(ids[0]));
        assert!(near.eco.from_end && near.eco.paid > 0.0);
        let far = w.structure(ids[3]).unwrap();
        assert!(far.eco.waits && far.eco.paid == 0.0);
        assert_eq!(far.eco.status, Status::Waiting);
        run(&mut w, 40.0);
        let far = w.structure(ids[3]).unwrap();
        assert!(far.eco.built && far.eco.from_end);
    }

    #[test]
    fn a_worker_near_speeds_the_network_up() {
        let paid = |worker: bool| {
            let (mut w, ids) = chain();
            no_workers(&mut w);
            if worker {
                w.apply(&Command::Spawn {
                    kind: UnitKind::Bot,
                    center: V2::new(20.0, 3.0),
                    count: 1,
                    spread: 0.0,
                });
            }
            run(&mut w, 1.0);
            let e = &w.structure(ids[1]).unwrap().eco;
            assert_eq!(e.helped, worker);
            e.paid
        };
        let (alone, helped) = (paid(false), paid(true));
        assert!(
            (helped / alone - WORKER_BUILD_FACTOR).abs() < 0.3,
            "{alone} alone, {helped} with a worker"
        );
    }

    #[test]
    fn a_free_worker_comes_to_help_and_stays_until_it_is_built() {
        let (mut w, ids) = chain();
        no_workers(&mut w);
        w.apply(&Command::Spawn {
            kind: UnitKind::Bot,
            center: V2::new(20.0, 14.0),
            count: 1,
            spread: 0.0,
        });
        let mut helped = false;
        for _ in 0..20 * crate::TICK_HZ {
            step(&mut w);
            let e = &w.structure(ids[1]).unwrap().eco;
            if e.built {
                break;
            }
            assert!(!helped || e.helped, "the worker left before it was built");
            helped |= e.helped;
        }
        assert!(helped && w.structure(ids[1]).unwrap().eco.built);
    }

    #[test]
    fn a_helper_leaves_for_a_site_that_needs_a_kit() {
        let (mut w, ids) = chain();
        no_workers(&mut w);
        w.apply(&Command::Spawn {
            kind: UnitKind::Bot,
            center: V2::new(20.0, 3.0),
            count: 1,
            spread: 0.0,
        });
        run(&mut w, 1.0);
        assert_eq!(w.units.job[0], ids[1] + 1);
        let p = V2::new(20.0, 16.0);
        let gun = put(&mut w, StructKind::MachineGun, p, p);
        run(&mut w, 0.6);
        assert_eq!(w.units.job[0], gun + 1);
        assert_eq!(w.structure(ids[1]).unwrap().eco.claimed, 0);
    }

    #[test]
    fn a_wrecked_conveyor_waits_for_a_worker() {
        let (mut w, ids) = chain();
        no_workers(&mut w);
        run(&mut w, 60.0);
        w.structures[ids[1] as usize].as_mut().unwrap().hp = 0.0;
        run(&mut w, 20.0);
        let e = &w.structure(ids[1]).unwrap().eco;
        assert!(!e.built && e.paid == 0.0);
        assert_eq!(e.status, Status::NeedsKit);
        w.apply(&Command::Spawn {
            kind: UnitKind::Bot,
            center: V2::new(20.0, 10.0),
            count: 1,
            spread: 0.0,
        });
        run(&mut w, 20.0);
        assert!(w.structure(ids[1]).unwrap().eco.built);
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

    /// Places a structure and fails the test if it is refused.
    fn put(w: &mut World, kind: StructKind, a: V2, b: V2) -> u32 {
        w.place(kind, a, b, 0.0)
            .unwrap_or_else(|e| panic!("{kind:?} at {a:?}: {e:?}"))
    }

    #[test]
    fn a_full_drill_says_whether_any_route_takes_its_ore() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        let at = V2::new(30.0, -30.0);
        w.deposits.push(crate::map::Deposit {
            kind: Resource::Ore,
            pos: at,
            radius: 6.0,
            amount: 50000.0,
            richness: 1.0,
        });
        let built = |w: &mut World, id: u32| {
            w.structures[id as usize].as_mut().unwrap().finish();
            w.links_dirty = true;
            run(w, 0.2);
        };
        let drill = put(&mut w, StructKind::DrillLarge, at, at);
        built(&mut w, drill);
        // Its only conveyor ends on open ground.
        let open = put(&mut w, StructKind::Conveyor, at, V2::new(60.0, -30.0));
        built(&mut w, open);
        run(&mut w, 60.0);
        assert_eq!(w.structure(drill).unwrap().eco.status, Status::NoRoute);
        // Through two hubs to the Core: the ore leaves.
        let h1_at = V2::new(40.0, 15.0);
        let h2_at = V2::new(25.0, 30.0);
        for (a, b) in [(h1_at, h1_at), (h2_at, h2_at)] {
            let h = put(&mut w, StructKind::Hub, a, b);
            built(&mut w, h);
        }
        for (a, b) in [(at, h1_at), (h1_at, h2_at), (h2_at, V2::ZERO)] {
            let c = put(&mut w, StructKind::Conveyor, a, b);
            built(&mut w, c);
        }
        // A crystal drill joins the same hub.
        let cat = V2::new(60.0, 30.0);
        w.deposits.push(crate::map::Deposit {
            kind: Resource::Crystal,
            pos: cat,
            radius: 6.0,
            amount: 50000.0,
            richness: 1.0,
        });
        let cd = put(&mut w, StructKind::CrystalDrill, cat, cat);
        built(&mut w, cd);
        let c = put(&mut w, StructKind::Conveyor, cat, h1_at);
        built(&mut w, c);
        run(&mut w, 120.0);
        for id in [drill, cd] {
            let st = w.structure(id).unwrap().eco.status;
            assert!(!matches!(st, Status::NoRoute | Status::Blocked), "{st:?}");
        }
    }

    #[test]
    fn an_outpost_is_built_supplied_and_held() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        let plant = ids(&w, StructKind::MunitionsPlant)[0];
        let core = w.core_id.unwrap();
        // A second ore deposit 140 m out, past the Core's reach.
        w.deposits.push(crate::map::Deposit {
            kind: Resource::Ore,
            pos: V2::new(10.0, -140.0),
            radius: 6.0,
            amount: 5000.0,
            richness: 1.0,
        });
        let hub_at = V2::new(-12.0, -28.0);
        let hub = put(&mut w, StructKind::Hub, hub_at, hub_at);
        w.structures[hub as usize].as_mut().unwrap().finish();
        w.links_dirty = true;
        put(&mut w, StructKind::Conveyor, V2::ZERO, hub_at);
        put(&mut w, StructKind::Conveyor, V2::new(0.0, -16.0), hub_at);
        let depot_at = V2::new(-12.0, -140.0);
        let depot = put(&mut w, StructKind::Depot, depot_at, depot_at);
        put(&mut w, StructKind::Conveyor, hub_at, V2::new(-12.0, -70.0));
        put(
            &mut w,
            StructKind::Conveyor,
            V2::new(-12.0, -70.0),
            V2::new(-12.0, -110.0),
        );
        put(
            &mut w,
            StructKind::Conveyor,
            V2::new(-12.0, -110.0),
            depot_at,
        );
        let g1 = put(
            &mut w,
            StructKind::MachineGun,
            V2::new(-2.0, -152.0),
            V2::ZERO,
        );
        let g2 = put(
            &mut w,
            StructKind::MachineGun,
            V2::new(-22.0, -152.0),
            V2::ZERO,
        );
        put(
            &mut w,
            StructKind::Wall,
            V2::new(-34.0, -162.0),
            V2::new(8.0, -162.0),
        );
        let drill_at = V2::new(10.0, -140.0);
        let drill = put(&mut w, StructKind::DrillSmall, drill_at, drill_at);
        put(&mut w, StructKind::Conveyor, drill_at, depot_at);
        let _ = (core, plant);

        // Guard the depot while it is built.
        let walkers: Vec<_> = (0..w.units.len())
            .filter(|&i| w.units.kind[i] == UnitKind::Walker)
            .map(|i| w.units.id[i])
            .collect();
        w.apply(&Command::Order {
            units: walkers.clone(),
            order: Order::Guard {
                id: depot,
                at: V2::ZERO,
            },
            queue: false,
        });
        run(&mut w, 2.0);
        // The guns wait: nothing in reach to build them from yet.
        assert_eq!(w.structure(g1).unwrap().eco.status, Status::OutOfReach);
        assert_eq!(
            w.structure(depot).unwrap().eco.site,
            SiteStatus::UnderConstruction
        );

        // A wave arrives while the outpost is going up.
        run(&mut w, 60.0);
        w.apply(&Command::Spawn {
            kind: UnitKind::Drone,
            center: V2::new(-12.0, -200.0),
            count: 60,
            spread: 6.0,
        });
        let mut all_built = false;
        for _ in 0..12 {
            run(&mut w, 20.0);
            all_built = w.structures.iter().flatten().all(|s| s.eco.built);
            if all_built {
                break;
            }
        }
        assert!(all_built, "outpost not finished");
        assert!(w.structure(depot).is_some(), "depot lost");
        let near_depot = (0..w.units.len())
            .filter(|&i| w.units.kind[i] == UnitKind::Walker)
            .filter(|&i| w.units.pos[i].dist(depot_at) < 30.0)
            .count();
        assert!(near_depot >= 3, "walkers did not guard: {near_depot}");
        assert_eq!(w.count_team(crate::kinds::Team::Hive), 0);

        // Switch the branch to ammunition.
        w.apply(&Command::HubRule {
            id: hub,
            filter: AMMO,
            priority: false,
        });
        run(&mut w, 120.0);
        let d = w.structure(depot).unwrap();
        // Only ammunition comes down the branch now; ore comes from the
        // outpost's own drill.
        let branch = d.eco.ins[0];
        assert_eq!(w.structure(branch).unwrap().eco.provides, AMMO);
        for g in [g1, g2] {
            let st = w.structure(g).unwrap().eco.status;
            assert!(
                matches!(st, Status::Ok | Status::LowAmmo),
                "gun {g}: {st:?}"
            );
        }
        assert_eq!(d.eco.site, SiteStatus::SelfSustaining);
        assert!(w.structure(drill).unwrap().eco.built);
    }

    #[test]
    fn hub_rules_filter_and_prioritize() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let hub_at = V2::new(-12.0, -28.0);
        let hub = put(&mut w, StructKind::Hub, hub_at, hub_at);
        run(&mut w, 0.1);
        put(&mut w, StructKind::Conveyor, V2::ZERO, hub_at);
        let da_at = V2::new(-12.0, -64.0);
        let db_at = V2::new(-44.0, -28.0);
        let da = put(&mut w, StructKind::Depot, da_at, da_at);
        let db = put(&mut w, StructKind::Depot, db_at, db_at);
        put(&mut w, StructKind::Conveyor, hub_at, da_at);
        put(&mut w, StructKind::Conveyor, hub_at, db_at);
        run(&mut w, 0.1);
        w.apply(&Command::HubRule {
            id: hub,
            filter: ALL_ITEMS,
            priority: true,
        });
        run(&mut w, 50.0);
        let ore = |w: &World, id: u32| w.structure(id).unwrap().eco.ore;
        // Priority: the first output takes what it can before the second.
        assert!(ore(&w, da) > ore(&w, db), "{} {}", ore(&w, da), ore(&w, db));
        // Ammunition only: no more ore through the hub.
        w.apply(&Command::HubRule {
            id: hub,
            filter: AMMO,
            priority: false,
        });
        run(&mut w, 30.0);
        let (oa, ob) = (ore(&w, da), ore(&w, db));
        run(&mut w, 10.0);
        assert_eq!((ore(&w, da), ore(&w, db)), (oa, ob));
    }

    #[test]
    fn a_site_joined_by_conveyor_builds_from_the_core() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        let core = w.core_id.unwrap();
        // Core -> hub at 30 m (in reach) -> hub at 72 m (past the 64 m reach).
        w.apply(&Command::Debug(true));
        let mid = V2::new(-12.0, -28.0);
        let far = V2::new(-28.0, -66.0);
        let first = put(&mut w, StructKind::Hub, mid, mid);
        run(&mut w, 0.1);
        w.apply(&Command::Debug(false));
        let hub = put(&mut w, StructKind::Hub, far, far);
        let p = w.structure(hub).unwrap().pos;
        assert_eq!(w.source_for(StructKind::Hub, p), None);
        put(&mut w, StructKind::Conveyor, V2::ZERO, mid);
        put(&mut w, StructKind::Conveyor, mid, far);
        let _ = first;
        run(&mut w, 0.2);
        assert!(w.on_net(hub) && w.on_net(core));
        assert_eq!(w.source_for(StructKind::Hub, p), Some(Source::Bank));
        run(&mut w, 120.0);
        assert!(w.structure(hub).unwrap().eco.built, "joined site not built");
    }

    #[test]
    fn conveyors_end_at_separate_ports_on_the_footprint_edge() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let hub_at = V2::new(-12.0, -28.0);
        let hub = put(&mut w, StructKind::Hub, hub_at, hub_at);
        let da = put(
            &mut w,
            StructKind::Depot,
            V2::new(-12.0, -64.0),
            V2::new(-12.0, -64.0),
        );
        let db = put(
            &mut w,
            StructKind::Depot,
            V2::new(-20.0, -64.0),
            V2::new(-20.0, -64.0),
        );
        run(&mut w, 0.1);
        // Drawn from just outside the hub: still snaps to it.
        let near = hub_at + V2::new(0.0, -(half_side(StructKind::Hub) + 2.0));
        let (pa, pb) = (w.structure(da).unwrap().pos, w.structure(db).unwrap().pos);
        put(&mut w, StructKind::Conveyor, near, pa);
        put(&mut w, StructKind::Conveyor, near, pb);
        let hp = w.structure(hub).unwrap().pos;
        let h = half_side(StructKind::Hub);
        let ends: Vec<V2> = w
            .structures
            .iter()
            .flatten()
            .filter(|s| {
                s.eco
                    .belt
                    .as_ref()
                    .is_some_and(|b| b.from == Link::Node(hub))
            })
            .map(|s| s.a)
            .collect();
        assert_eq!(ends.len(), 2);
        let (a1, a2) = (ends[0], ends[1]);
        for a in [a1, a2] {
            assert!(
                (a.y - (hp.y - h)).abs() < 1e-3,
                "not on the hub's edge: {a:?} {hp:?}"
            );
        }
        assert!(a1.dist(a2) > 0.75, "same port: {a1:?} {a2:?}");
        let e = w.structure(hub).unwrap();
        assert_eq!(e.eco.outs.len(), 2);
    }

    #[test]
    fn conveyors_leave_and_enter_ports_square() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let h1 = V2::new(-12.0, -28.0);
        let h2 = V2::new(-40.0, -45.0);
        let a = put(&mut w, StructKind::Hub, h1, h1);
        let b = put(&mut w, StructKind::Hub, h2, h2);
        run(&mut w, 0.1);
        let (p1, p2) = (w.structure(a).unwrap().pos, w.structure(b).unwrap().pos);
        // Two lines between the same hubs: each a chain of conveyors.
        for _ in 0..2 {
            put(&mut w, StructKind::Conveyor, p1, p2);
            run(&mut w, 0.1);
        }
        let belts: Vec<&Structure> = w
            .structures
            .iter()
            .flatten()
            .filter(|s| s.kind == StructKind::Conveyor && s.pos.x < -10.0 && s.pos.y < -25.0)
            .collect();
        let square = |s: &Structure, center: V2, at: V2, other: V2| {
            let n = port_normal(center, at);
            let d = (other - at) * (1.0 / at.dist(other));
            assert!(n.dot(d) > 0.999, "not square at {at:?}: {d:?} vs {n:?}");
            let _ = s;
        };
        let mut ports = Vec::new();
        for s in &belts {
            let bl = s.eco.belt.as_ref().unwrap();
            if bl.from == Link::Node(a) {
                square(s, p1, s.a, s.b);
                ports.push(s.a);
            }
            if bl.to == Link::Node(b) {
                square(s, p2, s.b, s.a);
                ports.push(s.b);
            }
        }
        assert_eq!(ports.len(), 4, "{belts:?}");
        for i in 0..4 {
            for j in i + 1..4 {
                assert!(ports[i].dist(ports[j]) > 0.75, "shared port");
            }
        }
        assert!(belt_between(&w, a, b).is_some());
    }

    #[test]
    fn a_full_side_uses_the_next_side_and_a_full_node_refuses() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let h = V2::new(-12.0, -40.0);
        let hub = put(&mut w, StructKind::Hub, h, h);
        run(&mut w, 0.1);
        let c = w.structure(hub).unwrap().pos;
        let mut placed = 0;
        for k in 0..12 {
            let x = -40.0 + k as f32 * 6.0;
            if w.place(StructKind::Conveyor, c, V2::new(x, -70.0), 0.0)
                .is_ok()
            {
                placed += 1;
            }
            run(&mut w, 0.1);
        }
        let ports = w.structure(hub).unwrap().ports();
        assert_eq!(placed, ports, "one conveyor per port");
        let r = w.place(StructKind::Conveyor, c, V2::new(-12.0, -75.0), 0.0);
        assert_eq!(r, Err(PlaceError::NoPort));
    }

    #[test]
    fn crossing_conveyors_join_through_a_hub() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let h1 = V2::new(-12.0, -28.0);
        let h2 = V2::new(-40.0, -30.0);
        put(&mut w, StructKind::Hub, h1, h1);
        put(&mut w, StructKind::Hub, h2, h2);
        let da = put(
            &mut w,
            StructKind::Depot,
            V2::new(-12.0, -66.0),
            V2::new(-12.0, -66.0),
        );
        let db = put(
            &mut w,
            StructKind::Depot,
            V2::new(0.0, -52.0),
            V2::new(0.0, -52.0),
        );
        run(&mut w, 0.1);
        put(&mut w, StructKind::Conveyor, V2::ZERO, h1);
        put(&mut w, StructKind::Conveyor, V2::ZERO, h2);
        let (pa, pb) = (w.structure(da).unwrap().pos, w.structure(db).unwrap().pos);
        let down = put(&mut w, StructKind::Conveyor, h1, pa);
        run(&mut w, 1.0);
        let hubs = ids(&w, StructKind::Hub).len();
        let across = put(&mut w, StructKind::Conveyor, h2, pb);
        let _ = across;
        assert_eq!(ids(&w, StructKind::Hub).len(), hubs + 1, "no interleaver");
        assert!(w.structure(down).is_none(), "crossed line not split");
        run(&mut w, 60.0);
        let ore = |w: &World, id: u32| w.structure(id).unwrap().eco.ore;
        assert!(
            ore(&w, da) > 0.0 && ore(&w, db) > 0.0,
            "{} {}",
            ore(&w, da),
            ore(&w, db)
        );
    }

    #[test]
    fn a_route_stays_whole_where_it_crosses_a_conveyor() {
        for k in 0..8 {
            let mut w = landed();
            w.apply(&Command::SetSpawning(false));
            w.apply(&Command::Debug(true));
            let at = |x: f32, y: f32| V2::new(x, y);
            let h1 = at(-12.0, -28.0);
            let far = at(-12.0, -66.0);
            put(&mut w, StructKind::Hub, h1, h1);
            put(&mut w, StructKind::Hub, far, far);
            put(&mut w, StructKind::Conveyor, V2::ZERO, h1);
            put(&mut w, StructKind::Conveyor, h1, far);
            run(&mut w, 0.2);
            // From the far hub's side across its line to a depot that only
            // this route joins, at a slant so it turns at both ends.
            let h2 = at(-30.0, -56.0);
            put(&mut w, StructKind::Hub, h2, h2);
            put(&mut w, StructKind::Conveyor, far, h2);
            let d = at(2.0 + k as f32 * 2.0, -44.0 - k as f32 * 2.0);
            let Ok(depot) = w.place(StructKind::Depot, d, d, 0.0) else {
                continue;
            };
            run(&mut w, 0.2);
            let p = w.structure(depot).unwrap().pos;
            put(&mut w, StructKind::Conveyor, h2, p);
            run(&mut w, 40.0);
            assert!(w.on_net(depot), "{k}: cut off");
            assert!(w.structure(depot).unwrap().eco.ore > 0.0, "{k}: no ore");
        }
    }

    #[test]
    fn a_conveyor_with_a_filter_is_bridged_over() {
        let mut w = landed();
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        let h1 = V2::new(-12.0, -28.0);
        let h2 = V2::new(-40.0, -30.0);
        put(&mut w, StructKind::Hub, h1, h1);
        put(&mut w, StructKind::Hub, h2, h2);
        let da = put(
            &mut w,
            StructKind::Depot,
            V2::new(-12.0, -66.0),
            V2::new(-12.0, -66.0),
        );
        let db = put(
            &mut w,
            StructKind::Depot,
            V2::new(0.0, -52.0),
            V2::new(0.0, -52.0),
        );
        run(&mut w, 0.1);
        put(&mut w, StructKind::Conveyor, V2::ZERO, h1);
        put(&mut w, StructKind::Conveyor, V2::ZERO, h2);
        let (pa, pb) = (w.structure(da).unwrap().pos, w.structure(db).unwrap().pos);
        let down = put(&mut w, StructKind::Conveyor, h1, pa);
        run(&mut w, 1.0);
        w.apply(&Command::BeltFilter {
            id: down,
            filter: AMMO,
        });
        let hubs = ids(&w, StructKind::Hub).len();
        let across = put(&mut w, StructKind::Conveyor, h2, pb);
        assert_eq!(
            ids(&w, StructKind::Hub).len(),
            hubs,
            "joined a filtered conveyor"
        );
        assert!(w.structure(down).is_some() && w.structure(across).is_some());
    }
}
