use std::num::NonZeroU32;
use std::time::Duration;

const NANOS_PER_SECOND: u128 = 1_000_000_000;

/// Accumulates elapsed time for updates at a fixed simulation interval.
#[derive(Debug)]
pub struct FixedStep {
    interval: Duration,
    max_steps: NonZeroU32,
    remainder: Duration,
}

/// The updates due for a frame, including any time skipped to bound catch-up.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct StepBatch {
    pub steps: u32,
    pub discarded: Duration,
    pub remainder: Duration,
}

impl FixedStep {
    /// Returns `None` for a zero update interval.
    pub fn new(interval: Duration, max_steps: NonZeroU32) -> Option<Self> {
        if interval.is_zero() {
            return None;
        }
        Some(Self {
            interval,
            max_steps,
            remainder: Duration::ZERO,
        })
    }

    pub fn interval(&self) -> Duration {
        self.interval
    }

    /// Keeps the fractional step after dropping excess whole steps.
    pub fn advance(&mut self, elapsed: Duration) -> StepBatch {
        let interval = self.interval.as_nanos();
        let pending = self.remainder.as_nanos() + elapsed.as_nanos();
        let due = pending / interval;
        let steps = due.min(u128::from(self.max_steps.get()));
        self.remainder = from_nanos(pending % interval);

        StepBatch {
            steps: steps as u32,
            discarded: from_nanos((due - steps) * interval),
            remainder: self.remainder,
        }
    }
}

fn from_nanos(nanos: u128) -> Duration {
    Duration::new(
        (nanos / NANOS_PER_SECOND) as u64,
        (nanos % NANOS_PER_SECOND) as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_time_across_frames() {
        let mut clock =
            FixedStep::new(Duration::from_millis(10), NonZeroU32::new(4).unwrap()).unwrap();

        assert_eq!(clock.advance(Duration::from_millis(6)).steps, 0);
        let batch = clock.advance(Duration::from_millis(7));
        assert_eq!(batch.steps, 1);
        assert_eq!(batch.remainder, Duration::from_millis(3));
        assert_eq!(batch.discarded, Duration::ZERO);
    }

    #[test]
    fn caps_catch_up_and_preserves_the_next_partial_step() {
        let mut clock =
            FixedStep::new(Duration::from_millis(10), NonZeroU32::new(2).unwrap()).unwrap();

        let batch = clock.advance(Duration::from_millis(57));
        assert_eq!(batch.steps, 2);
        assert_eq!(batch.discarded, Duration::from_millis(30));
        assert_eq!(batch.remainder, Duration::from_millis(7));
        assert_eq!(clock.advance(Duration::from_millis(3)).steps, 1);
    }

    #[test]
    fn accounts_for_frames_at_the_duration_limit() {
        let mut clock = FixedStep::new(Duration::from_secs(1), NonZeroU32::MIN).unwrap();

        let half_second = Duration::from_millis(500);
        clock.advance(half_second);
        let batch = clock.advance(Duration::MAX);
        assert_eq!(batch.steps, 1);
        assert_eq!(batch.discarded, Duration::from_secs(u64::MAX));
        assert_eq!(batch.remainder, half_second - Duration::from_nanos(1));
    }
}
