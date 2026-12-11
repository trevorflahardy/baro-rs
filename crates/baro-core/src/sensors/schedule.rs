//! A fixed timeline of starts, one every interval.
//!
//! A read that starts late, or overruns its interval, does not move the
//! starts after it: they stay on the timeline set by the first start. Starts
//! that pass while a read overruns are dropped, never made up by reading
//! back to back.

use embassy_time::{Duration, Instant};

/// Starts at `first`, `first + interval`, `first + 2 * interval`, ...
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReadSchedule {
    interval: Duration,
    next: Instant,
}

impl ReadSchedule {
    /// A timeline whose first start is `first`.
    pub const fn starting_at(first: Instant, interval: Duration) -> Self {
        Self {
            interval,
            next: first,
        }
    }

    pub const fn interval(&self) -> Duration {
        self.interval
    }

    /// The start the schedule is waiting for.
    pub const fn next_start(&self) -> Instant {
        self.next
    }

    /// Move on from the start just used to the first one on the timeline
    /// that is not already past at `now`. Returns how many starts were
    /// dropped on the way.
    pub fn advance(&mut self, now: Instant) -> u32 {
        let following = self.next + self.interval;
        if following >= now {
            self.next = following;
            return 0;
        }
        let interval_ticks = self.interval.as_ticks().max(1);
        let behind_ticks = (now - following).as_ticks();
        let dropped = behind_ticks.div_ceil(interval_ticks);
        self.next = following + Duration::from_ticks(dropped * interval_ticks);
        u32::try_from(dropped).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(millis: u64) -> Instant {
        Instant::from_millis(millis)
    }

    fn every(millis: u64) -> ReadSchedule {
        ReadSchedule::starting_at(at(0), Duration::from_millis(millis))
    }

    #[test]
    fn starts_follow_one_another_by_the_interval() {
        let mut schedule = every(1_000);
        assert_eq!(schedule.next_start(), at(0));
        assert_eq!(schedule.advance(at(10)), 0);
        assert_eq!(schedule.next_start(), at(1_000));
        assert_eq!(schedule.advance(at(1_200)), 0);
        assert_eq!(schedule.next_start(), at(2_000));
    }

    #[test]
    fn a_late_read_does_not_shift_the_starts_after_it() {
        let mut schedule = every(1_000);
        // The read due at 0 ran from 400 to 900.
        assert_eq!(schedule.advance(at(900)), 0);
        assert_eq!(schedule.next_start(), at(1_000));
    }

    #[test]
    fn a_read_ending_on_the_next_start_keeps_it() {
        let mut schedule = every(1_000);
        assert_eq!(schedule.advance(at(1_000)), 0);
        assert_eq!(schedule.next_start(), at(1_000));
    }

    #[test]
    fn starts_passed_by_an_overrun_are_dropped_not_made_up() {
        let mut schedule = every(1_000);
        // The read due at 0 ended at 3 500: the starts at 1 000, 2 000 and
        // 3 000 are gone, and the timeline goes on at 4 000.
        assert_eq!(schedule.advance(at(3_500)), 3);
        assert_eq!(schedule.next_start(), at(4_000));
        assert_eq!(schedule.advance(at(4_010)), 0);
        assert_eq!(schedule.next_start(), at(5_000));
    }

    #[test]
    fn an_overrun_ending_on_a_start_keeps_that_start() {
        let mut schedule = every(1_000);
        assert_eq!(schedule.advance(at(3_000)), 2);
        assert_eq!(schedule.next_start(), at(3_000));
    }

    #[test]
    fn two_schedules_do_not_affect_each_other() {
        let mut fast = every(1_000);
        let mut slow = every(30_000);
        assert_eq!(slow.advance(at(5_200)), 0);
        for second in 1..=5 {
            assert_eq!(fast.advance(at(second * 1_000 - 990)), 0);
        }
        assert_eq!(fast.next_start(), at(5_000));
        assert_eq!(slow.next_start(), at(30_000));
    }
}
