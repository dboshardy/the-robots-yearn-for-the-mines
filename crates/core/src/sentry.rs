//! The sentry: adjusts wave sizes to how well the player is holding.
//!
//! Every unit of a wave remembers the closest it came to the Core. When a
//! wave is over (all of it dead, or `WAVE_TIMEOUT_S` after launch), its
//! score is the mean progress of its units: 0 when they died where they
//! spawned, 1 when they reached the Core. A wave beaten far out raises the
//! multiplier on the following waves; a wave that got close lowers it, and
//! the waves after a good defense bring it back up. How hard it pushes each
//! way, and its limits, come from the difficulty.

use crate::kinds::Team;
use crate::world::World;
use crate::TICK_HZ;

/// A wave counts as over this long after launch, seconds.
pub const WAVE_TIMEOUT_S: f32 = 150.0;
/// Scores below this were beaten far out; above `CLOSE` got close.
pub const FAR: f32 = 0.5;
pub const CLOSE: f32 = 0.8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u8)]
pub enum Difficulty {
    /// No adjustment.
    Off = 0,
    Easiest = 1,
    Easy = 2,
    #[default]
    Normal = 3,
    Hard = 4,
    Hardest = 5,
}

/// How a difficulty reacts: strength of raises and of cutbacks, and the
/// multiplier's limits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reaction {
    pub up: f32,
    pub down: f32,
    pub min: f32,
    pub max: f32,
}

impl Difficulty {
    pub const ALL: [Difficulty; 6] = [
        Difficulty::Off,
        Difficulty::Easiest,
        Difficulty::Easy,
        Difficulty::Normal,
        Difficulty::Hard,
        Difficulty::Hardest,
    ];

    pub fn from_name(name: &str) -> Option<Difficulty> {
        Self::ALL.iter().copied().find(|d| d.name() == name)
    }

    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Off => "off",
            Difficulty::Easiest => "easiest",
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
            Difficulty::Hardest => "hardest",
        }
    }

    /// Easiest cuts back hard and raises little; hardest the reverse.
    pub fn reaction(self) -> Reaction {
        let (up, down, min, max) = match self {
            Difficulty::Off => (0.0, 0.0, 1.0, 1.0),
            Difficulty::Easiest => (0.25, 4.0, 0.1, 1.5),
            Difficulty::Easy => (0.5, 2.0, 0.25, 2.5),
            Difficulty::Normal => (1.0, 1.0, 0.5, 4.0),
            Difficulty::Hard => (1.6, 0.5, 0.75, 6.0),
            Difficulty::Hardest => (2.5, 0.2, 0.9, 10.0),
        };
        Reaction { up, down, min, max }
    }
}

/// New multiplier after a wave scored `score` (see the module docs).
pub fn react(mult: f32, score: f32, r: Reaction) -> f32 {
    let m = if score < FAR {
        // Beaten far out: up to 1 + up at a score of 0 (Normal doubles).
        mult * (1.0 + r.up * (FAR - score) / FAR)
    } else if score > CLOSE {
        // Got close: Normal cuts to 1/1.4 at a score of 1.
        mult / (1.0 + r.down * (score - CLOSE) * 2.0)
    } else {
        mult
    };
    m.clamp(r.min, r.max)
}

#[derive(Clone, Debug)]
struct WaveRecord {
    id: u32,
    /// Which of its node's waves it is, from 1 (see [`Sentry::open`]).
    round: u32,
    /// Distance from the Core it launched at.
    spawn_dist: f32,
    launched_tick: u64,
    /// Ticks after launch at which it counts as over.
    timeout: u64,
    count: u32,
    gone: u32,
    progress: f32,
}

#[derive(Clone, Debug)]
pub struct Sentry {
    pub difficulty: Difficulty,
    /// Multiplier on wave sizes.
    pub mult: f32,
    /// Score of the last wave that ended, and how many have ended.
    pub last_score: Option<f32>,
    pub scored: u32,
    /// Rounds of the waves scored and not yet taken by [`Sentry::take_round`].
    scored_rounds: Vec<u32>,
    records: Vec<WaveRecord>,
    next_id: u32,
}

impl Default for Sentry {
    fn default() -> Self {
        Sentry {
            difficulty: Difficulty::Normal,
            mult: 1.0,
            last_score: None,
            scored: 0,
            scored_rounds: Vec::new(),
            records: Vec::new(),
            next_id: 0,
        }
    }
}

impl Sentry {
    /// Starts tracking a wave launched `spawn_dist` from the Core; its
    /// units carry the returned id. `round` is its number at its node, from
    /// 1: the nests' first waves are round 1, their second round 2.
    pub fn open(&mut self, spawn_dist: f32, tick: u64, round: u32) -> u32 {
        self.next_id += 1;
        self.records.push(WaveRecord {
            id: self.next_id,
            round,
            spawn_dist: spawn_dist.max(1.0),
            launched_tick: tick,
            timeout: (WAVE_TIMEOUT_S * TICK_HZ as f32) as u64,
            count: 0,
            gone: 0,
            progress: 0.0,
        });
        self.next_id
    }

    /// Gives a wave `ticks` more before it counts as over.
    pub fn extend(&mut self, wave: u32, ticks: u64) {
        if let Some(r) = self.records.iter_mut().find(|r| r.id == wave) {
            r.timeout += ticks;
        }
    }

    pub fn add_units(&mut self, wave: u32, n: u32) {
        if let Some(r) = self.records.iter_mut().find(|r| r.id == wave) {
            r.count += n;
        }
    }

    /// A unit of `wave` died or left (burrowed) having come within
    /// `nearest` meters of the Core.
    pub fn unit_gone(&mut self, wave: u32, nearest: f32) {
        if let Some(r) = self.records.iter_mut().find(|r| r.id == wave) {
            r.gone += 1;
            r.progress += (1.0 - nearest / r.spawn_dist).clamp(0.0, 1.0);
        }
    }

    /// Whether a wave of `round` or an earlier one is still being fought.
    pub fn fighting(&self, round: u32) -> bool {
        self.records.iter().any(|r| r.round <= round)
    }

    /// Whether any wave of `round` was scored; forgets it.
    pub fn take_round(&mut self, round: u32) -> bool {
        let n = self.scored_rounds.len();
        self.scored_rounds.retain(|r| *r != round);
        self.scored_rounds.len() < n
    }

    /// Records a wave of `round` as scored.
    pub(crate) fn score_round(&mut self, round: u32) {
        self.scored += 1;
        self.scored_rounds.push(round);
    }

    pub fn set_difficulty(&mut self, d: Difficulty) {
        self.difficulty = d;
        let r = d.reaction();
        self.mult = self.mult.clamp(r.min, r.max);
    }
}

impl World {
    /// Tracks how close wave units get; scores waves that are over.
    /// Serial, once per tick, before deaths are removed.
    pub(crate) fn sentry_step(&mut self) {
        let core = self.core_pos;
        let u = &mut self.units;
        for i in 0..u.len() {
            if u.wave[i] != 0 {
                let d = u.pos[i].dist(core);
                if d < u.nearest[i] {
                    u.nearest[i] = d;
                }
            }
        }
        let tick = self.tick;
        let mut over = Vec::new();
        for (k, r) in self.sentry.records.iter().enumerate() {
            if r.gone >= r.count || tick.saturating_sub(r.launched_tick) >= r.timeout {
                over.push(k);
            }
        }
        for &k in over.iter().rev() {
            let r = self.sentry.records.remove(k);
            let mut progress = r.progress;
            let mut count = r.gone;
            // Units still alive at the timeout count where they got to.
            let u = &self.units;
            for i in 0..u.len() {
                if u.wave[i] == r.id && u.team[i] == Team::Hive {
                    progress += (1.0 - u.nearest[i] / r.spawn_dist).clamp(0.0, 1.0);
                    count += 1;
                }
            }
            if count == 0 {
                continue;
            }
            let score = progress / count as f32;
            let s = &mut self.sentry;
            s.mult = react(s.mult, score, s.difficulty.reaction());
            s.last_score = Some(score);
            s.score_round(r.round);
            self.wave_scored(r.launched_tick, score);
        }
        self.spawner.sentry_mult = self.sentry.mult;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn far_raises_close_cuts_and_difficulty_sets_how_much() {
        let n = Difficulty::Normal.reaction();
        assert!((react(1.0, 0.0, n) - 2.0).abs() < 1e-6);
        assert_eq!(react(1.0, 0.65, n), 1.0);
        assert!((react(1.0, 1.0, n) - 1.0 / 1.4).abs() < 1e-6);
        // Easiest cuts far harder than it raises; hardest the reverse.
        let e = Difficulty::Easiest.reaction();
        let h = Difficulty::Hardest.reaction();
        assert!(react(1.0, 1.0, e) < 0.4);
        assert!(react(1.0, 0.0, e) < 1.3);
        assert!(react(1.0, 0.0, h) > 3.0);
        assert!(react(1.0, 1.0, h) > 0.9);
        // Limits.
        assert_eq!(react(9.0, 0.0, n), n.max);
        assert_eq!(react(1.0, 0.0, Difficulty::Off.reaction()), 1.0);
    }

    #[test]
    fn waves_beaten_far_out_grow_and_waves_that_reach_the_core_shrink() {
        use crate::command::Command;
        use crate::kinds::UnitKind;
        use crate::math::V2;
        use crate::tick::step;
        let mut w = World::flat(4);
        w.place_built(crate::structures::StructKind::Core, V2::ZERO, V2::ZERO, 0.0)
            .unwrap();
        w.update_fields();
        // A wave killed where it spawned.
        let id = w.sentry.open(100.0, w.tick, 1);
        w.spawn_group_tagged(UnitKind::Drone, V2::new(100.0, 0.0), 10, 3.0, id);
        for i in 0..w.units.len() {
            w.units.hp[i] = 0.0;
        }
        // Deaths land after the sentry looks; it scores the wave next tick.
        step(&mut w);
        step(&mut w);
        assert!(w.sentry.last_score.unwrap() < 0.1);
        assert!(w.sentry.mult > 1.8);
        // A wave that reaches the Core: no guns, so it lives to time out
        // next to it.
        let before = w.sentry.mult;
        let id = w.sentry.open(60.0, w.tick, 2);
        w.spawn_group_tagged(UnitKind::Drone, V2::new(60.0, 0.0), 10, 3.0, id);
        w.apply(&Command::SetSpawning(false));
        for _ in 0..(WAVE_TIMEOUT_S as usize + 1) * TICK_HZ as usize {
            step(&mut w);
        }
        assert!(
            w.sentry.last_score.unwrap() > CLOSE,
            "{:?}",
            w.sentry.last_score
        );
        assert!(w.sentry.mult < before);
        assert_eq!(w.spawner.sentry_mult, w.sentry.mult);
    }
}
