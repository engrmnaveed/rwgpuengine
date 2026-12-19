//! Timed trips occupy no lane. The clock counts traffic steps, so a new
//! departure before traffic advances this frame counts that step, and one
//! after it starts counting on the next frame.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use super::{Hasher64, TimedTrip};

#[derive(Clone, Debug)]
pub(super) struct TimedTrips {
    dt: f64,
    tick: u64,
    count: usize,
    // Arrival tick -> (departure tick, trip at departure) in submission order.
    due: BTreeMap<u64, Vec<(u64, TimedTrip)>>,
    // Keep the public slice API without rewriting every trip on every step.
    snapshot: OnceLock<Vec<TimedTrip>>,
}

impl TimedTrips {
    pub(super) fn new(dt: f64) -> Self {
        Self { dt, tick: 0, count: 0, due: BTreeMap::new(), snapshot: OnceLock::new() }
    }

    pub(super) fn len(&self) -> usize {
        self.count
    }

    pub(super) fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub(super) fn schedule(&mut self, trip: TimedTrip) {
        // Compare the boundary itself. A quotient rounded up just beyond an
        // integer must not add a whole extra step to an exact-tick arrival.
        let ticks = (trip.remaining_s / self.dt) as u64;
        let wait = if (ticks as f64) * self.dt < trip.remaining_s { ticks.saturating_add(1) } else { ticks };
        let end = self.tick.saturating_add(wait.max(1));
        self.due.entry(end).or_default().push((self.tick, trip));
        self.count += 1;
        self.snapshot.take();
    }

    pub(super) fn advance(&mut self, dt: f64, arrivals: &mut Vec<(u32, [i32; 2])>) -> usize {
        self.set_interval(dt);
        if self.is_empty() {
            return 0;
        }
        self.snapshot.take();
        self.tick += 1;
        let Some(bucket) = self.due.remove(&self.tick) else { return 0 };
        let n = bucket.len();
        self.count -= n;
        arrivals.extend(bucket.into_iter().map(|(_, t)| (t.who, t.dest_cell)));
        if self.is_empty() {
            self.tick = 0;
        }
        n
    }

    fn remaining(&self) -> impl Iterator<Item = (u64, TimedTrip)> {
        self.due.iter().flat_map(move |(&end, trips)| {
            trips.iter().map(move |&(start, mut t)| {
                t.remaining_s -= (self.tick - start) as f64 * self.dt;
                (end - self.tick, t)
            })
        })
    }

    pub(super) fn snapshot(&self) -> &[TimedTrip] {
        self.snapshot.get_or_init(|| {
            let mut trips = Vec::with_capacity(self.count);
            trips.extend(self.remaining().map(|(_, t)| t));
            trips
        })
    }

    // The tick rate is fixed during normal play. When a caller changes it,
    // preserve the seconds left, then schedule at the new rate once.
    pub(super) fn set_interval(&mut self, dt: f64) {
        if self.dt != dt {
            let old = std::mem::replace(self, Self::new(dt));
            for (_, trip) in old.remaining() {
                self.schedule(trip);
            }
        }
    }

    pub(super) fn hash_into(&self, h: &mut Hasher64) {
        for (wait, t) in self.remaining() {
            h.u64(wait).u32(t.who).i64(i64::from(t.dest_cell[0])).i64(i64::from(t.dest_cell[1])).f64(t.remaining_s);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trip(who: u32, remaining_s: f64) -> TimedTrip {
        TimedTrip { who, dest_cell: [4, 2], remaining_s }
    }

    #[test]
    fn first_tick_covering_the_duration_wins_and_ties_are_fifo() {
        let dt = 0.25;
        let mut trips = TimedTrips::new(dt);
        trips.schedule(trip(1, 0.5));
        trips.schedule(trip(2, 0.5_f64.next_up()));
        trips.schedule(trip(3, 0.0));
        let mut arrivals = Vec::new();
        assert_eq!(trips.advance(dt, &mut arrivals), 1);
        assert_eq!(arrivals, [(3, [4, 2])]);
        assert_eq!(trips.snapshot()[0], trip(1, 0.25));
        trips.schedule(trip(4, dt));
        assert_eq!(trips.snapshot().len(), 3);
        assert_eq!(trips.advance(dt, &mut arrivals), 2);
        assert_eq!(&arrivals[1..], [(1, [4, 2]), (4, [4, 2])]);
        assert_eq!(trips.advance(dt, &mut arrivals), 1);
        assert_eq!(arrivals[3], (2, [4, 2]));
        assert!(trips.snapshot().is_empty());
    }

    #[test]
    fn snapshots_are_lazy_and_a_rate_change_preserves_seconds_left() {
        let mut trips = TimedTrips::new(0.5);
        let mut arrivals = Vec::new();
        trips.schedule(trip(1, 1.0));
        assert_eq!(trips.advance(0.5, &mut arrivals), 0);
        assert!(trips.snapshot.get().is_none());
        trips.set_interval(0.25);
        assert_eq!(trips.snapshot(), [trip(1, 0.5)]);
        assert_eq!(trips.advance(0.25, &mut arrivals), 0);
        assert_eq!(trips.snapshot(), [trip(1, 0.25)]);
        assert_eq!(trips.advance(0.25, &mut arrivals), 1);
        assert_eq!(arrivals, [(1, [4, 2])]);
    }
}
