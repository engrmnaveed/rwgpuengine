//! Owned math: the functions the engine needs beyond `+ - * /` and `sqrt`.
//!
//! The platform's sine and cosine give different last digits on different
//! machines, which would break the determinism contract (ADR 0005). These
//! are built from exact operations only, in a fixed order, so every platform
//! computes the same bits.

/// tan(22.5°): half of the 45° vertical field of view of the perspective camera.
pub const TAN_22_5: f64 = 0.414_213_562_373_095_05;
/// sin and cos of 30°, the perspective camera's height above the horizon.
pub const SIN_30: f64 = 0.5;
pub const COS_30: f64 = 0.866_025_403_784_438_6;
pub const SQRT_2: f64 = std::f64::consts::SQRT_2;

const RAD_PER_DEG: f64 = 0.017_453_292_519_943_295;

/// Sine and cosine of an angle in degrees.
///
/// Exact at every multiple of 90 (`sin_cos_deg(90.0)` is `(1.0, 0.0)`), so
/// quarter turns add no rounding. Elsewhere the error is far below one unit
/// in the last place of an `f32`.
pub fn sin_cos_deg(deg: f32) -> (f32, f32) {
    let (s, c) = sin_cos_deg64(deg as f64);
    (s as f32, c as f32)
}

/// [`sin_cos_deg`] in double precision.
#[inline(never)]
pub fn sin_cos_deg64(deg: f64) -> (f64, f64) {
    if !deg.is_finite() {
        return (0.0, 1.0);
    }
    // Bring the angle into 0..360, then into a quarter and what is left.
    let turns = deg / 360.0;
    let a = (turns - turns.floor()) * 360.0;
    let quarter = (a / 90.0).floor();
    let rest = a - quarter * 90.0;
    // The series are only used on 0..=45 degrees, where they converge fast.
    let (s, c) = if rest <= 45.0 {
        series(rest)
    } else {
        let (s, c) = series(90.0 - rest);
        (c, s)
    };
    // Adding 0.0 turns a negative zero into zero.
    let (s, c) = match quarter as i64 & 3 {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    };
    (s + 0.0, c + 0.0)
}

/// Taylor series for 0..=45 degrees, summed from the smallest term. The
/// first terms left out are below 1e-20.
fn series(deg: f64) -> (f64, f64) {
    // 1/3!, 1/5!, ... 1/19! and 1/2!, 1/4!, ... 1/18!, signs alternating.
    const SIN: [f64; 9] = [
        -1.0 / 6.0,
        1.0 / 120.0,
        -1.0 / 5_040.0,
        1.0 / 362_880.0,
        -1.0 / 39_916_800.0,
        1.0 / 6_227_020_800.0,
        -1.0 / 1_307_674_368_000.0,
        1.0 / 355_687_428_096_000.0,
        -1.0 / 121_645_100_408_832_000.0,
    ];
    const COS: [f64; 9] = [
        -1.0 / 2.0,
        1.0 / 24.0,
        -1.0 / 720.0,
        1.0 / 40_320.0,
        -1.0 / 3_628_800.0,
        1.0 / 479_001_600.0,
        -1.0 / 87_178_291_200.0,
        1.0 / 20_922_789_888_000.0,
        -1.0 / 6_402_373_705_728_000.0,
    ];
    let x = deg * RAD_PER_DEG;
    let x2 = x * x;
    let (mut s, mut c) = (0.0, 0.0);
    for i in (0..9).rev() {
        s = x2 * (SIN[i] + s);
        c = x2 * (COS[i] + c);
    }
    (x * (1.0 + s), 1.0 + c)
}

const DEG_PER_RAD: f64 = 57.295_779_513_082_32;

/// The angle of the point (x, y) seen from the origin, in degrees, from +x
/// toward +y: in -180..=180, as the platform's `atan2` would give it, but
/// the same bits on every machine (ADR 0005, ADR 0035). A heading toward a
/// point: `atan2_deg(to[1] - from[1], to[0] - from[0])`.
///
/// Exact along the axes and the diagonals (0, ±45, ±90, ±135, 180), so a
/// thing walking along a road or a diagonal turns by whole numbers.
/// Elsewhere the error is below 1e-13 degrees. `atan2_deg(0, 0)` is 0.
#[inline(never)]
pub fn atan2_deg(y: f64, x: f64) -> f64 {
    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) {
        return 0.0;
    }
    let (ax, ay) = (x.abs(), y.abs());
    // The angle in the first quadrant, 0..=90.
    let a = if ay == 0.0 {
        0.0
    } else if ax == 0.0 {
        90.0
    } else if ay == ax {
        45.0
    } else if ay < ax {
        atan_unit(ay / ax) * DEG_PER_RAD
    } else {
        90.0 - atan_unit(ax / ay) * DEG_PER_RAD
    };
    let a = if x < 0.0 { 180.0 - a } else { a };
    // Adding 0.0 turns a negative zero into zero.
    (if y < 0.0 { -a } else { a }) + 0.0
}

/// The arc tangent of `t` in 0..=1, in radians, from exact operations: past
/// tan(22.5°) it is 45° less the arc tangent of (1 - t) / (1 + t); then one
/// halving of the angle (u / (1 + sqrt(1 + u²))) leaves at most 0.2, where
/// the series, summed from its smallest term, needs 13 terms.
fn atan_unit(t: f64) -> f64 {
    const QUARTER_PI: f64 = std::f64::consts::FRAC_PI_4;
    let (base, u, sign) = if t > TAN_22_5 { (QUARTER_PI, (1.0 - t) / (1.0 + t), -1.0) } else { (0.0, t, 1.0) };
    let half = u / (1.0 + (1.0 + u * u).sqrt());
    let h2 = half * half;
    // 1 - h²/3 + h⁴/5 - ..., from the term of h²⁴.
    let mut sum = 0.0;
    for k in (1..13).rev() {
        let term = 1.0 / (2 * k + 1) as f64;
        sum = h2 * (if k % 2 == 1 { -term } else { term } + sum);
    }
    base + sign * 2.0 * half * (1.0 + sum)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_tangent_is_exact_on_the_axes_and_diagonals() {
        let cases = [
            ((0.0, 1.0), 0.0),
            ((1.0, 1.0), 45.0),
            ((1.0, 0.0), 90.0),
            ((1.0, -1.0), 135.0),
            ((0.0, -1.0), 180.0),
            ((-1.0, -1.0), -135.0),
            ((-1.0, 0.0), -90.0),
            ((-1.0, 1.0), -45.0),
            ((0.0, 0.0), 0.0),
            ((-0.0, 3.0), 0.0),
        ];
        for ((y, x), want) in cases {
            let want: f64 = want;
            let got = atan2_deg(y, x);
            assert_eq!(got.to_bits(), want.to_bits(), "atan2_deg({y}, {x}) = {got}");
        }
    }

    #[test]
    #[allow(clippy::disallowed_methods)] // the platform's, as the measure only
    fn arc_tangent_is_close_to_the_platforms() {
        let mut worst = 0.0f64;
        for i in -60..=60 {
            for j in -60..=60 {
                let (y, x) = (i as f64 * 0.37, j as f64 * 0.29);
                let want = y.atan2(x).to_degrees();
                let got = atan2_deg(y, x);
                if x == 0.0 && y == 0.0 {
                    continue;
                }
                let d = (got - want).abs().min(360.0 - (got - want).abs());
                worst = worst.max(d);
            }
        }
        assert!(worst < 1e-12, "worst error {worst} degrees");
        // And the same angle back: a heading turns into a direction and back.
        for d in [-179.5, -120.0, -33.3, 1.0, 22.5, 67.5, 89.9, 133.0, 179.0] {
            let (s, c) = sin_cos_deg64(d);
            assert!((atan2_deg(s, c) - d).abs() < 1e-11, "{d}");
        }
    }

    #[test]
    fn arc_tangent_bits_are_pinned() {
        // If these change, the state of a game that turns by them changes too.
        assert_eq!(atan2_deg(1.0, 2.0).to_bits(), ARC_1_2);
        assert_eq!(atan2_deg(-3.5, -7.25).to_bits(), ARC_M35_M725);
    }

    #[test]
    fn quarter_turns_are_exact() {
        assert_eq!(sin_cos_deg(0.0), (0.0, 1.0));
        assert_eq!(sin_cos_deg(90.0), (1.0, 0.0));
        assert_eq!(sin_cos_deg(180.0), (0.0, -1.0));
        assert_eq!(sin_cos_deg(270.0), (-1.0, 0.0));
        assert_eq!(sin_cos_deg(360.0), (0.0, 1.0));
        assert_eq!(sin_cos_deg(-90.0), (-1.0, 0.0));
        assert_eq!(sin_cos_deg(720.0 + 90.0), (1.0, 0.0));
        // No negative zeros: their bits differ from zero's.
        for d in [0.0, 90.0, 180.0, 270.0, -180.0] {
            let (s, c) = sin_cos_deg(d);
            assert!(s.to_bits() != (-0.0f32).to_bits() && c.to_bits() != (-0.0f32).to_bits(), "{d}");
        }
    }

    #[test]
    fn known_angles() {
        let close = |a: f64, b: f64| (a - b).abs() < 1e-14;
        let (s, c) = sin_cos_deg64(30.0);
        assert!(close(s, 0.5) && close(c, COS_30), "{s} {c}");
        let (s, c) = sin_cos_deg64(45.0);
        assert!(close(s, SQRT_2 / 2.0) && close(c, SQRT_2 / 2.0), "{s} {c}");
        let (s, c) = sin_cos_deg64(60.0);
        assert!(close(s, COS_30) && close(c, 0.5), "{s} {c}");
        let (s, c) = sin_cos_deg64(-135.0);
        assert!(close(s, -SQRT_2 / 2.0) && close(c, -SQRT_2 / 2.0), "{s} {c}");
        assert_eq!(sin_cos_deg(30.0).0, 0.5);
        assert!(close(sin_cos_deg64(22.5).0 / sin_cos_deg64(22.5).1, TAN_22_5));
    }

    #[test]
    fn stays_on_the_unit_circle() {
        let mut d = -400.0f64;
        while d < 400.0 {
            let (s, c) = sin_cos_deg64(d);
            assert!((s * s + c * c - 1.0).abs() < 1e-14, "{d}: {s} {c}");
            d += 0.37;
        }
    }

    #[test]
    fn the_bits_are_pinned() {
        // If these change, pictures and state on some platform changed too.
        let bits = |d: f32| {
            let (s, c) = sin_cos_deg(d);
            (s.to_bits(), c.to_bits())
        };
        assert_eq!(bits(17.0), (0x3e95_b1be, 0x3f74_d063));
        assert_eq!(bits(123.4), (0x3f55_b897, 0xbf0c_ec4f));
    }

    const ARC_1_2: u64 = 0x403a_90a7_31a6_1dc4;
    const ARC_M35_M725: u64 = 0xc063_4761_ab08_b1c9;
}
