//! Hive tactics: waves take the shortest path to the Core until the player
//! beats them back, then the Hive changes its attack.
//!
//! Each scored wave (see `sentry`) adds how far out it was stopped to a
//! pressure meter: 1 for a wave killed at its nest, 0 for one that reached
//! the Core, shared between the nests. When the meter reaches
//! `Tuning::adapt_after` the Hive responds and the meter starts again,
//! counting only waves launched after the change. Two responses:
//!
//! 1. Change direction: later waves walk through waypoints around the base
//!    and turn in from another side, the one with the least fire on the way.
//!    After two flanks have been beaten, waves go back to the shortest path.
//! 2. Surge: each nest's next `surge_waves` waves are larger. Only after a
//!    change of direction, and only if the scores fell.
//!
//! The size of a response is proportional to how fast the scores fell. They
//! are averaged over rounds (one wave per nest). `Tuning::adapt_drop` is the
//! fall from one round to the next that the design expects, and `r` the
//! largest fall since the last response divided by it. A surge adds `r`
//! times what `surge_mult` adds. A change of direction enlarges the next
//! waves only when the scores fell faster than designed, by `r - 1` times
//! that. `Tuning::surge_max` is the limit.
//!
//! Units launched before a change keep the route they set out on.
//!
//! This module also keeps a launched group together on the way: see
//! [`lane_dir`] and [`World::pack_leads`].

use std::collections::HashMap;
use std::sync::Arc;

use rayon::prelude::*;

use crate::flow::{FlowField, UNREACHABLE};
use crate::kinds::Team;
use crate::math::{angle_diff, V2};
use crate::miners::PLAYER;
use crate::sentry::Difficulty;
use crate::terrain::Terrain;
use crate::world::{Event, World};
use crate::TICK_HZ;

/// Defaults of the `[adapt]` tuning section.
pub const ADAPT_AFTER: f32 = 0.4;
pub const SURGE_MULT: f32 = 2.5;
pub const SURGE_WAVES: u32 = 2;
pub const ADAPT_DROP: f32 = 0.15;
pub const SURGE_MAX: f32 = 5.0;
/// A surge needs the score to fall at this share of the designed rate; less
/// is chance.
const SURGE_FROM: f32 = 0.2;

/// Flanks tried before waves return to the shortest path.
const FLANKS: usize = 2;
/// A new flank comes in at least this far from ones already tried, radians.
const APART: f32 = 0.6;
/// Closest a waypoint is to the Core, meters.
const ENTRY_MIN: f32 = 60.0;
/// Waypoints keep this far from the map edge, meters.
const EDGE: f32 = 36.0;
/// A waypoint counts as reached this close to it, meters.
const REACHED: f32 = 12.0;
const GOAL_RADIUS: f32 = 6.0;
/// Ways closer together than this are the same one to a wave, meters.
const WAY_WIDTH: f32 = 10.0;
/// Bearings a flank may come in at, degrees from the nests' own.
const OFFSETS: [f32; 8] = [60.0, -60.0, 90.0, -90.0, 120.0, -120.0, 150.0, -150.0];
/// Slowest pace a flanking wave is given time for, as a share of its lead
/// unit's speed.
const ROUTE_PACE: f32 = 0.5;

/// Share of its spawn offset a unit keeps on the march.
pub const LANE_KEEP: f32 = 0.6;
/// Leaders slow to no less than this share of their speed.
const LEAD_PACE: f32 = 0.6;
/// Packs stop forming up this close to the goal, meters.
const FORM_UNTIL: f32 = 30.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Tactic {
    /// Shortest path.
    Direct = 0,
    /// Around the base through waypoints.
    Flank = 1,
    /// Larger waves for a short time.
    Surge = 2,
}

impl Tactic {
    pub fn from_name(name: &str) -> Option<Tactic> {
        match name {
            "direct" => Some(Tactic::Direct),
            "flank" => Some(Tactic::Flank),
            "surge" => Some(Tactic::Surge),
            _ => None,
        }
    }
}

/// A way around the base.
#[derive(Clone)]
pub struct Route {
    pub id: u32,
    /// Waypoints, in order; the last is where it turns in to the Core.
    pub points: Vec<V2>,
    /// Flow field to each waypoint.
    fields: Vec<Arc<FlowField>>,
    /// Walking distance to the Core from each waypoint.
    rest: Vec<f32>,
    /// Walking distance from the nests to the Core this way, meters.
    pub length: f32,
}

impl Route {
    /// The field to walk by on leg `leg`; `None` once past the waypoints.
    pub fn leg(&self, leg: u8) -> Option<&FlowField> {
        self.fields.get(leg as usize).map(|f| f.as_ref())
    }

    fn build(&mut self, t: &Terrain, cost: &[f32], core: &FlowField) {
        self.fields = self
            .points
            .par_iter()
            .map(|p| Arc::new(FlowField::toward_with(t, cost, *p, GOAL_RADIUS)))
            .collect();
        let n = self.points.len();
        self.rest = vec![0.0; n];
        for k in (0..n).rev() {
            let p = self.points[k];
            self.rest[k] = match self.fields.get(k + 1) {
                Some(f) => f.dist_at(t, p) + self.rest[k + 1],
                None => core.dist_at(t, p),
            };
        }
    }

    /// Moves waypoints out of dead ends. Where the way on from a waypoint
    /// goes back along the way in, units leaving it would meet the ones
    /// still coming and block them, so it moves to where the two ways part.
    /// Returns whether any moved; the fields are then out of date.
    fn leave_dead_ends(&mut self, t: &Terrain, core: &FlowField, start: V2) -> bool {
        let mut moved = false;
        let mut from = start;
        for k in 0..self.points.len() {
            let f = &self.fields[k];
            let mut way_in = walk(f, t, from, f.dist_at(t, from).min(2000.0) * 1.5);
            way_in.push(self.points[k]);
            let on = self.fields.get(k + 1).map_or(core, |f| f.as_ref());
            let back = walk(on, t, self.points[k], 400.0)
                .into_iter()
                .take_while(|q| way_in.iter().any(|p| p.dist(*q) < WAY_WIDTH))
                .last();
            from = self.points[k];
            if let Some(q) = back.filter(|q| q.dist(from) > REACHED) {
                self.points[k] = t.nearest_open(q).unwrap_or(q);
                moved = true;
            }
        }
        moved
    }
}

/// The way `f` leads from `p`, a point every 2 m, for at most `max` meters.
fn walk(f: &FlowField, t: &Terrain, mut p: V2, max: f32) -> Vec<V2> {
    let mut way = vec![p];
    for _ in 0..(max / 2.0) as usize {
        let d = f.sample(t, p);
        if d == V2::ZERO || f.dist_at(t, p) < GOAL_RADIUS {
            break;
        }
        p += d * 2.0;
        way.push(p);
    }
    way
}

#[derive(Clone, Default)]
pub struct Tactics {
    /// 0 to `adapt_after`: how far the player has beaten the current attack.
    pub pressure: f32,
    /// Route of the waves launched now; 0: the shortest path.
    pub current: u32,
    /// Routes some unit may still be on.
    pub routes: Vec<Route>,
    /// Bearings of the flanks tried since waves last went direct.
    tried: Vec<f32>,
    /// Responses made.
    pub responses: u32,
    /// Waves launched before this tick do not count.
    changed: u64,
    next_route: u32,
    /// Scores of the waves of this round so far: sum and count.
    round: (f32, u32),
    /// Average score of the last full round.
    last_round: Option<f32>,
    /// Largest fall of that average since the last response.
    fall: f32,
    /// The last response was a change of direction.
    may_surge: bool,
}

impl Tactics {
    pub fn route(&self, id: u32) -> Option<&Route> {
        self.routes.iter().find(|r| id != 0 && r.id == id)
    }

    /// How fast the wave score fell since the last response, as a multiple
    /// of the designed rate.
    pub fn rate(&self) -> f32 {
        self.fall / crate::tuning::get().adapt_drop.max(1e-3)
    }

    /// Adds a wave's score to its round of `nests` waves. Returns whether
    /// that ended the round.
    fn count_round(&mut self, score: f32, nests: usize) -> bool {
        self.round.0 += score;
        self.round.1 += 1;
        if (self.round.1 as usize) < nests {
            return false;
        }
        let mean = self.round.0 / self.round.1 as f32;
        if let Some(last) = self.last_round {
            self.fall = self.fall.max(last - mean);
        }
        self.last_round = Some(mean);
        self.round = (0.0, 0);
        true
    }
}

/// Direction to walk at `p` for a unit whose place in its pack is `lane`
/// from the middle. The field's paths merge into single file, so the unit
/// reads the direction where the middle of its pack would be; the pack then
/// moves side by side. Near rock, structures or the goal it reads its own.
pub fn lane_dir(f: &FlowField, t: &Terrain, occupant: &[u32], p: V2, lane: V2) -> V2 {
    let own = f.sample(t, p);
    let left = f.dist_at(t, p);
    if own == V2::ZERO || lane == V2::ZERO || left == UNREACHABLE {
        return own;
    }
    let fade = ((left - 10.0) / 20.0).clamp(0.0, 1.0);
    let off = lane * fade;
    let mid = p - off;
    let there = f.dist_at(t, mid);
    // Beyond rock: not the same path.
    if there == UNREACHABLE || (there - left).abs() > off.len() * 1.5 + 2.0 {
        return own;
    }
    let d = f.sample(t, mid);
    let clear = |s: f32| {
        t.cell_of(p + d * s)
            .is_some_and(|c| !t.blocked[c] && occupant[c] == 0)
    };
    // Two ways around the same rock: follow one, or it turns back and forth.
    if d.dot(own) < 0.0 {
        return own;
    }
    if d == V2::ZERO || ![2.0, 4.0, 6.0, 8.0].into_iter().all(clear) {
        return own;
    }
    // It must bring this unit closer too, or it could circle in place.
    if f.dist_at(t, p + d * 8.0) > left - 2.0 {
        return own;
    }
    d
}

impl World {
    /// Per Hive unit, the share of its speed it walks at (1: full): units
    /// ahead of their pack slow down until the rest catches up.
    pub(crate) fn pack_leads(&self) -> Vec<f32> {
        let u = &self.units;
        let mut left = vec![f32::INFINITY; u.len()];
        // Per pack: walking distances left.
        let mut packs: HashMap<u32, Vec<f32>> = HashMap::new();
        for (i, left) in left.iter_mut().enumerate() {
            if u.pack[i] == 0 {
                continue;
            }
            let p = u.pos[i];
            let on = self.tactics.route(u.route[i]);
            let leg = on.and_then(|r| Some((r.leg(u.leg[i])?, r.rest[u.leg[i] as usize])));
            let d = match leg {
                Some((f, rest)) => f.dist_at(&self.terrain, p) + rest,
                None => self.way_to_core(u.prey[i]).dist_at(&self.terrain, p),
            };
            if d == UNREACHABLE {
                continue;
            }
            *left = d;
            packs.entry(u.pack[i]).or_default().push(d);
        }
        // The median: a few stragglers do not hold the pack up.
        let packs: HashMap<u32, (f32, usize)> = packs
            .into_iter()
            .map(|(k, mut ds)| {
                let n = ds.len();
                let (_, m, _) = ds.select_nth_unstable_by(n / 2, f32::total_cmp);
                (k, (*m, n))
            })
            .collect();
        left.iter()
            .enumerate()
            .map(|(i, &d)| {
                if d == f32::INFINITY || d < FORM_UNTIL {
                    return 1.0;
                }
                let (middle, n) = packs[&u.pack[i]];
                let lead = middle - d;
                let room = 2.0 + 0.6 * (n as f32).sqrt();
                1.0 - (1.0 - LEAD_PACE) * ((lead - room) / 8.0).clamp(0.0, 1.0)
            })
            .collect()
    }

    /// Whether the Hive changes its attack in this battle.
    pub fn adapts(&self) -> bool {
        self.spawner.config.adapt && self.sentry.difficulty != Difficulty::Off
    }

    /// Counts a scored wave: `score` 0 if it died at its nest, 1 if it
    /// reached the Core.
    pub(crate) fn wave_scored(&mut self, launched: u64, score: f32) {
        let nests = self.player_nests().len();
        if !self.adapts() || nests == 0 {
            return;
        }
        // Surge waves get closer because they are larger. The fall back
        // after them is not the player's doing, so rounds leave them out.
        let round_over = self.spawner.last_surge.is_none_or(|t| launched > t)
            && self.tactics.count_round(score, nests);
        if launched < self.tactics.changed {
            return;
        }
        self.tactics.pressure += (1.0 - score) / nests as f32;
        let surging = self.spawner.nodes.iter().any(|n| n.surge_waves > 0);
        let full = self.tactics.pressure >= crate::tuning::get().adapt_after - 1e-3;
        if !full || !round_over || surging {
            return;
        }
        let next = if self.tactics.may_surge && self.tactics.rate() >= SURGE_FROM {
            Tactic::Surge
        } else if self.tactics.tried.len() >= FLANKS {
            Tactic::Direct
        } else {
            Tactic::Flank
        };
        self.respond(next);
    }

    /// Changes the attack. A flank with no new way around goes back to
    /// the shortest path, or surges if waves already take it.
    pub(crate) fn respond(&mut self, tactic: Tactic) {
        let nests = self.player_nests();
        let Some(at) = nests.first().map(|&k| self.spawner.nodes[k].pos) else {
            return;
        };
        // Plan on the base as it stands now.
        self.update_fields();
        let mut did = tactic;
        match tactic {
            Tactic::Direct => {
                self.tactics.current = 0;
                self.tactics.tried.clear();
            }
            Tactic::Flank => match self.plan_flank() {
                Some((route, bearing)) => {
                    self.drop_old_routes();
                    self.tactics.current = route.id;
                    self.tactics.next_route = route.id;
                    self.tactics.routes.push(route);
                    self.tactics.tried.push(bearing);
                }
                // Every way around was tried: back to the shortest path.
                None if self.tactics.current != 0 => {
                    did = Tactic::Direct;
                    self.tactics.current = 0;
                    self.tactics.tried.clear();
                }
                None => did = Tactic::Surge,
            },
            Tactic::Surge => {}
        }
        let tuning = crate::tuning::get();
        // In proportion to how fast the score fell. One ordered without a
        // fall (console, or no way around left) has the designed size.
        let r = self.tactics.rate();
        let steps = match did {
            Tactic::Surge if r < SURGE_FROM => 1.0,
            Tactic::Surge => r,
            _ => (r - 1.0).max(0.0),
        };
        let most = tuning.surge_max.max(tuning.surge_mult);
        let size = (1.0 + (tuning.surge_mult - 1.0) * steps).min(most);
        if size != 1.0 {
            self.spawner.surge_size = size;
            for k in nests {
                self.spawner.nodes[k].surge_waves = tuning.surge_waves;
            }
        }
        self.tactics.may_surge = did != Tactic::Surge;
        self.tactics.fall = 0.0;
        self.tactics.pressure = 0.0;
        self.tactics.changed = self.tick;
        self.tactics.responses += 1;
        let y = self.terrain.height_at(at);
        self.queued_events.push(Event::HiveTactic {
            tactic: did,
            at: [at.x, y, at.y],
            size,
        });
    }

    /// Forgets routes no unit is on and no wave will take.
    fn drop_old_routes(&mut self) {
        let u = &self.units;
        let t = &mut self.tactics;
        let current = t.current;
        t.routes
            .retain(|r| r.id == current || u.route.contains(&r.id));
    }

    /// Rebuilds the routes' fields after a structure change.
    pub(crate) fn update_routes(&mut self) {
        self.drop_old_routes();
        for r in &mut self.tactics.routes {
            r.build(&self.terrain, &self.hive_cost, &self.core_field);
        }
    }

    /// Sends the units from dense index `from` on that go for the player
    /// along the current route.
    pub(crate) fn take_route(&mut self, from: usize) {
        let u = &mut self.units;
        for i in from..u.len() {
            if u.prey[i] == PLAYER {
                u.route[i] = self.tactics.current;
            }
        }
    }

    /// Extra ticks a wave launched now needs for the way around.
    pub(crate) fn route_ticks(&self) -> u64 {
        let Some(r) = self.tactics.route(self.tactics.current) else {
            return 0;
        };
        let extra = r.length - self.direct_length();
        let pace = (self.race().lead().stats().speed * ROUTE_PACE).max(0.1);
        (extra.max(0.0) / pace * TICK_HZ as f32) as u64
    }

    /// Nests whose waves go for the player.
    fn player_nests(&self) -> Vec<usize> {
        (0..self.spawner.nodes.len())
            .filter(|&k| self.node_prey(k) == PLAYER)
            .collect()
    }

    fn hive_middle(&self) -> V2 {
        let nests = self.player_nests();
        let at = nests.iter().map(|&k| self.spawner.nodes[k].pos);
        at.fold(V2::ZERO, |a, p| a + p) * (1.0 / nests.len().max(1) as f32)
    }

    fn direct_length(&self) -> f32 {
        let from = self.open_point(self.hive_middle());
        let d = self.core_field.dist_at(&self.terrain, from);
        if d == UNREACHABLE {
            from.dist(self.core_pos)
        } else {
            d
        }
    }

    /// The open cell a waypoint near `p` goes on, if the Core can be
    /// reached from it.
    fn waypoint(&self, p: V2) -> Option<V2> {
        let lim = self.terrain.half - EDGE;
        if p.x.abs() > lim || p.y.abs() > lim {
            return None;
        }
        let q = self.open_point(p);
        (q.dist(p) <= 20.0 && self.core_field.dist_at(&self.terrain, q) < UNREACHABLE).then_some(q)
    }

    /// Picks the way around the base with the least fire on it, among
    /// bearings not tried yet. Returns the route and its final bearing.
    fn plan_flank(&self) -> Option<(Route, f32)> {
        let core = self.core_pos;
        let from = self.hive_middle();
        let away = from - core;
        let (dist, bearing) = (away.len(), away.angle());
        // Everything that shoots: position, range, facing, half arc.
        let mut guns: Vec<(V2, f32, f32, f32)> = self
            .structures
            .iter()
            .flatten()
            .filter(|s| s.eco.built)
            .filter_map(|s| {
                let range = s.kind.weapon()?.stats().range * s.mods.range;
                Some((s.pos, range, s.yaw, s.half_arc()))
            })
            .collect();
        let u = &self.units;
        guns.extend((0..u.len()).filter_map(|i| {
            let w = u.kind[i].weapon()?;
            (u.team[i] == Team::Colony).then(|| (u.pos[i], w.stats().range, 0.0, 4.0))
        }));
        let fire = |p: V2| {
            guns.iter()
                .filter(|(g, range, yaw, half)| {
                    let d = p - *g;
                    d.len() <= *range && angle_diff(d.angle(), *yaw).abs() <= *half
                })
                .count() as f32
        };
        const STEP: f32 = 8.0;
        let mut best: Option<(f32, Vec<V2>, f32)> = None;
        for off in OFFSETS.map(f32::to_radians) {
            let to = bearing + off;
            if self
                .tactics
                .tried
                .iter()
                .any(|b| angle_diff(*b, to).abs() < APART)
            {
                continue;
            }
            // A point on `a`, as far out as `want` where the map allows it.
            let spot = |a: f32, want: f32| {
                (0..6)
                    .map(|k| want * (1.0 - 0.12 * k as f32))
                    .filter(|r| *r >= ENTRY_MIN)
                    .find_map(|r| self.waypoint(core + V2::from_angle(a) * r))
            };
            let legs = (off.abs() / 50f32.to_radians()).ceil().max(1.0) as usize;
            let points: Option<Vec<V2>> = (1..=legs)
                .map(|k| {
                    let s = k as f32 / legs as f32;
                    spot(bearing + off * s, dist * (1.0 - 0.35 * s))
                })
                .collect();
            let Some(points) = points else {
                continue;
            };
            // Meters under fire, times guns, plus half the meters walked.
            let mut cost = 0.0;
            let mut p = from;
            for &q in &points {
                let n = (p.dist(q) / STEP).ceil().max(1.0) as usize;
                for k in 0..n {
                    cost += fire(p.lerp(q, k as f32 / n as f32)) * STEP;
                }
                cost += p.dist(q) * 0.5;
                p = q;
            }
            cost += self.core_field.dist_at(&self.terrain, p) * 0.5;
            for _ in 0..200 {
                let d = self.core_field.sample(&self.terrain, p);
                if d == V2::ZERO || self.core_field.dist_at(&self.terrain, p) < STEP {
                    break;
                }
                cost += fire(p) * STEP;
                p += d * STEP;
            }
            if best.as_ref().is_none_or(|b| cost < b.0) {
                best = Some((cost, points, to));
            }
        }
        let (_, points, to) = best?;
        let mut route = Route {
            id: self.tactics.next_route + 1,
            points,
            fields: Vec::new(),
            rest: Vec::new(),
            length: 0.0,
        };
        route.build(&self.terrain, &self.hive_cost, &self.core_field);
        let start = self.open_point(from);
        if route.leave_dead_ends(&self.terrain, &self.core_field, start) {
            route.build(&self.terrain, &self.hive_cost, &self.core_field);
        }
        route.length = route.fields[0].dist_at(&self.terrain, start) + route.rest[0];
        route.length.is_finite().then_some((route, to))
    }
}

/// Whether a unit on a route has reached its waypoint, `left` meters of
/// walking away, or has no way to it and moves on.
pub fn leg_done(left: f32, lane: V2) -> bool {
    left <= REACHED + lane.len() || left == UNREACHABLE
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::Command;
    use crate::kinds::UnitKind;
    use crate::structures::StructKind;
    use crate::tick::step;

    /// Core at the origin, one nest to the east, three guns facing it.
    fn field() -> World {
        let mut w = World::flat(4);
        w.place_built(StructKind::Core, V2::ZERO, V2::ZERO, 0.0)
            .unwrap();
        for z in [-14.0, 0.0, 14.0] {
            let p = V2::new(24.0, z);
            w.place_built(StructKind::MachineGun, p, p, 0.0).unwrap();
        }
        w.update_fields();
        w.spawner.nodes.truncate(1);
        w.spawner.nodes[0].pos = V2::new(180.0, 0.0);
        w
    }

    #[test]
    fn the_farther_out_waves_die_the_sooner_the_hive_responds() {
        let waves = |score: f32| {
            let mut w = field();
            let mut n = 0;
            while w.tactics.responses == 0 && n < 100 {
                w.wave_scored(w.tick, score);
                n += 1;
            }
            n
        };
        assert_eq!(waves(0.0), 1);
        assert_eq!(waves(0.8), 2);
        assert_eq!(waves(0.9), 4);
        assert_eq!(
            waves(1.0),
            100,
            "a wave that got through calls for no change"
        );
    }

    /// Scores one wave per entry; returns the responses: tactic, route, size.
    fn responses(w: &mut World, scores: &[f32]) -> Vec<(Tactic, u32, f32)> {
        let mut seen = Vec::new();
        for &score in scores {
            w.tick += 1;
            w.wave_scored(w.tick, score);
            for e in w.queued_events.drain(..) {
                if let Event::HiveTactic { tactic, size, .. } = e {
                    seen.push((tactic, w.tactics.current, size));
                }
            }
            for n in &mut w.spawner.nodes {
                n.surge_waves = 0;
            }
        }
        seen
    }

    #[test]
    fn steady_scores_bring_new_directions_and_falling_ones_surges() {
        use Tactic::*;
        let order = |scores: &[f32]| -> Vec<(Tactic, u32)> {
            let seen = responses(&mut field(), scores);
            seen.into_iter().map(|(t, route, _)| (t, route)).collect()
        };
        assert_eq!(
            order(&[0.5; 4]),
            [(Flank, 1), (Flank, 2), (Direct, 0), (Flank, 3)]
        );
        // Never two surges in a row.
        assert_eq!(
            order(&[0.5, 0.4, 0.3, 0.2, 0.1]),
            [(Flank, 1), (Surge, 1), (Flank, 2), (Surge, 2), (Direct, 0)]
        );
    }

    #[test]
    fn the_response_is_proportional_to_how_fast_the_score_falls() {
        let size = |may_surge: bool, fall: f32| {
            let mut w = field();
            w.tactics.may_surge = may_surge;
            w.tactics.last_round = Some(0.9);
            w.tactics.pressure = 0.4;
            let (tactic, _, size) = responses(&mut w, &[0.9 - fall])[0];
            assert_eq!(w.tactics.rate(), 0.0, "starts again");
            (tactic, (size * 1000.0).round() / 1000.0)
        };
        use Tactic::*;
        let d = ADAPT_DROP;
        // A surge adds half as much at half the designed rate, twice as much
        // at twice, up to the limit.
        assert_eq!(size(true, d * 0.5), (Surge, 1.75));
        assert_eq!(size(true, d), (Surge, 2.5));
        assert_eq!(size(true, d * 2.0), (Surge, 4.0));
        assert_eq!(size(true, 0.9), (Surge, SURGE_MAX));
        // No fall, or a score that rises: no surge.
        assert_eq!(size(true, 0.0), (Flank, 1.0));
        assert_eq!(size(true, -0.1), (Flank, 1.0));
        // A new direction comes in larger only above the designed rate.
        assert_eq!(size(false, d), (Flank, 1.0));
        assert_eq!(size(false, d * 1.5), (Flank, 1.75));
        assert_eq!(size(false, d * 2.0), (Flank, 2.5));
    }

    #[test]
    fn rounds_average_the_nests_and_leave_surges_out() {
        let mut w = field();
        let n = w.spawner.nodes[0].clone();
        w.spawner.nodes.push(n);
        // Nests at different distances from the guns are no fall.
        for score in [0.9, 0.5, 0.5, 0.9] {
            w.wave_scored(1, score);
        }
        assert_eq!(w.tactics.rate(), 0.0);
        // Nor is the return to normal after a surge.
        w.spawner.last_surge = Some(20);
        for (launched, score) in [(19, 1.0), (20, 1.0), (21, 0.7), (21, 0.7)] {
            w.wave_scored(launched, score);
        }
        assert!(w.tactics.rate() < 0.01);
    }

    #[test]
    fn waves_from_before_a_change_and_difficulty_off_do_not_count() {
        let mut w = field();
        w.tick = 100;
        w.wave_scored(50, 0.0);
        assert_eq!(w.tactics.responses, 1);
        w.wave_scored(99, 0.0);
        assert_eq!(w.tactics.pressure, 0.0);
        w.apply(&Command::Difficulty(Difficulty::Off));
        w.wave_scored(100, 0.0);
        assert_eq!((w.tactics.pressure, w.tactics.responses), (0.0, 1));
    }

    #[test]
    fn a_flank_walks_around_the_guns_and_comes_in_from_another_side() {
        let mut w = field();
        w.infinite_ammo = true;
        w.respond(Tactic::Flank);
        w.apply(&Command::Wave(40));
        assert_eq!(w.count_team(Team::Hive), 40);
        let range = crate::weapons::WeaponKind::MachineGun.stats().range;
        // Bearing at which each drone first comes within 50 m of the Core.
        let mut inside = std::collections::HashMap::new();
        for _ in 0..(120 * TICK_HZ) {
            step(&mut w);
            for i in 0..w.units.len() {
                if w.units.kind[i] == UnitKind::Drone && w.units.pos[i].len() < 50.0 {
                    inside
                        .entry(w.units.id[i])
                        .or_insert(w.units.pos[i].angle());
                }
            }
        }
        assert!(inside.len() >= 30, "{} of 40 got close", inside.len());
        for b in inside.values() {
            assert!(
                b.abs() > 0.8,
                "came in at {b} rad, into the guns ({range} m)"
            );
        }
    }

    #[test]
    fn a_waypoint_in_a_dead_end_moves_to_where_the_way_on_parts() {
        let t = Terrain::flat(160.0);
        let cost = vec![1.0; t.blocked.len()];
        let start = V2::new(60.0, 0.0);
        let route = |to: V2| {
            let core = FlowField::toward_with(&t, &cost, to, GOAL_RADIUS);
            let mut r = Route {
                id: 1,
                points: vec![V2::ZERO],
                fields: Vec::new(),
                rest: Vec::new(),
                length: 0.0,
            };
            r.build(&t, &cost, &core);
            (r.leave_dead_ends(&t, &core, start), r.points[0])
        };
        // On to the far side: stays. Back past the start: moves there.
        assert_eq!(route(V2::new(-100.0, 0.0)), (false, V2::ZERO));
        let (moved, p) = route(V2::new(120.0, 0.0));
        assert!(moved && p.x > 50.0, "{p:?}");
    }

    #[test]
    fn nobody_is_pinned_behind_a_nest() {
        let mut w = field();
        let nest = V2::new(150.0, 0.0);
        w.spawn_group(UnitKind::Nest, nest, 1, 0.0);
        // Straight behind it, seen from the Core, alone and side by side.
        for z in [-1.5, 0.0, 1.5] {
            w.spawn_group(UnitKind::Strider, V2::new(158.0, z), 1, 0.0);
        }
        for _ in 0..(20 * TICK_HZ) {
            step(&mut w);
        }
        for i in 0..w.units.len() {
            if w.units.kind[i] == UnitKind::Strider {
                assert!(w.units.pos[i].x < 140.0, "pinned at {:?}", w.units.pos[i]);
            }
        }
    }

    #[test]
    fn a_surge_enlarges_only_the_next_waves() {
        let mut w = field();
        w.spawner.config.escalate_every_s = 0.0;
        w.spawner.config.jitter = 0.0;
        w.spawner.config.trickle = vec![];
        w.spawner.config.mix = vec![];
        w.spawner.config.wave_sizes = vec![20];
        w.spawner.start(0);
        w.respond(Tactic::Surge);
        let n = w.spawner.nodes[0].clone();
        assert_eq!(w.spawner.next_size(&n, 0), 50);
        let mut sizes = Vec::new();
        for tick in 0..(900 * TICK_HZ as u64) {
            sizes.extend(w.spawner.tick(tick).iter().map(|s| s.2));
        }
        assert_eq!(sizes[..4], [50, 50, 20, 20]);
    }
}
