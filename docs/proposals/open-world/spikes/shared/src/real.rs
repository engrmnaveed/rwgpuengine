//! Numbers a simulation off the grid could be made of, behind one trait, so one
//! piece of physics code runs on each and the spikes compare them.
//!
//! - [`Fx`]: fixed point, 16 bits after the point in an `i32` (1/65536 m, about
//!   15 µm; ±32,767 m). Products go through `i64`. Integers only.
//! - `f32` and `f64`, restricted to what IEEE 754 defines exactly: `+ - * /` and
//!   `sqrt`. Sine and cosine are the engine's owned ones.
use rwgpuengine_core::math::sin_cos_deg64;
use std::ops::{Add, Div, Mul, Neg, Sub};
use std::sync::OnceLock;

pub trait Real:
    Copy + PartialOrd + Add<Output = Self> + Sub<Output = Self> + Mul<Output = Self> + Div<Output = Self> + Neg<Output = Self>
{
    const NAME: &'static str;
    /// `n / 1000`, rounded to the nearest value of the type.
    fn milli(n: i32) -> Self;
    fn sqrt(self) -> Self;
    /// Sine and cosine of an angle given in turns (1 is a full circle).
    fn sin_cos_turns(self) -> (Self, Self);
    /// The value's bits, for a state hash.
    fn bits(self) -> u64;
    fn to_f64(self) -> f64;
    fn zero() -> Self {
        Self::milli(0)
    }
    fn one() -> Self {
        Self::milli(1000)
    }
    fn int(n: i32) -> Self {
        Self::milli(n * 1000)
    }
    fn abs(self) -> Self {
        if self < Self::zero() { -self } else { self }
    }
    fn min(self, o: Self) -> Self {
        if o < self { o } else { self }
    }
    fn max(self, o: Self) -> Self {
        if o > self { o } else { self }
    }
    fn clamp(self, lo: Self, hi: Self) -> Self {
        self.max(lo).min(hi)
    }
    /// The whole number at or below the value (for cells).
    fn floor_i32(self) -> i32;
}

/// Fixed point, Q16.16.
// No `Ord`: its `min`, `max` and `clamp` would hide the trait's.
#[derive(Clone, Copy, PartialEq, PartialOrd, Default, Debug)]
pub struct Fx(pub i32);

impl Fx {
    pub const FRAC: u32 = 16;
    pub const ONE: Fx = Fx(1 << 16);
    /// The decimal text an agent wrote, to the nearest 1/65536, with no float in between.
    /// Accepts `-12.5`, `40`, `0.0625`; `None` for anything else or out of range.
    pub fn parse(text: &str) -> Option<Fx> {
        let (neg, t) = match text.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, text),
        };
        let (whole, frac) = t.split_once('.').unwrap_or((t, ""));
        if whole.is_empty() || !whole.bytes().all(|b| b.is_ascii_digit()) || !frac.bytes().all(|b| b.is_ascii_digit()) || frac.len() > 9 {
            return None;
        }
        let w: i64 = whole.parse().ok()?;
        let mut num: i64 = 0;
        let mut den: i64 = 1;
        for b in frac.bytes() {
            num = num * 10 + (b - b'0') as i64;
            den *= 10;
        }
        // round(num / den * 65536), half up.
        let f = (num * 65536 * 2 + den) / (2 * den);
        let v = w.checked_mul(65536)?.checked_add(f)?;
        let v = if neg { -v } else { v };
        i32::try_from(v).ok().map(Fx)
    }
    /// The shortest decimal text that parses back to the same value.
    pub fn print(self) -> String {
        let neg = self.0 < 0;
        let a = (self.0 as i64).abs();
        let (w, f) = (a >> 16, a & 0xffff);
        let sign = if neg { "-" } else { "" };
        for digits in 0..=6u32 {
            let den = 10i64.pow(digits);
            let num = (f * den * 2 + 65536) / (2 * 65536);
            let (w2, num2) = if num >= den { (w + 1, 0) } else { (w, num) };
            let text = if digits == 0 { format!("{sign}{w2}") } else { format!("{sign}{w2}.{num2:0width$}", width = digits as usize) };
            if Fx::parse(&text) == Some(self) {
                return text;
            }
        }
        format!("{sign}{w}.{:06}", f * 1_000_000 / 65536)
    }
}

/// A sine table for fixed point: 4,096 steps a turn, values in Q16.16, filled once from the
/// engine's owned sine (exact operations, so the table is the same on every machine).
fn fx_sines() -> &'static [i32; 4097] {
    static T: OnceLock<Box<[i32; 4097]>> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = Box::new([0i32; 4097]);
        for (i, v) in t.iter_mut().enumerate() {
            let (s, _) = sin_cos_deg64(i as f64 * 360.0 / 4096.0);
            *v = (s * 65536.0 + 0.5).floor() as i32;
        }
        t
    })
}

fn fx_sin_units(u: i32) -> i32 {
    // u: 65536 units a turn. The top 12 bits pick the table step, the low 4 the place between two.
    let u = u & 0xffff;
    let (i, f) = ((u >> 4) as usize, u & 15);
    let t = fx_sines();
    t[i] + (((t[i + 1] - t[i]) * f) >> 4)
}

impl Add for Fx {
    type Output = Fx;
    fn add(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_add(o.0))
    }
}
impl Sub for Fx {
    type Output = Fx;
    fn sub(self, o: Fx) -> Fx {
        Fx(self.0.wrapping_sub(o.0))
    }
}
impl Neg for Fx {
    type Output = Fx;
    fn neg(self) -> Fx {
        Fx(self.0.wrapping_neg())
    }
}
impl Mul for Fx {
    type Output = Fx;
    fn mul(self, o: Fx) -> Fx {
        Fx(((self.0 as i64 * o.0 as i64) >> 16) as i32)
    }
}
impl Div for Fx {
    type Output = Fx;
    fn div(self, o: Fx) -> Fx {
        if o.0 == 0 {
            return Fx(0);
        }
        Fx((((self.0 as i64) << 16) / o.0 as i64) as i32)
    }
}

/// The whole square root of a non-negative `i64`.
pub fn isqrt(v: i64) -> i64 {
    if v <= 0 {
        return 0;
    }
    let mut x = v as u64;
    let mut r = 0u64;
    let mut bit = 1u64 << 62;
    while bit > x {
        bit >>= 2;
    }
    while bit != 0 {
        if x >= r + bit {
            x -= r + bit;
            r = (r >> 1) + bit;
        } else {
            r >>= 1;
        }
        bit >>= 2;
    }
    r as i64
}

impl Real for Fx {
    const NAME: &'static str = "fixed Q16.16";
    fn milli(n: i32) -> Fx {
        Fx(((n as i64 * 65536 * 2 + 1000).div_euclid(2000)) as i32)
    }
    fn sqrt(self) -> Fx {
        Fx(isqrt((self.0 as i64) << 16) as i32)
    }
    fn sin_cos_turns(self) -> (Fx, Fx) {
        (Fx(fx_sin_units(self.0)), Fx(fx_sin_units(self.0.wrapping_add(16384))))
    }
    fn bits(self) -> u64 {
        self.0 as u32 as u64
    }
    fn to_f64(self) -> f64 {
        self.0 as f64 / 65536.0
    }
    fn floor_i32(self) -> i32 {
        self.0 >> 16
    }
}

impl Real for f32 {
    const NAME: &'static str = "f32, exact operations";
    fn milli(n: i32) -> f32 {
        n as f32 / 1000.0
    }
    fn sqrt(self) -> f32 {
        f32::sqrt(self)
    }
    fn sin_cos_turns(self) -> (f32, f32) {
        let (s, c) = sin_cos_deg64(self as f64 * 360.0);
        (s as f32, c as f32)
    }
    fn bits(self) -> u64 {
        // One bit pattern for each value: no negative zero, one NaN.
        let v = if self.is_nan() { f32::NAN } else { self + 0.0 };
        v.to_bits() as u64
    }
    fn to_f64(self) -> f64 {
        self as f64
    }
    fn floor_i32(self) -> i32 {
        self.floor() as i32
    }
}

impl Real for f64 {
    const NAME: &'static str = "f64, exact operations";
    fn milli(n: i32) -> f64 {
        n as f64 / 1000.0
    }
    fn sqrt(self) -> f64 {
        f64::sqrt(self)
    }
    fn sin_cos_turns(self) -> (f64, f64) {
        sin_cos_deg64(self * 360.0)
    }
    fn bits(self) -> u64 {
        let v = if self.is_nan() { f64::NAN } else { self + 0.0 };
        v.to_bits()
    }
    fn to_f64(self) -> f64 {
        self
    }
    fn floor_i32(self) -> i32 {
        self.floor() as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_point_text_round_trips() {
        for t in ["0", "1", "-1", "12.5", "40.25", "0.1", "-0.001", "1234.5678", "32767.9999"] {
            let v = Fx::parse(t).unwrap();
            assert_eq!(Fx::parse(&v.print()), Some(v), "{t} -> {}", v.print());
        }
        assert_eq!(Fx::parse("12.5").unwrap().print(), "12.5");
        assert_eq!(Fx::parse("0.1").unwrap().print(), "0.1");
        assert_eq!(Fx::parse("40000"), None);
        assert_eq!(Fx::parse("1e3"), None);
    }

    #[test]
    fn fixed_point_math() {
        assert_eq!(Fx::int(3) * Fx::int(4), Fx::int(12));
        assert_eq!(Fx::int(1) / Fx::int(4), Fx::milli(250));
        assert_eq!(Fx::int(49).sqrt(), Fx::int(7));
        assert_eq!(Fx::milli(250).sin_cos_turns(), (Fx::ONE, Fx(0)));
        assert_eq!(Fx::milli(-1500).floor_i32(), -2);
    }
}
