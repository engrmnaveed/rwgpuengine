//! How far apart two pictures are, and two maps of owners.

/// Pixels grouped by their largest channel difference: 0, 1, 2, 3-4, 5-8, 9-16, 17-32, more.
pub const BUCKETS: [&str; 8] = ["0", "1", "2", "3-4", "5-8", "9-16", "17-32", "33+"];

#[derive(Clone, Debug, Default)]
pub struct Look {
    pub pixels: usize,
    pub buckets: [usize; 8],
    /// The mean difference of a channel, in levels of 255.
    pub mean: f64,
    pub max: u8,
    /// The difference that 99 % and 99.9 % of pixels stay at or under.
    pub p99: u8,
    pub p999: u8,
    /// Pixels more than 8 levels apart that are not beside an edge (a change in the map of faces given).
    pub far_inside: usize,
}

fn bucket(d: u8) -> usize {
    match d {
        0 => 0,
        1 => 1,
        2 => 2,
        3..=4 => 3,
        5..=8 => 4,
        9..=16 => 5,
        17..=32 => 6,
        _ => 7,
    }
}

/// Whether a pixel or one of its eight neighbours has another owner.
pub fn on_edge(owners: &[u32], w: usize, h: usize, x: usize, y: usize) -> bool {
    let me = owners[y * w + x];
    for dy in -1i64..=1 {
        for dx in -1i64..=1 {
            let (nx, ny) = (x as i64 + dx, y as i64 + dy);
            if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && owners[ny as usize * w + nx as usize] != me {
                return true;
            }
        }
    }
    false
}

/// Two RGBA pictures of the same size. `owners` (of the first) tells edges from insides.
pub fn look(a: &[u8], b: &[u8], w: usize, h: usize, owners: Option<&[u32]>) -> Look {
    let mut out = Look { pixels: w * h, ..Look::default() };
    let mut hist = [0usize; 256];
    let mut sum = 0u64;
    for i in 0..w * h {
        let mut d = 0u8;
        for c in 0..3 {
            let x = a[i * 4 + c].abs_diff(b[i * 4 + c]);
            sum += x as u64;
            d = d.max(x);
        }
        hist[d as usize] += 1;
        out.buckets[bucket(d)] += 1;
        out.max = out.max.max(d);
        if d > 8 && owners.is_some_and(|o| !on_edge(o, w, h, i % w, i / w)) {
            out.far_inside += 1;
        }
    }
    out.mean = sum as f64 / (w * h * 3) as f64;
    let at = |share: f64| {
        let want = (share * (w * h) as f64).ceil() as usize;
        let mut seen = 0;
        for (d, n) in hist.iter().enumerate() {
            seen += n;
            if seen >= want {
                return d as u8;
            }
        }
        255
    };
    out.p99 = at(0.99);
    out.p999 = at(0.999);
    out
}

impl Look {
    pub fn row(&self) -> String {
        let share = |n: usize| format!("{:.2} %", n as f64 * 100.0 / self.pixels as f64);
        format!(
            "same {} | 1: {} | 2: {} | 3-4: {} | 5-8: {} | 9-16: {} | 17-32: {} | 33+: {} | mean {:.3} | 99 %: {} | 99.9 %: {} | max {} | over 8 away from an edge: {}",
            share(self.buckets[0]), self.buckets[1], self.buckets[2], self.buckets[3], self.buckets[4], self.buckets[5], self.buckets[6], self.buckets[7], self.mean, self.p99, self.p999, self.max, self.far_inside
        )
    }
}

/// Two maps of owners: how many pixels differ, and how many of those are not on an edge of the first.
pub fn structure(a: &[u32], b: &[u32], w: usize, h: usize) -> (usize, usize) {
    let (mut apart, mut inside) = (0, 0);
    for i in 0..w * h {
        if a[i] != b[i] {
            apart += 1;
            if !on_edge(a, w, h, i % w, i / w) {
                inside += 1;
            }
        }
    }
    (apart, inside)
}

/// The pixels where two maps of owners differ away from an edge of the first: (x, y, first, second).
pub fn off_edge(a: &[u32], b: &[u32], w: usize, h: usize) -> Vec<(usize, usize, u32, u32)> {
    (0..w * h).filter(|&i| a[i] != b[i] && !on_edge(a, w, h, i % w, i / w)).map(|i| (i % w, i / w, a[i], b[i])).collect()
}
