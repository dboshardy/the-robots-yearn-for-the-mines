//! Small 2D vector type and a deterministic random number generator.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

/// 2D vector on the ground plane. `y` maps to Godot's `z` axis.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f32,
    pub y: f32,
}

impl V2 {
    pub const ZERO: V2 = V2 { x: 0.0, y: 0.0 };

    #[inline]
    pub const fn new(x: f32, y: f32) -> V2 {
        V2 { x, y }
    }
    #[inline]
    pub fn from_angle(a: f32) -> V2 {
        V2::new(a.cos(), a.sin())
    }
    #[inline]
    pub fn dot(self, o: V2) -> f32 {
        self.x * o.x + self.y * o.y
    }
    #[inline]
    pub fn cross(self, o: V2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    #[inline]
    pub fn len2(self) -> f32 {
        self.dot(self)
    }
    #[inline]
    pub fn len(self) -> f32 {
        self.len2().sqrt()
    }
    #[inline]
    pub fn dist2(self, o: V2) -> f32 {
        (self - o).len2()
    }
    #[inline]
    pub fn dist(self, o: V2) -> f32 {
        (self - o).len()
    }
    #[inline]
    pub fn norm(self) -> V2 {
        let l = self.len();
        if l > 1e-6 {
            self * (1.0 / l)
        } else {
            V2::ZERO
        }
    }
    #[inline]
    pub fn perp(self) -> V2 {
        V2::new(-self.y, self.x)
    }
    #[inline]
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }
    #[inline]
    pub fn lerp(self, o: V2, t: f32) -> V2 {
        self + (o - self) * t
    }
    /// Clamp the length to at most `max`.
    #[inline]
    pub fn clamp_len(self, max: f32) -> V2 {
        let l2 = self.len2();
        if l2 > max * max {
            self * (max / l2.sqrt())
        } else {
            self
        }
    }
}

impl Add for V2 {
    type Output = V2;
    #[inline]
    fn add(self, o: V2) -> V2 {
        V2::new(self.x + o.x, self.y + o.y)
    }
}
impl Sub for V2 {
    type Output = V2;
    #[inline]
    fn sub(self, o: V2) -> V2 {
        V2::new(self.x - o.x, self.y - o.y)
    }
}
impl Mul<f32> for V2 {
    type Output = V2;
    #[inline]
    fn mul(self, s: f32) -> V2 {
        V2::new(self.x * s, self.y * s)
    }
}
impl Neg for V2 {
    type Output = V2;
    #[inline]
    fn neg(self) -> V2 {
        V2::new(-self.x, -self.y)
    }
}
impl AddAssign for V2 {
    #[inline]
    fn add_assign(&mut self, o: V2) {
        self.x += o.x;
        self.y += o.y;
    }
}
impl SubAssign for V2 {
    #[inline]
    fn sub_assign(&mut self, o: V2) {
        self.x -= o.x;
        self.y -= o.y;
    }
}

/// Shortest signed difference between two angles, in (-PI, PI].
pub fn angle_diff(a: f32, b: f32) -> f32 {
    let mut d = (a - b) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d <= -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    d
}

/// Turn `from` toward `to` by at most `max_step` radians.
pub fn turn_toward(from: f32, to: f32, max_step: f32) -> f32 {
    let d = angle_diff(to, from);
    if d.abs() <= max_step {
        to
    } else {
        from + max_step * d.signum()
    }
}

/// Distance from point `p` to segment `a`-`b`, and the segment parameter in [0, 1].
pub fn point_segment(p: V2, a: V2, b: V2) -> (f32, f32) {
    let ab = b - a;
    let l2 = ab.len2();
    let t = if l2 > 1e-9 {
        ((p - a).dot(ab) / l2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    ((a + ab * t).dist(p), t)
}

/// SplitMix64 finalizer. Used to derive per-unit random numbers from
/// (seed, tick, unit) so results do not depend on thread scheduling.
#[inline]
pub fn mix64(mut z: u64) -> u64 {
    z = z.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Uniform float in [0, 1) from a hash of three keys.
#[inline]
pub fn hash_unit(seed: u64, tick: u64, key: u64) -> f32 {
    let h = mix64(seed ^ mix64(tick ^ mix64(key)));
    (h >> 40) as f32 * (1.0 / 16_777_216.0)
}

/// Deterministic PCG32 generator for serial code (spawning, setup).
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

impl Rng {
    pub fn new(seed: u64) -> Rng {
        let mut r = Rng {
            state: seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407),
        };
        r.next_u32();
        r
    }
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let xorshifted = (((old >> 18) ^ old) >> 27) as u32;
        let rot = (old >> 59) as u32;
        xorshifted.rotate_right(rot)
    }
    /// Uniform in [0, 1).
    pub fn f(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16_777_216.0)
    }
    /// Uniform in [lo, hi).
    pub fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.f()
    }
    /// Uniform integer in [0, n).
    pub fn below(&mut self, n: u32) -> u32 {
        if n == 0 {
            0
        } else {
            self.next_u32() % n
        }
    }
    /// Point uniformly inside a disc.
    pub fn in_disc(&mut self, r: f32) -> V2 {
        let a = self.range(0.0, std::f32::consts::TAU);
        let d = r * self.f().sqrt();
        V2::from_angle(a) * d
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angle_diff_wraps() {
        let d = angle_diff(0.1, std::f32::consts::TAU - 0.1);
        assert!((d - 0.2).abs() < 1e-5);
    }

    #[test]
    fn point_segment_distance() {
        let (d, t) = point_segment(V2::new(1.0, 1.0), V2::ZERO, V2::new(2.0, 0.0));
        assert!((d - 1.0).abs() < 1e-6);
        assert!((t - 0.5).abs() < 1e-6);
    }

    #[test]
    fn rng_is_deterministic() {
        let mut a = Rng::new(7);
        let mut b = Rng::new(7);
        for _ in 0..100 {
            assert_eq!(a.next_u32(), b.next_u32());
        }
        let x = a.f();
        assert!((0.0..1.0).contains(&x));
    }
}
