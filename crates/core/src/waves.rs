//! Wave curves: the designer's plan for how much the Hive sends over time.
//!
//! A curve is a row of bars over a length of game time, like an equalizer:
//! bar `k` holds the supply of every wave launched in its slice of time.
//! When a curve's time runs out it repeats, holds its last bar, or hands
//! over to another curve. Each wave's supply is split at random into Hive
//! units, each kind costing its [`supply`] value, so the mix changes from
//! wave to wave.

use crate::kinds::{Race, UnitKind};
use crate::math::Rng;

/// What a curve does when its length has run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EndRule {
    /// Start again from the first bar.
    Repeat,
    /// Keep the last bar's supply.
    Hold,
    /// Continue with the curve at this index in the plan.
    Next(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct WaveCurve {
    pub name: String,
    /// Seconds of spawning the bars cover.
    pub length_s: f32,
    /// Supply per wave (all spawn nodes together) in each time slice.
    pub bars: Vec<f32>,
    pub end: EndRule,
    /// Supply added to every bar of each pass after this curve runs out
    /// (a repeat, or the curve it hands over to), on top of earlier ones.
    pub carry: f32,
}

impl WaveCurve {
    /// Supply of the bar at `t` seconds into the curve (`t` within its
    /// length).
    pub fn bar_at(&self, t: f32) -> f32 {
        if self.bars.is_empty() || self.length_s <= 0.0 {
            return 0.0;
        }
        let n = self.bars.len();
        let k = ((t / self.length_s) * n as f32)
            .floor()
            .clamp(0.0, (n - 1) as f32) as usize;
        self.bars[k]
    }
}

/// Supply cost of one unit of an enemy kind. The Tunneler's includes the
/// drones that surface with it.
pub fn supply(kind: UnitKind) -> u32 {
    match kind {
        UnitKind::Drone => 1,
        UnitKind::Breacher => 3,
        UnitKind::Warrior => 10,
        UnitKind::Tunneler => 8 + crate::hive::TUNNEL_GROUP,
        UnitKind::Strider => 25,
        UnitKind::Colossus => 80,
        _ => 0,
    }
}

/// Hive kinds a wave can be made of.
pub const HIVE_KINDS: [UnitKind; 4] = [
    UnitKind::Drone,
    UnitKind::Breacher,
    UnitKind::Warrior,
    UnitKind::Tunneler,
];

/// Ascendant kinds a wave can be made of, and their chances.
pub const ASCENDANT_KINDS: [UnitKind; 2] = [UnitKind::Strider, UnitKind::Colossus];
const ASCENDANT_WEIGHTS: [f32; 2] = [5.0, 1.0];

/// A chain of curves and where spawning is in it.
#[derive(Clone, Debug, PartialEq)]
pub struct WavePlan {
    pub curves: Vec<WaveCurve>,
    /// Relative chance of picking each of `HIVE_KINDS` while splitting a
    /// wave's supply (among the kinds that still fit).
    pub weights: [f32; 4],
}

/// Where a plan is at some time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanPos {
    pub curve: usize,
    /// Seconds into that curve.
    pub t: f32,
    /// The plan has held its last bar since this curve ended.
    pub holding: bool,
    /// Supply added to every bar: the carries of the passes before.
    pub base: f32,
}

impl WavePlan {
    pub const DEFAULT_WEIGHTS: [f32; 4] = [10.0, 2.0, 1.0, 1.0];

    /// The kinds a race's waves are made of, and their chances. The plan's
    /// own weights are for the Hive.
    pub fn roster(&self, race: Race) -> (&'static [UnitKind], &[f32]) {
        match race {
            Race::Ascendant => (&ASCENDANT_KINDS, &ASCENDANT_WEIGHTS),
            _ => (&HIVE_KINDS, &self.weights),
        }
    }

    /// Position after `secs` seconds of spawning, starting at the first
    /// curve.
    pub fn pos_at(&self, secs: f32) -> Option<PlanPos> {
        let mut curve = 0;
        let mut t = secs.max(0.0);
        let mut base = 0.0;
        // A chain can loop back on itself; it is walked a bounded number
        // of times per call, then the remainder is taken modulo the loop.
        for _ in 0..10_000 {
            let c = self.curves.get(curve)?;
            if c.length_s <= 0.0 || t < c.length_s {
                return Some(PlanPos {
                    curve,
                    t,
                    holding: false,
                    base,
                });
            }
            match c.end {
                EndRule::Repeat => {
                    let passes = (t / c.length_s).floor();
                    return Some(PlanPos {
                        curve,
                        t: t - passes * c.length_s,
                        holding: false,
                        base: base + passes * c.carry,
                    });
                }
                EndRule::Next(i) if i < self.curves.len() => {
                    t -= c.length_s;
                    base += c.carry;
                    curve = i;
                }
                EndRule::Hold | EndRule::Next(_) => {
                    return Some(PlanPos {
                        curve,
                        t: c.length_s,
                        holding: true,
                        base,
                    })
                }
            }
        }
        Some(PlanPos {
            curve,
            t: 0.0,
            holding: false,
            base,
        })
    }

    /// Supply per wave, all nodes together, after `secs` seconds of
    /// spawning.
    pub fn supply_at(&self, secs: f32) -> f32 {
        match self.pos_at(secs) {
            Some(p) => {
                let c = &self.curves[p.curve];
                p.base + c.bar_at(if p.holding { c.length_s } else { p.t })
            }
            None => 0.0,
        }
    }
}

/// Splits `budget` supply into units of `kinds`: picks a kind at random, weighted
/// by `weights`, among those whose supply still fits, until none fits.
/// Returns counts per kind, in `kinds` order.
pub fn split(budget: u32, kinds: &[UnitKind], weights: &[f32], rng: &mut Rng) -> Vec<u32> {
    let mut out = vec![0u32; kinds.len()];
    let mut left = budget;
    loop {
        let fits: Vec<usize> = (0..kinds.len())
            .filter(|&k| weights[k] > 0.0 && supply(kinds[k]) <= left)
            .collect();
        if fits.is_empty() {
            break;
        }
        let total: f32 = fits.iter().map(|&k| weights[k]).sum();
        let mut r = rng.f() * total;
        let mut pick = fits[fits.len() - 1];
        for &k in &fits {
            if r < weights[k] {
                pick = k;
                break;
            }
            r -= weights[k];
        }
        out[pick] += 1;
        left -= supply(kinds[pick]);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(name: &str, len: f32, bars: &[f32], end: EndRule) -> WaveCurve {
        WaveCurve {
            name: name.into(),
            length_s: len,
            bars: bars.to_vec(),
            end,
            carry: 0.0,
        }
    }

    #[test]
    fn bars_cover_equal_slices_of_the_length() {
        let c = curve("a", 100.0, &[1.0, 2.0, 3.0, 4.0], EndRule::Hold);
        assert_eq!(c.bar_at(0.0), 1.0);
        assert_eq!(c.bar_at(24.9), 1.0);
        assert_eq!(c.bar_at(25.0), 2.0);
        assert_eq!(c.bar_at(99.9), 4.0);
        assert_eq!(c.bar_at(100.0), 4.0);
    }

    #[test]
    fn end_rules_repeat_hold_and_hand_over() {
        let plan = |end| WavePlan {
            curves: vec![
                curve("a", 100.0, &[10.0, 20.0], end),
                curve("b", 50.0, &[99.0], EndRule::Repeat),
            ],
            weights: WavePlan::DEFAULT_WEIGHTS,
        };
        let r = plan(EndRule::Repeat);
        assert_eq!(r.supply_at(120.0), 10.0);
        assert_eq!(r.supply_at(160.0), 20.0);
        let h = plan(EndRule::Hold);
        assert_eq!(h.supply_at(1000.0), 20.0);
        assert!(h.pos_at(1000.0).unwrap().holding);
        let n = plan(EndRule::Next(1));
        assert_eq!(n.supply_at(90.0), 20.0);
        assert_eq!(n.supply_at(110.0), 99.0);
        assert_eq!(
            n.pos_at(260.0).unwrap(),
            PlanPos {
                curve: 1,
                t: 10.0,
                holding: false,
                base: 0.0
            }
        );
        // Two curves handing over to each other.
        let mut ping = plan(EndRule::Next(1));
        ping.curves[1].end = EndRule::Next(0);
        assert_eq!(ping.supply_at(150.0 * 3.0 + 10.0), 10.0);
        assert_eq!(ping.supply_at(150.0 * 3.0 + 110.0), 99.0);
    }

    #[test]
    fn each_pass_after_the_first_starts_from_the_carried_baseline() {
        let mut p = WavePlan {
            curves: vec![
                curve("a", 100.0, &[0.0, 20.0], EndRule::Repeat),
                curve("b", 50.0, &[5.0], EndRule::Hold),
            ],
            weights: WavePlan::DEFAULT_WEIGHTS,
        };
        p.curves[0].carry = 100.0;
        assert_eq!(p.supply_at(10.0), 0.0);
        assert_eq!(p.supply_at(110.0), 100.0);
        assert_eq!(p.supply_at(260.0), 220.0);
        // Handing over carries too; holding adds nothing more.
        p.curves[0].end = EndRule::Next(1);
        assert_eq!(p.supply_at(120.0), 105.0);
        assert_eq!(p.supply_at(5000.0), 105.0);
    }

    #[test]
    fn a_split_spends_the_budget_and_varies() {
        let mut rng = Rng::new(3);
        let mut mixes = std::collections::HashSet::new();
        for _ in 0..50 {
            let m = split(100, &HIVE_KINDS, &WavePlan::DEFAULT_WEIGHTS, &mut rng);
            let spent: u32 = (0..4).map(|k| m[k] * supply(HIVE_KINDS[k])).sum();
            // Drones cost 1, so the whole budget is always spent.
            assert_eq!(spent, 100);
            mixes.insert(m);
        }
        assert!(mixes.len() > 10, "only {} different mixes", mixes.len());
        // Kinds that do not fit are never picked; zero weight never.
        let m = split(5, &HIVE_KINDS, &[1.0, 1.0, 1.0, 1.0], &mut rng);
        assert_eq!((m[2], m[3]), (0, 0));
        let m = split(50, &HIVE_KINDS, &[1.0, 0.0, 0.0, 0.0], &mut rng);
        assert_eq!(m, [50, 0, 0, 0]);
    }
}
