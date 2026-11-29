//! Beat judgment against a caller-supplied audio playback position.

use std::cmp::Ordering;
use std::num::NonZeroU32;
use std::time::Duration;

const NANOS_PER_SECOND: u64 = 1_000_000_000;
const NANOS_PER_MINUTE_TIMES_1000: u128 = 60_000_000_000_000;

/// Converts presented audio frames to song time. One frame includes every channel.
///
/// Pass the frame count at the audible playback position when the input occurred.
/// A device backend can account for queued audio before supplying that count.
pub fn playback_time(frames: u64, sample_rate: NonZeroU32) -> Duration {
    let rate = u64::from(sample_rate.get());
    let seconds = frames / rate;
    let nanos = (frames % rate) * NANOS_PER_SECOND / rate;
    Duration::new(seconds, nanos as u32)
}

/// A constant-tempo grid on a song's playback timeline.
#[derive(Clone, Copy, Debug)]
pub struct BeatGrid {
    milli_bpm: NonZeroU32,
    first_beat: Duration,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BeatMatch {
    /// Zero-based beat number since the first beat.
    pub index: u128,
    pub error: TimingError,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BeatPhase {
    /// Zero-based index of the beat that has started.
    pub index: u128,
    /// Fraction elapsed toward the next beat, from 0 up to 1.
    pub progress: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimingError {
    Early(Duration),
    Exact,
    Late(Duration),
}

impl TimingError {
    pub fn magnitude(self) -> Duration {
        match self {
            Self::Early(amount) | Self::Late(amount) => amount,
            Self::Exact => Duration::ZERO,
        }
    }
}

impl BeatGrid {
    /// Takes tempo in thousandths of a beat per minute. For example, 121.5 BPM is 121_500.
    pub fn new(milli_bpm: u32, first_beat: Duration) -> Option<Self> {
        Some(Self {
            milli_bpm: NonZeroU32::new(milli_bpm)?,
            first_beat,
        })
    }

    /// Timestamp of a beat, rounded to the nearest nanosecond.
    pub fn beat_position(self, index: u64) -> Option<Duration> {
        let nanos = self.beat_nanos(u128::from(index));
        let seconds = u64::try_from(nanos / u128::from(NANOS_PER_SECOND)).ok()?;
        let fraction = (nanos % u128::from(NANOS_PER_SECOND)) as u32;
        self.first_beat
            .checked_add(Duration::new(seconds, fraction))
    }

    /// Returns the current beat and its phase once the first beat has started.
    pub fn phase(self, position: Duration) -> Option<BeatPhase> {
        let elapsed = position.checked_sub(self.first_beat)?;
        let scaled = self.scale_nanos(elapsed.as_nanos());
        let period = NANOS_PER_MINUTE_TIMES_1000;
        Some(BeatPhase {
            index: scaled / period,
            progress: (scaled % period) as f64 / period as f64,
        })
    }

    /// Chooses the earlier beat at exact midpoints and beat zero during a track's lead-in.
    pub fn nearest_beat(self, position: Duration) -> BeatMatch {
        let Some(elapsed) = position.checked_sub(self.first_beat) else {
            return BeatMatch {
                index: 0,
                error: TimingError::Early(self.first_beat - position),
            };
        };
        let nanos = elapsed.as_nanos();
        let scaled = self.scale_nanos(nanos);
        let period = NANOS_PER_MINUTE_TIMES_1000;
        let prior = scaled / period;
        let index = prior + u128::from(scaled % period > period / 2);

        // Compute each beat from the song origin to avoid accumulating the
        // rounding error of a period that spans a fractional nanosecond.
        let beat_nanos = self.beat_nanos(index);
        let error = match nanos.cmp(&beat_nanos) {
            Ordering::Less => TimingError::Early(Duration::from_nanos((beat_nanos - nanos) as u64)),
            Ordering::Equal => TimingError::Exact,
            Ordering::Greater => {
                TimingError::Late(Duration::from_nanos((nanos - beat_nanos) as u64))
            }
        };
        BeatMatch { index, error }
    }

    fn beat_nanos(self, index: u128) -> u128 {
        let tempo = u128::from(self.milli_bpm.get());
        (index * NANOS_PER_MINUTE_TIMES_1000 + tempo / 2) / tempo
    }

    fn scale_nanos(self, nanos: u128) -> u128 {
        nanos * u128::from(self.milli_bpm.get())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TimingGrade {
    Perfect,
    OnBeat,
    OffBeat,
}

/// Inclusive timing windows on both sides of a beat.
#[derive(Clone, Copy, Debug)]
pub struct TimingWindows {
    perfect: Duration,
    on_beat: Duration,
}

impl TimingWindows {
    pub fn new(perfect: Duration, on_beat: Duration) -> Option<Self> {
        if perfect > on_beat {
            return None;
        }
        Some(Self { perfect, on_beat })
    }

    pub fn grade(self, error: TimingError) -> TimingGrade {
        let error = error.magnitude();
        if error <= self.perfect {
            TimingGrade::Perfect
        } else if error <= self.on_beat {
            TimingGrade::OnBeat
        } else {
            TimingGrade::OffBeat
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_audio_frames_at_the_source_rate() {
        assert_eq!(
            playback_time(66_150, NonZeroU32::new(44_100).unwrap()),
            Duration::from_millis(1_500)
        );
        assert_eq!(
            playback_time(1, NonZeroU32::new(48_000).unwrap()),
            Duration::from_nanos(20_833)
        );
    }

    #[test]
    fn judges_lead_in_and_midpoints_against_the_earlier_beat() {
        let grid = BeatGrid::new(120_000, Duration::from_millis(100)).unwrap();
        assert_eq!(
            grid.nearest_beat(Duration::from_millis(90)),
            BeatMatch {
                index: 0,
                error: TimingError::Early(Duration::from_millis(10)),
            }
        );
        assert_eq!(
            grid.nearest_beat(Duration::from_millis(350)),
            BeatMatch {
                index: 0,
                error: TimingError::Late(Duration::from_millis(250)),
            }
        );
    }

    #[test]
    fn fractional_tempos_keep_their_alignment_over_long_tracks() {
        let grid = BeatGrid::new(121_500, Duration::ZERO).unwrap();
        assert_eq!(
            grid.nearest_beat(Duration::from_secs(2_000)),
            BeatMatch {
                index: 4_050,
                error: TimingError::Exact,
            }
        );
    }

    #[test]
    fn pulse_and_beat_schedule_share_the_lead_in_and_bar_boundary() {
        let grid = BeatGrid::new(120_000, Duration::from_millis(350)).unwrap();
        assert!(grid.phase(Duration::from_millis(349)).is_none());
        assert_eq!(
            grid.phase(Duration::from_millis(725)),
            Some(BeatPhase {
                index: 0,
                progress: 0.75,
            }),
        );
        let next_bar = grid.beat_position(4).unwrap();
        assert_eq!(next_bar, Duration::from_millis(2_350));
        assert_eq!(
            grid.phase(next_bar),
            Some(BeatPhase {
                index: 4,
                progress: 0.0,
            }),
        );
        assert_eq!(grid.nearest_beat(next_bar).error, TimingError::Exact);
    }

    #[test]
    fn timing_windows_have_inclusive_edges() {
        let perfect = Duration::from_millis(40);
        let on_beat = Duration::from_millis(100);
        let windows = TimingWindows::new(perfect, on_beat).unwrap();
        assert_eq!(
            windows.grade(TimingError::Early(perfect)),
            TimingGrade::Perfect
        );
        assert_eq!(
            windows.grade(TimingError::Late(on_beat)),
            TimingGrade::OnBeat
        );
        assert_eq!(
            windows.grade(TimingError::Late(on_beat + Duration::from_nanos(1))),
            TimingGrade::OffBeat,
        );
        assert!(TimingWindows::new(on_beat, perfect).is_none());
        assert!(BeatGrid::new(0, Duration::ZERO).is_none());
    }
}
