//! Enemy spawn nodes. Each node spawns a steady trickle and periodic waves.
//! Node count, positions and timing come from the session seed, so the same
//! seed replays the same battle.

use crate::kinds::{Race, UnitKind};
use crate::math::{mix64, Rng, V2};
use crate::terrain::Terrain;
use crate::TICK_HZ;

/// Spawn settings for one race. Rates are per node.
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnConfig {
    /// Decides the unit waves are counted in (`Race::lead`).
    pub race: Race,
    pub nodes_min: u32,
    pub nodes_max: u32,
    /// Constant spawning, units per minute per node, by waves sent: entry
    /// (from_wave, rate) applies once the node has sent `from_wave` waves.
    /// Nothing trickles before the first wave.
    pub trickle: Vec<(u32, f32)>,
    /// Seconds from landing to the first wave: the time to build the first
    /// defenses. Nothing spawns before it, not even the trickle.
    pub first_wave_s: f32,
    /// Seconds between waves.
    pub wave_interval_s: f32,
    /// Units in each wave per node, in order; the last size repeats.
    pub wave_sizes: Vec<u32>,
    /// Random spread of each interval, as a fraction (0.2 = +-20%).
    pub jitter: f32,
    /// Specialists that join each wave on top of its lead units: (from wave
    /// index, kind, one per this many lead units, at least one).
    pub mix: Vec<(u32, UnitKind, u32)>,
    /// Every this many seconds of spawning, wave sizes and the trickle grow
    /// by `escalate_factor`. 0 turns escalation off.
    pub escalate_every_s: f32,
    pub escalate_factor: f32,
    /// Waves change direction and surge when beaten back (see `tactics`).
    pub adapt: bool,
}

impl SpawnConfig {
    /// Hive: wave based, with a low constant trickle.
    pub fn hive() -> SpawnConfig {
        SpawnConfig {
            race: Race::Hive,
            nodes_min: 2,
            nodes_max: 4,
            trickle: vec![(1, 1.0), (6, 2.0), (11, 3.0)],
            first_wave_s: 300.0,
            wave_interval_s: 75.0,
            wave_sizes: vec![1, 2, 4, 8, 10, 15, 30, 50, 100],
            jitter: 0.2,
            mix: vec![
                (3, UnitKind::Breacher, 8),
                (4, UnitKind::Warrior, 25),
                (5, UnitKind::Tunneler, 30),
            ],
            escalate_every_s: 300.0,
            escalate_factor: 1.5,
            adapt: true,
        }
    }

    /// Ascendant: fewer and later waves of striders, no trickle, colossi
    /// from the seventh wave.
    pub fn ascendant() -> SpawnConfig {
        SpawnConfig {
            race: Race::Ascendant,
            nodes_min: 2,
            nodes_max: 2,
            trickle: Vec::new(),
            first_wave_s: 420.0,
            wave_interval_s: 120.0,
            wave_sizes: vec![1, 1, 1, 1, 2, 2, 3, 4, 6],
            jitter: 0.2,
            mix: vec![(6, UnitKind::Colossus, 6)],
            escalate_every_s: 300.0,
            escalate_factor: 1.5,
            adapt: true,
        }
    }
}

impl SpawnConfig {
    /// Size of a node's wave number `sent` (0-based).
    pub fn wave_size(&self, sent: u32) -> u32 {
        let s = &self.wave_sizes;
        s.get(sent as usize).or(s.last()).copied().unwrap_or(0)
    }

    /// Specialists in a node's wave number `sent` of `lead` lead units.
    pub fn specialists(&self, sent: u32, lead: u32) -> Vec<(UnitKind, u32)> {
        self.mix
            .iter()
            .filter(|(from, _, _)| sent >= *from)
            .map(|&(_, k, per)| (k, (lead / per.max(1)).max(1)))
            .collect()
    }

    /// Trickle rate, units per minute, after `sent` waves.
    pub fn trickle_rate(&self, sent: u32) -> f32 {
        self.trickle
            .iter()
            .rev()
            .find(|(from, _)| sent >= *from)
            .map(|(_, r)| *r)
            .unwrap_or(0.0)
    }
}

#[derive(Clone, Debug)]
pub struct SpawnNode {
    pub pos: V2,
    pub kind: UnitKind,
    /// Tick of this node's next wave.
    pub next_wave: u64,
    pub waves_sent: u32,
    /// Walking distance to each side's Core over open ground, by side;
    /// empty without other miners (see `prey`).
    pub reach: Vec<f32>,
    /// Waves of a surge still to launch (see `tactics`).
    pub surge_waves: u32,
    /// Fractional units owed by the trickle.
    trickle_acc: f32,
    /// Supply of earlier waves too small to pay for a unit (wave curves,
    /// Ascendant only).
    owed: u32,
}

impl SpawnNode {
    /// Multiplier a surge of `size` puts on this node's next wave.
    fn surge(&self, size: f32) -> f32 {
        if self.surge_waves > 0 {
            size
        } else {
            1.0
        }
    }
}

pub struct Spawner {
    pub config: SpawnConfig,
    pub nodes: Vec<SpawnNode>,
    /// Off until the battle turns it on (tests and the stress scene keep it off).
    pub enabled: bool,
    /// Waves launched by the last `tick`: (node position, count).
    pub launched: Vec<(V2, u32)>,
    /// Ticks spawning has been on, for escalation and wave curves.
    pub active_ticks: u64,
    /// The designer's wave curves; when set, they decide each wave's
    /// supply and its mix instead of `wave_sizes` and `mix`.
    pub plan: Option<crate::waves::WavePlan>,
    /// Sentry multiplier on wave sizes (see `sentry`).
    pub sentry_mult: f32,
    /// Size factor of a surge's waves, and the tick the last of them
    /// launched at (see `tactics`).
    pub surge_size: f32,
    pub last_surge: Option<u64>,
    rng: Rng,
}

impl Spawner {
    /// Places nodes on open ground in the Hive area.
    pub fn generate(
        seed: u64,
        terrain: &Terrain,
        config: SpawnConfig,
        center: V2,
        radius: f32,
    ) -> Spawner {
        let mut rng = Rng::new(mix64(seed ^ 0x5a3e));
        let span = config.nodes_max.saturating_sub(config.nodes_min) + 1;
        let count = config.nodes_min + rng.below(span);
        let base = rng.range(0.0, std::f32::consts::TAU);
        let mut nodes = Vec::new();
        for i in 0..count {
            // Spread around the area's center, never on top of each other.
            let a = base + i as f32 * std::f32::consts::TAU / count as f32 + rng.range(-0.4, 0.4);
            let d = V2::from_angle(a) * (radius * rng.range(0.45, 0.85));
            let p = center + d;
            let p = terrain.nearest_open(p).unwrap_or(p);
            nodes.push(SpawnNode {
                pos: p,
                kind: config.race.lead(),
                next_wave: (config.first_wave_s * TICK_HZ as f32) as u64,
                waves_sent: 0,
                reach: Vec::new(),
                surge_waves: 0,
                trickle_acc: 0.0,
                owed: 0,
            });
        }
        Spawner {
            config,
            nodes,
            enabled: false,
            launched: Vec::new(),
            active_ticks: 0,
            plan: None,
            sentry_mult: 1.0,
            surge_size: 1.0,
            last_surge: None,
            rng,
        }
    }

    /// Turns spawning on with the countdown to the first wave starting now.
    pub fn start(&mut self, tick: u64) {
        self.enabled = true;
        for n in &mut self.nodes {
            let j = self.config.jitter * 0.25;
            let first = self.config.first_wave_s * (1.0 + self.rng.range(0.0, j));
            n.next_wave = tick + (first * TICK_HZ as f32) as u64;
        }
    }

    /// Units to spawn this tick as (kind, position, count, spread).
    pub fn tick(&mut self, tick: u64) -> Vec<(UnitKind, V2, u32, f32)> {
        let mut out = Vec::new();
        if !self.enabled {
            // The wave countdown pauses while spawning is off.
            for n in &mut self.nodes {
                n.next_wave += 1;
            }
            return out;
        }
        self.active_ticks += 1;
        let scale = self.scale();
        let node_count = self.nodes.len().max(1);
        for n in &mut self.nodes {
            // The trickle starts with the node's first wave.
            let rate = self.config.trickle_rate(n.waves_sent) * scale;
            n.trickle_acc += rate / 60.0 / TICK_HZ as f32;
            if n.trickle_acc >= 1.0 {
                let k = n.trickle_acc.floor();
                n.trickle_acc -= k;
                out.push((n.kind, n.pos, k as u32, TRICKLE_SPREAD));
            }
            if tick >= n.next_wave {
                let mult = self.sentry_mult * n.surge(self.surge_size);
                if n.surge_waves > 0 {
                    n.surge_waves -= 1;
                    self.last_surge = Some(tick);
                }
                let mut total = 0;
                if let Some(plan) = &self.plan {
                    let secs = self.active_ticks as f32 / TICK_HZ as f32;
                    let share = plan.supply_at(secs) * scale * mult / node_count as f32;
                    let race = self.config.race;
                    let (kinds, weights) = plan.roster(race);
                    let budget = share.round() as u32 + n.owed;
                    let mix = crate::waves::split(budget, kinds, weights, &mut self.rng);
                    if race == Race::Ascendant {
                        let spent: u32 = std::iter::zip(kinds, &mix)
                            .map(|(&k, c)| crate::waves::supply(k) * c)
                            .sum();
                        n.owed = budget - spent;
                    }
                    let spread = wave_spread(mix[0]);
                    for (k, &c) in mix.iter().enumerate() {
                        if c > 0 {
                            let kind = kinds[k];
                            out.push((kind, n.pos, c, if k == 0 { spread } else { spread * 0.6 }));
                            total += c;
                        }
                    }
                } else {
                    let count = scaled(
                        self.config.race,
                        self.config.wave_size(n.waves_sent),
                        scale * mult,
                    );
                    if count > 0 {
                        out.push((n.kind, n.pos, count, wave_spread(count)));
                        total = count;
                        for (k, c) in self.config.specialists(n.waves_sent, count) {
                            out.push((k, n.pos, c, wave_spread(count) * 0.6));
                            total += c;
                        }
                    }
                }
                if total > 0 {
                    self.launched.push((n.pos, total));
                }
                n.waves_sent += 1;
                let j = self.config.jitter;
                let gap = self.config.wave_interval_s * (1.0 + self.rng.range(-j, j));
                n.next_wave = tick + (gap * TICK_HZ as f32) as u64;
            }
        }
        out
    }

    /// Multiplier on wave sizes and the trickle: `escalate_factor` to the
    /// power of the escalation steps passed since spawning started.
    pub fn scale(&self) -> f32 {
        let c = &self.config;
        if c.escalate_every_s <= 0.0 {
            return 1.0;
        }
        let secs = self.active_ticks as f32 / TICK_HZ as f32;
        c.escalate_factor
            .powi((secs / c.escalate_every_s).floor() as i32)
    }

    /// Seconds until spawning next escalates, if it does.
    pub fn next_escalation_in(&self) -> Option<f32> {
        let every = self.config.escalate_every_s;
        if every <= 0.0 {
            return None;
        }
        let secs = self.active_ticks as f32 / TICK_HZ as f32;
        Some(every - secs.rem_euclid(every))
    }

    /// Size of a node's next wave, with escalation: units, or supply when
    /// a wave plan is set. `tick` is now.
    pub fn next_size(&self, node: &SpawnNode, tick: u64) -> u32 {
        let mult = self.sentry_mult * node.surge(self.surge_size);
        match &self.plan {
            Some(plan) => {
                let wait = node.next_wave.saturating_sub(tick) as f32 / TICK_HZ as f32;
                let secs = self.active_ticks as f32 / TICK_HZ as f32 + wait;
                let n = self.nodes.len().max(1) as f32;
                (plan.supply_at(secs) * self.scale() * mult / n).round() as u32
            }
            None => scaled(
                self.config.race,
                self.config.wave_size(node.waves_sent),
                self.scale() * mult,
            ),
        }
    }

    /// Where the wave plan is now, and the supply per wave there.
    pub fn plan_status(&self) -> Option<(crate::waves::PlanPos, f32)> {
        let plan = self.plan.as_ref()?;
        let secs = self.active_ticks as f32 / TICK_HZ as f32;
        Some((plan.pos_at(secs)?, plan.supply_at(secs)))
    }

    /// Seconds until the next scheduled wave from any node.
    pub fn next_wave_in(&self, tick: u64) -> Option<f32> {
        self.nodes
            .iter()
            .map(|n| n.next_wave.saturating_sub(tick) as f32 / TICK_HZ as f32)
            .min_by(f32::total_cmp)
    }

    /// Launch a wave of `count` units split over all nodes now (admin
    /// command). Does not change the schedule.
    pub fn wave_now(&self, count: u32) -> Vec<(UnitKind, V2, u32, f32)> {
        let n = self.nodes.len().max(1) as u32;
        self.nodes
            .iter()
            .enumerate()
            .map(|(i, node)| {
                let share = count / n + u32::from((i as u32) < count % n);
                (node.kind, node.pos, share, wave_spread(share))
            })
            .collect()
    }
}

/// A wave size times a factor. Striders are worth many drones each, so a
/// fraction of one is dropped, but no wave of them shrinks to nothing.
fn scaled(race: Race, n: u32, scale: f32) -> u32 {
    let v = n as f32 * scale;
    match race {
        Race::Ascendant => (v as u32).max(n.min(1)),
        _ => v.round() as u32,
    }
}

/// Spread of trickle spawns; waves spread wider (see `wave_spread`).
pub const TRICKLE_SPREAD: f32 = 3.0;

/// Radius a wave spawns over: grows with its size so drones do not start
/// packed on top of each other.
pub fn wave_spread(count: u32) -> f32 {
    10.0 + (count as f32).sqrt() * 0.9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_are_seeded_and_on_open_ground_in_the_area() {
        let t = Terrain::generate(11, 160.0, V2::ZERO);
        let c = V2::new(120.0, 0.0);
        let a = Spawner::generate(11, &t, SpawnConfig::hive(), c, 36.0);
        let b = Spawner::generate(11, &t, SpawnConfig::hive(), c, 36.0);
        assert!((2..=4).contains(&a.nodes.len()));
        assert_eq!(a.nodes.len(), b.nodes.len());
        for (x, y) in a.nodes.iter().zip(&b.nodes) {
            assert_eq!(x.pos, y.pos);
            assert!(!t.is_blocked(x.pos));
            assert!(x.pos.dist(c) < 50.0, "node outside the area: {:?}", x.pos);
        }
    }

    #[test]
    fn nothing_spawns_before_the_first_wave_then_trickle_and_waves() {
        let t = Terrain::flat(160.0);
        let mut s = Spawner::generate(3, &t, SpawnConfig::hive(), V2::new(120.0, 0.0), 36.0);
        s.start(0);
        let nodes = s.nodes.len() as u32;
        let first = (SpawnConfig::hive().first_wave_s * TICK_HZ as f32) as u64;
        for tick in 0..first {
            assert!(s.tick(tick).is_empty(), "spawned during the grace time");
        }
        let mut trickle = 0;
        let mut waves = 0;
        // Two minutes after the grace time.
        let end = first + 120 * TICK_HZ as u64;
        for tick in first..end {
            for (_, _, count, spread) in s.tick(tick) {
                if spread < 5.0 {
                    trickle += count;
                } else {
                    waves += 1;
                }
            }
        }
        assert!(waves >= nodes);
        assert!(trickle > 0);
    }

    #[test]
    fn specialists_join_later_waves() {
        let c = SpawnConfig::hive();
        assert!(c.specialists(2, 4).is_empty());
        assert_eq!(c.specialists(3, 8), [(UnitKind::Breacher, 1)]);
        assert_eq!(
            c.specialists(8, 100),
            [
                (UnitKind::Breacher, 12),
                (UnitKind::Warrior, 4),
                (UnitKind::Tunneler, 3)
            ]
        );
    }

    #[test]
    fn wave_sizes_and_trickle_follow_the_schedule() {
        let c = SpawnConfig::hive();
        let sizes: Vec<u32> = (0..11).map(|k| c.wave_size(k)).collect();
        assert_eq!(sizes, [1, 2, 4, 8, 10, 15, 30, 50, 100, 100, 100]);
        let rates: Vec<f32> = [0, 1, 5, 6, 10, 11, 20]
            .iter()
            .map(|&k| c.trickle_rate(k))
            .collect();
        assert_eq!(rates, [0.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0]);
    }

    #[test]
    fn spawning_grows_by_the_factor_every_period() {
        let t = Terrain::flat(160.0);
        let mut c = SpawnConfig::hive();
        c.escalate_every_s = 60.0;
        c.escalate_factor = 1.5;
        let mut s = Spawner::generate(5, &t, c, V2::new(120.0, 0.0), 36.0);
        s.start(0);
        assert_eq!(s.scale(), 1.0);
        let minute = 60 * TICK_HZ as u64;
        for tick in 0..minute {
            s.tick(tick);
        }
        assert!((s.scale() - 1.5).abs() < 1e-6);
        for tick in minute..minute * 2 {
            s.tick(tick);
        }
        assert!((s.scale() - 2.25).abs() < 1e-6);
        assert!((s.next_escalation_in().unwrap() - 60.0).abs() < 0.1);
        let n = s.nodes[0].clone();
        assert_eq!(
            s.next_size(&n, 0),
            scaled(Race::Hive, s.config.wave_size(n.waves_sent), 2.25)
        );
        s.config.escalate_every_s = 0.0;
        assert_eq!(s.scale(), 1.0);
    }

    #[test]
    fn an_ascendant_wave_plan_saves_supply_for_its_units() {
        use crate::waves::{supply, EndRule, WaveCurve, WavePlan};
        let t = Terrain::flat(160.0);
        let mut c = SpawnConfig::ascendant();
        c.escalate_every_s = 0.0;
        let mut s = Spawner::generate(8, &t, c, V2::new(120.0, 0.0), 36.0);
        let nodes = s.nodes.len() as u32;
        s.plan = Some(WavePlan {
            curves: vec![WaveCurve {
                name: "small".into(),
                length_s: 60.0,
                bars: vec![nodes as f32 * 10.0],
                end: EndRule::Repeat,
                carry: 0.0,
            }],
            weights: WavePlan::DEFAULT_WEIGHTS,
        });
        s.start(0);
        let mut spent = 0;
        for tick in 0..(40 * 60 * TICK_HZ as u64) {
            for (k, _, n, _) in s.tick(tick) {
                assert_eq!(k.race(), Race::Ascendant);
                spent += supply(k) * n;
            }
        }
        let waves: u32 = s.nodes.iter().map(|n| n.waves_sent).sum();
        let owed: u32 = s.nodes.iter().map(|n| n.owed).sum();
        // 10 supply does not pay for a strider; it adds up until it does.
        assert!(spent > 0);
        assert_eq!(spent + owed, waves * 10);
    }

    #[test]
    fn a_wave_plan_spends_its_supply_over_the_nodes() {
        use crate::waves::{supply, EndRule, WaveCurve, WavePlan};
        let t = Terrain::flat(160.0);
        let mut c = SpawnConfig::hive();
        c.escalate_every_s = 0.0;
        c.trickle = vec![];
        let mut s = Spawner::generate(8, &t, c, V2::new(120.0, 0.0), 36.0);
        let nodes = s.nodes.len() as u32;
        s.plan = Some(WavePlan {
            curves: vec![WaveCurve {
                name: "flat".into(),
                length_s: 60.0,
                bars: vec![nodes as f32 * 30.0],
                end: EndRule::Repeat,
                carry: 0.0,
            }],
            weights: WavePlan::DEFAULT_WEIGHTS,
        });
        s.start(0);
        assert_eq!(s.next_size(&s.nodes[0].clone(), 0), 30);
        let mut spent = 0;
        let mut kinds = std::collections::HashSet::new();
        for tick in 0..(30 * 60 * TICK_HZ as u64) {
            for (k, _, n, _) in s.tick(tick) {
                spent += supply(k) * n;
                kinds.insert(k);
            }
        }
        let waves: u32 = s.nodes.iter().map(|n| n.waves_sent).sum();
        assert!(waves > nodes * 5);
        assert_eq!(spent, waves * 30);
        assert!(kinds.len() >= 3, "{kinds:?}");
    }

    #[test]
    fn countdown_pauses_while_spawning_is_off() {
        let t = Terrain::flat(160.0);
        let mut s = Spawner::generate(4, &t, SpawnConfig::hive(), V2::new(120.0, 0.0), 36.0);
        let before = s.next_wave_in(0).unwrap();
        for tick in 0..(300 * TICK_HZ as u64) {
            assert!(s.tick(tick).is_empty());
        }
        let after = s.next_wave_in(300 * TICK_HZ as u64).unwrap();
        assert!((before - after).abs() < 0.1, "{before} vs {after}");
    }
}
