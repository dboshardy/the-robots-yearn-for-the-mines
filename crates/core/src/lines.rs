//! Which way the two lines of every conveyor run.
//!
//! A conveyor has an ammunition line and a resource line (ore and
//! crystals). Each runs either way along it, whichever way the network needs,
//! so one chain of conveyors brings ammunition out to the guns and ore back
//! to the Core, wherever the chain was started from. The direction a
//! conveyor was drawn in only decides between routes of similar length.
//!
//! - Ammunition runs away from the munitions plants: every line from the end
//!   nearer a plant to the end farther from it.
//! - Ore and crystals run from the drills to the Core by the shortest way.
//!   Then every plant and depot the Core can still reach gets ore from its
//!   store, and the others get it from drills. A line runs one way at a
//!   time, so where drills send resources in, the Core cannot send ore out
//!   to a plant on the same conveyor: that takes a second one. A depot that
//!   runs low goes first: the lines from the Core turn toward it until it
//!   is stocked, then turn back.
//!
//! Conveyors drawn end to end count as one here.

use std::collections::BinaryHeap;

use crate::economy::{
    forwards, Item, Link, AMMO, CRYSTAL, LINES, LINE_AMMO, LINE_BITS, LINE_RES, ORE,
};
use crate::structures::StructKind;
use crate::world::World;

/// A line against the direction its conveyor was drawn in counts as this
/// many times as long.
const AGAINST: f32 = 4.0;

/// Conveyors joined end to end between two nodes, in drawn order.
struct Edge {
    a: u32,
    b: u32,
    belts: Vec<u32>,
    len: f32,
    block: u8,
}

/// Shortest ways from (or toward) a set of nodes.
struct Reach {
    dist: Vec<f32>,
    /// The edge a node is reached by.
    via: Vec<Option<usize>>,
}

impl Reach {
    fn has(&self, n: u32) -> bool {
        self.dist[n as usize].is_finite()
    }
}

/// Shortest-first queue entry: distance bits (never negative), then node.
type Next = std::cmp::Reverse<(u32, u32)>;

struct Net {
    edges: Vec<Edge>,
    /// Edges at each node.
    at: Vec<Vec<usize>>,
    /// Item bits a node passes on.
    pass: Vec<u8>,
}

impl Net {
    /// Shortest ways for `item` to flow from `seeds` (`toward`: to them),
    /// keeping to the directions already in `flow` (1 as drawn, -1 against,
    /// 0 open).
    fn reach(&self, seeds: &[u32], toward: bool, item: u8, flow: &[i8]) -> Reach {
        let n = self.at.len();
        let mut r = Reach {
            dist: vec![f32::INFINITY; n],
            via: vec![None; n],
        };
        let mut heap: BinaryHeap<Next> = BinaryHeap::new();
        for &s in seeds {
            r.dist[s as usize] = 0.0;
            heap.push(std::cmp::Reverse((0, s)));
        }
        while let Some(std::cmp::Reverse((d, u))) = heap.pop() {
            let d = f32::from_bits(d);
            if d > r.dist[u as usize] {
                continue;
            }
            if d > 0.0 && self.pass[u as usize] & item == 0 {
                continue;
            }
            for &k in &self.at[u as usize] {
                let e = &self.edges[k];
                if e.block & item == item || e.a == e.b {
                    continue;
                }
                let v = if e.a == u { e.b } else { e.a };
                let dir: i8 = if (e.a == u) != toward { 1 } else { -1 };
                if flow[k] == -dir {
                    continue;
                }
                let step = e.len.max(0.01) * if dir > 0 { 1.0 } else { AGAINST };
                let nd = d + step;
                if nd < r.dist[v as usize] {
                    r.dist[v as usize] = nd;
                    r.via[v as usize] = Some(k);
                    heap.push(std::cmp::Reverse((nd.to_bits(), v)));
                }
            }
        }
        r
    }

    /// Fixes the directions of the edges `r` reaches node `n` by, and calls
    /// `visit` for each node on the way but the seed.
    fn claim(&self, r: &Reach, n: u32, toward: bool, flow: &mut [i8], mut visit: impl FnMut(u32)) {
        let mut at = n;
        while let Some(k) = r.via[at as usize] {
            visit(at);
            let e = &self.edges[k];
            let from = if e.a == at { e.b } else { e.a };
            // The item flows from `from` to `at`, or back when toward.
            flow[k] = if (e.a == from) != toward { 1 } else { -1 };
            at = from;
        }
    }
}

impl World {
    /// Built conveyors as edges between built nodes. Ones that lead nowhere
    /// are left out.
    fn conveyor_net(&self) -> Net {
        let n = self.structures.len();
        let built = |id: u32| self.structure(id).filter(|s| s.eco.built);
        let mut net = Net {
            edges: Vec::new(),
            at: vec![Vec::new(); n],
            pass: vec![0; n],
        };
        for s in self.structures.iter().flatten() {
            if s.eco.built && forwards(s.kind) {
                net.pass[s.id as usize] = !s.eco.block;
            }
            let Some(Link::Node(a)) = s.eco.belt.as_ref().map(|b| b.from) else {
                continue;
            };
            let mut e = Edge {
                a,
                b: a,
                belts: Vec::new(),
                len: 0.0,
                block: 0,
            };
            let mut at = s.id;
            let end = loop {
                let Some(c) = built(at) else { break None };
                let Some(b) = &c.eco.belt else { break None };
                e.belts.push(at);
                e.len += b.len;
                e.block |= c.eco.block;
                match b.to {
                    Link::Belt(next) if e.belts.len() <= n => at = next,
                    Link::Node(x) => break Some(x),
                    _ => break None,
                }
            };
            let Some(b) = end else { continue };
            if built(a).is_none() || built(b).is_none() {
                continue;
            }
            e.b = b;
            let k = net.edges.len();
            net.at[a as usize].push(k);
            net.at[b as usize].push(k);
            net.edges.push(e);
        }
        net
    }

    /// Gives every conveyor line its direction. Returns whether any changed.
    pub(crate) fn orient_lines(&mut self) -> bool {
        let net = self.conveyor_net();
        let n = self.structures.len();
        let mut plants = Vec::new();
        let mut ore_drills = Vec::new();
        let mut crystal_drills = Vec::new();
        let mut users = Vec::new();
        let mut low = Vec::new();
        for s in self.structures.iter().flatten().filter(|s| s.eco.built) {
            let dry = s
                .eco
                .deposit
                .is_some_and(|d| self.deposits.get(d).is_none_or(|d| d.amount < 1.0));
            match s.kind {
                StructKind::MunitionsPlant => {
                    plants.push(s.id);
                    users.push(s.id);
                }
                StructKind::Depot if s.eco.target[Item::Ore as usize] > 0 => {
                    users.push(s.id);
                    if s.eco.low {
                        low.push(s.id);
                    }
                }
                StructKind::DrillLarge | StructKind::DrillSmall if !dry => ore_drills.push(s.id),
                StructKind::CrystalDrill if !dry => crystal_drills.push(s.id),
                _ => {}
            }
        }
        let core = self.core_ids();

        // Ammunition: away from the plants.
        let open = vec![0i8; net.edges.len()];
        let ammo = net.reach(&plants, false, AMMO, &open);
        let mut flow_ammo = open.clone();
        for (k, e) in net.edges.iter().enumerate() {
            let (da, db) = (ammo.dist[e.a as usize], ammo.dist[e.b as usize]);
            if e.block & AMMO == 0 && da.min(db).is_finite() {
                flow_ammo[k] = if (da, e.a) <= (db, e.b) { 1 } else { -1 };
            }
        }

        // Resources: from the Core's store to depots that run low first.
        let mut flow = open;
        let mut fed = vec![false; n];
        let out = net.reach(&core, false, ORE, &flow);
        for &u in &low {
            net.claim(&out, u, false, &mut flow, |x| fed[x as usize] = true);
        }
        // Then from the drills in to the Core.
        let home = net.reach(&core, true, ORE, &flow);
        for &d in &ore_drills {
            net.claim(&home, d, true, &mut flow, |_| ());
        }
        let crystal_home = net.reach(&core, true, CRYSTAL, &flow);
        for &d in &crystal_drills {
            net.claim(&crystal_home, d, true, &mut flow, |_| ());
        }
        // Then from the Core's store out to plants and depots, and from
        // drills to those the store cannot reach.
        let out = net.reach(&core, false, ORE, &flow);
        for &u in &users {
            net.claim(&out, u, false, &mut flow, |x| fed[x as usize] = true);
        }
        let mined = net.reach(&ore_drills, false, ORE, &flow);
        for &u in users.iter().filter(|&&u| !out.has(u)) {
            net.claim(&mined, u, false, &mut flow, |_| ());
        }
        // What is left helps along where it can.
        let from_drills: Vec<u32> = ore_drills.iter().chain(&crystal_drills).copied().collect();
        let sinks: Vec<u32> = core.iter().chain(&users).copied().collect();
        let sink = net.reach(&sinks, true, ORE, &flow);
        let laden = net.reach(&from_drills, false, ORE | CRYSTAL, &flow);
        let kind = |id: u32| self.structure(id).map_or(StructKind::Wall, |s| s.kind);
        for (k, e) in net.edges.iter().enumerate() {
            if flow[k] != 0 {
                continue;
            }
            let (ka, kb) = (kind(e.a), kind(e.b));
            let (oa, ob) = (out.dist[e.a as usize], out.dist[e.b as usize]);
            let (ha, hb) = (sink.dist[e.a as usize], sink.dist[e.b as usize]);
            let feeds = fed[e.b as usize] && oa < ob;
            flow[k] = if ka.mines().is_some() || kb == StructKind::MunitionsPlant || feeds {
                // Out of a drill, into a plant, or a second line the way
                // the store's ore goes.
                1
            } else if kb.mines().is_some() || ka == StructKind::MunitionsPlant {
                -1
            } else if ha > hb && hb.is_finite() && laden.has(e.a) {
                1
            } else if hb > ha && ha.is_finite() && laden.has(e.b) {
                -1
            } else {
                0
            };
        }

        // Which items can be had at each node.
        let mut avail = vec![0u8; n];
        let stored = net.reach(&core, false, ORE, &flow);
        let dug = net.reach(&ore_drills, false, ORE, &flow);
        for (id, a) in avail.iter_mut().enumerate() {
            let id = id as u32;
            if ammo.has(id) {
                *a |= AMMO;
            }
            if stored.has(id) || dug.has(id) {
                *a |= ORE;
            }
        }

        let mut dirs = vec![[0i8; LINES]; n];
        for (k, e) in net.edges.iter().enumerate() {
            for &b in &e.belts {
                dirs[b as usize][LINE_AMMO] = flow_ammo[k];
                dirs[b as usize][LINE_RES] = flow[k];
            }
        }
        let mut changed = false;
        for (id, s) in self.structures.iter_mut().enumerate() {
            let Some(s) = s else { continue };
            s.eco.reach = avail[id];
            if let Some(b) = s.eco.belt.as_mut() {
                let len = b.len;
                for (line, &dir) in b.lines.iter_mut().zip(&dirs[id]) {
                    changed |= line.flow != dir;
                    line.set_flow(dir, len);
                }
            }
        }
        changed
    }

    /// Takes items off lines, and out of nodes that pass them on, when
    /// nothing ahead takes them any more after lines turned. Ore and
    /// crystals go to the Core's store; ammunition is dropped.
    pub(crate) fn clear_strays(&mut self) {
        let mut back = vec![[0u32; 3]; self.bases.len() + 1];
        for id in 0..self.structures.len() {
            let Some(s) = &self.structures[id] else {
                continue;
            };
            let keep = if s.eco.belt.is_some() {
                [
                    self.line_wants(id as u32, LINE_AMMO),
                    self.line_wants(id as u32, LINE_RES),
                ]
            } else {
                [self.forward_bits(id as u32); LINES]
            };
            let Some(s) = self.structures[id].as_mut() else {
                continue;
            };
            let back = &mut back[s.side as usize];
            if let Some(b) = s.eco.belt.as_mut() {
                for (line, keep) in b.lines.iter_mut().zip(keep) {
                    if !std::mem::take(&mut line.turned) {
                        continue;
                    }
                    line.items.retain(|it| {
                        let stay = keep & it.kind.bit() != 0;
                        if !stay {
                            back[it.kind as usize] += 1;
                        }
                        stay
                    });
                }
            } else if forwards(s.kind) {
                for it in Item::ALL {
                    if keep[0] & it.bit() == 0 {
                        back[it as usize] += u32::from(s.eco.out[it as usize]);
                        s.eco.out[it as usize] = 0;
                    }
                }
            }
        }
        for (side, back) in back.into_iter().enumerate() {
            let bank = self.bank_mut(side as u8);
            bank.ore += back[Item::Ore as usize] as f32;
            bank.crystals += back[Item::Crystal as usize] as f32;
        }
    }

    /// Item bits the end of a conveyor's line takes.
    fn line_wants(&self, id: u32, line: usize) -> u8 {
        let Some(b) = self.structure(id).and_then(|s| s.eco.belt.as_ref()) else {
            return 0;
        };
        if b.lines[line].flow == 0 {
            return 0;
        }
        self.structure(id).map_or(0, |s| s.eco.wants) & LINE_BITS[line]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::economy::Status;
    use crate::map::{Deposit, Resource};
    use crate::math::V2;
    use crate::structures::PlaceError;

    /// A landed base in debug mode (everything builds at once), no Hive.
    fn base() -> World {
        let mut w = World::flat(5);
        w.apply(&Command::Land(0));
        w.apply(&Command::SetSpawning(false));
        w.apply(&Command::Debug(true));
        w
    }

    fn run(w: &mut World, secs: f32) {
        for _ in 0..(secs * crate::TICK_HZ as f32) as usize {
            crate::tick::step(w);
        }
    }

    fn put(w: &mut World, kind: StructKind, p: V2) -> u32 {
        w.place(kind, p, p, 0.0)
            .unwrap_or_else(|e| panic!("{kind:?} at {p:?}: {e:?}"))
    }

    fn join(w: &mut World, a: V2, b: V2) -> u32 {
        w.place(StructKind::Conveyor, a, b, 0.0)
            .unwrap_or_else(|e| panic!("conveyor {a:?} to {b:?}: {e:?}"))
    }

    fn drill(w: &mut World, kind: StructKind, p: V2, amount: f32) -> u32 {
        w.deposits.push(Deposit {
            kind: if kind == StructKind::CrystalDrill {
                Resource::Crystal
            } else {
                Resource::Ore
            },
            pos: p,
            radius: 6.0,
            amount,
            richness: 1.0,
        });
        put(w, kind, p)
    }

    fn mag(w: &World, id: u32) -> f32 {
        w.structure(id).unwrap().eco.mag
    }

    fn delivered(w: &World, belt: u32) -> [f32; LINES] {
        let b = w.structure(belt).unwrap().eco.belt.as_ref().unwrap();
        [b.lines[0].rate, b.lines[1].rate]
    }

    fn flows(w: &World, belt: u32) -> [i8; LINES] {
        let b = w.structure(belt).unwrap().eco.belt.as_ref().unwrap();
        [b.lines[0].flow, b.lines[1].flow]
    }

    const CHAIN: [V2; 3] = [
        V2::new(-12.0, -40.0),
        V2::new(-12.0, -80.0),
        V2::new(-12.0, -120.0),
    ];
    const DIG: V2 = V2::new(-12.0, -150.0);

    /// Core, three turrets in a row and a crystal drill past the last, with
    /// the conveyors drawn outward or inward and laid in that order.
    fn chain(inward: bool) -> (World, Vec<u32>, Vec<u32>) {
        let mut w = base();
        let mut at = vec![V2::ZERO];
        at.extend(CHAIN);
        at.push(DIG);
        let guns = [
            StructKind::MachineGun,
            StructKind::Lancer,
            StructKind::Autocannon,
        ]
        .iter()
        .zip(CHAIN)
        .map(|(&k, p)| put(&mut w, k, p))
        .collect::<Vec<_>>();
        drill(&mut w, StructKind::CrystalDrill, DIG, 5000.0);
        // The base's plant, joined to the Core by the landing layout.
        let mut belts = Vec::new();
        if inward {
            for k in (1..at.len()).rev() {
                belts.push(join(&mut w, at[k], at[k - 1]));
                run(&mut w, 1.0);
            }
            belts.reverse();
        } else {
            for k in 1..at.len() {
                belts.push(join(&mut w, at[k - 1], at[k]));
                run(&mut w, 1.0);
            }
        }
        for &g in &guns {
            w.structures[g as usize].as_mut().unwrap().eco.mag = 0.0;
        }
        (w, guns, belts)
    }

    #[test]
    fn a_chain_of_turrets_brings_ammunition_out_and_crystals_in() {
        for inward in [false, true] {
            let (mut w, guns, belts) = chain(inward);
            run(&mut w, 1.0);
            w.apply(&Command::Debug(false));
            w.bank.crystals = 0.0;
            run(&mut w, 200.0);
            assert!(w.bank.crystals > 30.0, "inward {inward}: no crystals");
            assert!(mag(&w, guns[0]) > 100.0 && mag(&w, guns[2]) > 100.0);
            for &b in &belts {
                let f = flows(&w, b);
                assert!(f[LINE_RES] != 0, "inward {inward}");
                assert_eq!(f[LINE_RES], if inward { 1 } else { -1 });
            }
            for &b in &belts[..3] {
                assert_eq!(flows(&w, b)[LINE_AMMO], if inward { -1 } else { 1 });
            }
            assert_eq!(
                w.structure(guns[2]).unwrap().eco.provides & AMMO,
                AMMO,
                "inward {inward}"
            );
        }
    }

    #[test]
    fn a_full_resource_line_does_not_hold_up_ammunition() {
        let mut w = base();
        let depot = put(&mut w, StructKind::Depot, CHAIN[0]);
        let gun = put(&mut w, StructKind::MachineGun, CHAIN[1]);
        join(&mut w, V2::ZERO, CHAIN[0]);
        join(&mut w, CHAIN[0], CHAIN[1]);
        run(&mut w, 120.0);
        // Refuse all ore from now on: what is on the line stays there.
        w.structures[depot as usize].as_mut().unwrap().eco.ore = 1.0e6;
        w.structures[gun as usize].as_mut().unwrap().eco.mag = 0.0;
        run(&mut w, 60.0);
        assert!(mag(&w, gun) > 100.0, "{}", mag(&w, gun));
    }

    #[test]
    fn a_large_drill_empties_a_landing_site_vein_in_the_set_time() {
        let mut w = base();
        let vein = w.map.vein;
        let at = V2::new(-80.0, -80.0);
        drill(&mut w, StructKind::DrillLarge, at, vein);
        // Two conveyors: one carries less than the drill digs.
        for p in [V2::new(-80.0, -40.0), V2::new(-40.0, -80.0)] {
            let depot = put(&mut w, StructKind::Depot, p);
            w.structures[depot as usize].as_mut().unwrap().eco.target[0] = 30_000;
            join(&mut w, at, p);
        }
        let minutes = crate::tuning::get().large_drill_minutes;
        run(&mut w, minutes * 60.0 * 0.95);
        let left = |w: &World| w.deposits.last().unwrap().amount;
        assert!(left(&w) > 1.0);
        run(&mut w, minutes * 60.0 * 0.07);
        assert!(left(&w) < 1.0, "{} left", left(&w));
    }

    /// Ore a second a turret of `kind` passes from four drill lines to four
    /// depots.
    fn passed(kind: StructKind) -> f32 {
        let mut w = base();
        let c = V2::new(-80.0, -80.0);
        put(&mut w, kind, c);
        let lines = kind.ports() / 2;
        let mut out = Vec::new();
        for k in 0..lines {
            let x = c.x - 30.0 + 20.0 * k as f32;
            let p = V2::new(x, c.y - 30.0);
            drill(&mut w, StructKind::DrillLarge, p, 1.0e6);
            w.deposits.last_mut().unwrap().richness = 2.0;
            join(&mut w, p, c);
            let d = V2::new(x, c.y + 30.0);
            let depot = put(&mut w, StructKind::Depot, d);
            w.structures[depot as usize].as_mut().unwrap().eco.target[0] = 30_000;
            out.push(join(&mut w, c, d));
        }
        run(&mut w, 60.0);
        out.iter().map(|&b| delivered(&w, b)[LINE_RES]).sum::<f32>() / 60.0
    }

    #[test]
    fn larger_turrets_pass_on_more() {
        let near = |v: f32, want: f32| (v - want).abs() < want * 0.1;
        let small = passed(StructKind::MachineGun);
        let medium = passed(StructKind::Lancer);
        let large = passed(StructKind::HeavyCannon);
        assert!(near(small, 4.0), "{small}");
        assert!(near(medium, 8.0), "{medium}");
        assert!(near(large, 16.0), "{large}");
    }

    #[test]
    fn the_store_does_not_send_ore_around_in_a_loop() {
        let mut w = base();
        let hubs: Vec<V2> = vec![CHAIN[0], V2::new(20.0, -40.0)];
        for &h in &hubs {
            put(&mut w, StructKind::Hub, h);
        }
        join(&mut w, V2::ZERO, hubs[0]);
        join(&mut w, hubs[0], hubs[1]);
        join(&mut w, hubs[1], V2::ZERO);
        run(&mut w, 30.0);
        for s in w.structures.iter().flatten() {
            let Some(b) = &s.eco.belt else { continue };
            if s.id > 9 {
                let ore = b.lines[LINE_RES].items.len();
                assert_eq!(ore, 0, "ore going around");
            }
        }
    }

    #[test]
    fn a_line_turns_around_when_the_drill_beyond_runs_dry() {
        let mut w = base();
        let depot = put(&mut w, StructKind::Depot, CHAIN[0]);
        let far = V2::new(-12.0, -70.0);
        let trunk = join(&mut w, V2::ZERO, CHAIN[0]);
        run(&mut w, 1.0);
        assert_eq!(flows(&w, trunk)[LINE_RES], 1, "the store fills the depot");
        drill(&mut w, StructKind::DrillSmall, far, 200.0);
        join(&mut w, far, CHAIN[0]);
        run(&mut w, 1.0);
        assert_eq!(flows(&w, trunk)[LINE_RES], 1, "the depot is still low");
        run(&mut w, 90.0);
        let ore = |w: &World| w.structure(depot).unwrap().eco.ore;
        assert!(ore(&w) >= 300.0, "{}", ore(&w));
        assert_eq!(flows(&w, trunk)[LINE_RES], -1, "the drill's ore comes in");
        run(&mut w, 130.0);
        assert_eq!(flows(&w, trunk)[LINE_RES], 1, "nothing left to bring in");
    }

    #[test]
    fn a_depot_that_runs_low_is_filled_over_a_drill_line() {
        let mut w = base();
        let depot = put(&mut w, StructKind::Depot, CHAIN[0]);
        let trunk = join(&mut w, V2::ZERO, CHAIN[0]);
        let far = V2::new(-12.0, -70.0);
        drill(&mut w, StructKind::CrystalDrill, far, 1.0e6);
        join(&mut w, far, CHAIN[0]);
        w.structures[depot as usize].as_mut().unwrap().eco.ore = 300.0;
        run(&mut w, 1.0);
        assert_eq!(flows(&w, trunk)[LINE_RES], -1);
        w.structures[depot as usize].as_mut().unwrap().eco.ore = 50.0;
        run(&mut w, 1.0);
        assert_eq!(flows(&w, trunk)[LINE_RES], 1);
        run(&mut w, 120.0);
        assert!(w.structure(depot).unwrap().eco.ore >= 300.0);
        assert_eq!(flows(&w, trunk)[LINE_RES], -1);
    }

    #[test]
    fn conveyors_can_be_started_from_open_ground() {
        let mut w = base();
        let gun = put(&mut w, StructKind::MachineGun, CHAIN[0]);
        run(&mut w, 0.2);
        let mid = V2::new(-12.0, -20.0);
        let first = join(&mut w, mid, CHAIN[0]);
        let b = w.structure(first).unwrap().eco.belt.as_ref().unwrap();
        assert_eq!((b.from, b.to), (Link::Node(gun), Link::None));
        // From the Core onto its loose end: one conveyor to the gun.
        join(&mut w, V2::ZERO, mid);
        w.structures[gun as usize].as_mut().unwrap().eco.mag = 0.0;
        run(&mut w, 60.0);
        assert!(mag(&w, gun) > 100.0);
        assert_eq!(
            w.place(
                StructKind::Conveyor,
                V2::new(60.0, -60.0),
                V2::new(80.0, -60.0),
                0.0
            ),
            Err(PlaceError::NoStart)
        );
        let st = w.structure(first).unwrap().eco.status;
        assert_ne!(st, Status::Unlinked);
    }

    #[test]
    fn auto_joins_a_drill_to_the_nearest_turret() {
        let mut w = base();
        let gun = put(&mut w, StructKind::MachineGun, CHAIN[0]);
        join(&mut w, V2::ZERO, CHAIN[0]);
        run(&mut w, 0.2);
        let plan = crate::economy::plan_link(
            &w.terrain,
            &w.cell_kind,
            &w.own_views(),
            StructKind::DrillSmall,
            V2::new(-12.0, -60.0),
        )
        .expect("a way to the gun");
        assert_eq!(plan.to, Link::Node(gun));
    }
}
