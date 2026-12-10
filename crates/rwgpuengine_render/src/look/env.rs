//! The light of an hour of the day (ADR 0037): the open-world study's day,
//! dusk and dark night (its level 2), blended by how high the sun is, with
//! an exposure for each.

use std::f64::consts::FRAC_1_SQRT_2;

use rwgpuengine_core::math::sin_cos_deg64;

/// Everything about the hour that lights a pixel. The CPU works it out once
/// a frame; the GPU is given it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Env {
    /// Toward the sun (or the moon), of unit length.
    pub sun_dir: [f32; 3],
    /// The sun's light, linear.
    pub sun: [f32; 3],
    /// The light from the sky above and the ground below, on a surface.
    pub sky: [f32; 3],
    pub ground: [f32; 3],
    /// The sky's color at the horizon and overhead.
    pub horizon: [f32; 3],
    pub zenith: [f32; 3],
    /// The distance in metres at which a thing has lost three quarters of
    /// its color is `1 / fog`.
    pub fog: f32,
    /// 0 by day, 1 at night: how much lamps and lit windows shine.
    pub night: f32,
    /// How much the light is scaled before the curve to the display.
    pub exposure: f32,
    /// How strong a lamp is, and how brightly a lit window shines.
    pub lamp_gain: f32,
    pub window_glow: f32,
}

/// The study's three times of day at its level 2 (`Env::day2`, `dusk2` and
/// `night2`, piece E9), without their directions: the sun's comes from the
/// hour.
const DAY: Env = Env {
    sun_dir: [0.0, 0.0, 1.0],
    sun: [2.6, 2.4, 2.1],
    sky: [0.34, 0.44, 0.64],
    ground: [0.20, 0.18, 0.15],
    horizon: [0.70, 0.78, 0.88],
    zenith: [0.13, 0.30, 0.68],
    fog: 1.0 / 1500.0,
    night: 0.0,
    exposure: 1.25,
    lamp_gain: 1.0,
    window_glow: 2.0,
};
const DUSK: Env = Env {
    sun_dir: [0.0, 0.0, 1.0],
    sun: [2.6, 1.25, 0.55],
    sky: [0.30, 0.30, 0.48],
    ground: [0.10, 0.08, 0.08],
    horizon: [0.95, 0.52, 0.30],
    zenith: [0.10, 0.14, 0.38],
    fog: 1.0 / 1400.0,
    night: 0.55,
    exposure: 1.6,
    lamp_gain: 14.0,
    window_glow: 0.7,
};
const NIGHT: Env = Env {
    sun_dir: [0.0, 0.0, 1.0],
    sun: [0.022, 0.028, 0.050],
    sky: [0.0080, 0.0100, 0.0170],
    ground: [0.0050, 0.0045, 0.0045],
    horizon: [0.020, 0.017, 0.022],
    zenith: [0.0015, 0.0025, 0.0070],
    fog: 1.0 / 900.0,
    night: 1.0,
    exposure: 2.4,
    lamp_gain: 14.0,
    window_glow: 0.7,
};

/// Toward the moon, which lights the night from where the study put it.
const MOON: [f64; 3] = [0.35, -0.55, 0.76];

/// Where the sun rises (on the ground, toward +x and −y) and where it stands
/// at noon (toward the viewer of a scene's starting view, +x and +y): the
/// faces a camera sees first are lit in the afternoon.
const EAST: [f64; 2] = [FRAC_1_SQRT_2, -FRAC_1_SQRT_2];
const SOUTH: [f64; 2] = [FRAC_1_SQRT_2, FRAC_1_SQRT_2];

fn unit(v: [f64; 3]) -> [f64; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    [v[0] / l, v[1] / l, v[2] / l]
}

fn mix(a: &Env, b: &Env, t: f32) -> Env {
    let m3 = |x: [f32; 3], y: [f32; 3]| std::array::from_fn(|k| x[k] + (y[k] - x[k]) * t);
    Env {
        sun_dir: a.sun_dir,
        sun: m3(a.sun, b.sun),
        sky: m3(a.sky, b.sky),
        ground: m3(a.ground, b.ground),
        horizon: m3(a.horizon, b.horizon),
        zenith: m3(a.zenith, b.zenith),
        fog: a.fog + (b.fog - a.fog) * t,
        night: a.night + (b.night - a.night) * t,
        exposure: a.exposure + (b.exposure - a.exposure) * t,
        lamp_gain: a.lamp_gain + (b.lamp_gain - a.lamp_gain) * t,
        window_glow: a.window_glow + (b.window_glow - a.window_glow) * t,
    }
}

impl Env {
    /// The light at `hour` (0 to 24) with the default schedule (sunrise at 6,
    /// sunset at 18).
    pub fn at(hour: f32) -> Env {
        Self::at_schedule(hour, 6.0, 18.0)
    }

    /// The light at `hour` (0 to 24) when the sun rises at `sunrise` and sets
    /// at `sunset` (`0 <= sunrise < sunset <= 24`). Identical bit-for-bit to
    /// [`Env::at`] when `(sunrise, sunset) == (6, 18)`.
    pub fn at_schedule(hour: f32, sunrise: f32, sunset: f32) -> Env {
        let a = if (sunrise - 6.0).abs() < 1e-6 && (sunset - 18.0).abs() < 1e-6 {
            (f64::from(hour) - 6.0) * 15.0
        } else {
            let sr = f64::from(sunrise).clamp(0.0, 23.99);
            let ss = f64::from(sunset).clamp(sr + 0.01, 24.0);
            let h = f64::from(hour).rem_euclid(24.0);
            let day = ss - sr;
            let night = 24.0 - day;
            if h >= sr && h <= ss {
                ((h - sr) / day) * 180.0
            } else {
                let since_ss = (h - ss).rem_euclid(24.0);
                180.0 + (since_ss / night) * 180.0
            }
        };
        let (sin, cos) = sin_cos_deg64(a);
        // Up, along the sky's arc; east to west on the ground.
        let high = sin * 0.85;
        let sun = unit([EAST[0] * cos + SOUTH[0] * sin * 0.55, EAST[1] * cos + SOUTH[1] * sin * 0.55, high]);
        let (env, toward) = if high >= 0.35 {
            (DAY, sun)
        } else if high >= 0.0 {
            (mix(&DUSK, &DAY, (high / 0.35) as f32), sun)
        } else if high >= -0.25 {
            // From the setting sun to the moon, through the horizon.
            let t = -high / 0.25;
            let moon = unit(MOON);
            let flat = unit([sun[0], sun[1], 0.0]);
            let dir = unit(std::array::from_fn(|k| flat[k] + (moon[k] - flat[k]) * t));
            (mix(&DUSK, &NIGHT, t as f32), dir)
        } else {
            (NIGHT, unit(MOON))
        };
        Env { sun_dir: toward.map(|v| v as f32), ..env }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noon_is_day_midnight_is_night_and_the_hours_between_blend() {
        let noon = Env::at(12.0);
        assert_eq!((noon.night, noon.sun), (0.0, DAY.sun));
        assert!(noon.sun_dir[2] > 0.8);
        let midnight = Env::at(0.0);
        assert_eq!((midnight.night, midnight.sun), (1.0, NIGHT.sun));
        let dusk = Env::at(18.0);
        assert!((dusk.night - DUSK.night).abs() < 1.0e-6, "{}", dusk.night);
        // Every hour gives a direction of unit length, and the light never jumps.
        let mut last = Env::at(0.0);
        for k in 1..=24 * 60 {
            let e = Env::at(k as f32 / 60.0);
            let l: f32 = e.sun_dir.iter().map(|v| v * v).sum();
            assert!((l - 1.0).abs() < 1.0e-5);
            assert!((e.night - last.night).abs() < 0.03, "minute {k}");
            assert!((0..3).all(|c| (e.sun[c] - last.sun[c]).abs() < 0.06), "minute {k}");
            last = e;
        }
    }

    #[test]
    fn custom_sunrise_and_sunset_move_horizon_and_stay_smooth() {
        // Default schedule matches Env::at bit-for-bit.
        for h in [0.0f32, 6.0, 12.0, 18.0, 20.5, 23.0] {
            assert_eq!(Env::at(h), Env::at_schedule(h, 6.0, 18.0));
        }
        // With sunset at 20:00, 18:00 is still daylight/late afternoon, 20:00 is horizon dusk, and 02:00 is full night.
        let at_18 = Env::at_schedule(18.0, 6.0, 20.0);
        let at_20 = Env::at_schedule(20.0, 6.0, 20.0);
        let at_02 = Env::at_schedule(2.0, 6.0, 20.0);
        assert_eq!(at_18.night, 0.0, "18:00 with 20:00 sunset should still be daylight");
        assert!((at_20.night - DUSK.night).abs() < 1e-6, "20:00 should be exact sunset dusk: {}", at_20.night);
        assert_eq!(at_02.night, 1.0, "02:00 should be dark night");
        // Smooth across all 24 hours.
        let mut last = Env::at_schedule(0.0, 6.0, 20.0);
        for k in 1..=24 * 60 {
            let e = Env::at_schedule(k as f32 / 60.0, 6.0, 20.0);
            assert!((e.night - last.night).abs() < 0.03, "minute {k}");
            last = e;
        }
    }
}
