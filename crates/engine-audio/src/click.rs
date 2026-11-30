//! A metronome generated from the same grid used to judge input.

use std::f32::consts::TAU;
use std::num::NonZeroU32;

use engine_rhythm::BeatGrid;

pub struct ClickTrack {
    grid: BeatGrid,
    rate: NonZeroU32,
    waveforms: [Vec<f32>; 2],
    next_beat: u64,
    next_frame: Option<u64>,
    active: Option<(u64, usize)>,
}

impl ClickTrack {
    pub fn new(grid: BeatGrid, rate: NonZeroU32) -> Self {
        Self {
            grid,
            rate,
            waveforms: [waveform(rate, 700.0, 0.22), waveform(rate, 1_050.0, 0.30)],
            next_beat: 0,
            next_frame: frame_of(grid, rate, 0),
            active: None,
        }
    }

    pub fn sample(&mut self, frame: u64) -> f32 {
        if let Some(start) = self.next_frame.filter(|&start| frame >= start) {
            self.active = Some((start, usize::from(self.next_beat % 4 == 0)));
            self.next_beat += 1;
            self.next_frame = frame_of(self.grid, self.rate, self.next_beat);
        }
        let Some((start, accent)) = self.active else {
            return 0.0;
        };
        let offset = frame - start;
        let wave = &self.waveforms[accent];
        if offset < wave.len() as u64 {
            wave[offset as usize]
        } else {
            self.active = None;
            0.0
        }
    }
}

fn frame_of(grid: BeatGrid, rate: NonZeroU32, beat: u64) -> Option<u64> {
    let nanos = grid.beat_position(beat)?.as_nanos();
    let frames = (nanos * u128::from(rate.get())).div_ceil(1_000_000_000);
    u64::try_from(frames).ok()
}

fn waveform(rate: NonZeroU32, frequency: f32, volume: f32) -> Vec<f32> {
    let rate = rate.get() as f32;
    let length = (rate * 0.031).ceil() as usize;
    (0..length)
        .map(|frame| {
            let time = frame as f32 / rate;
            let remaining = 1.0 - frame as f32 / length as f32;
            (TAU * frequency * time).sin() * remaining.powi(3) * volume
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn click_samples_follow_the_beat_grid_through_a_bar_boundary() {
        let grid = BeatGrid::new(120_000, Duration::from_millis(350)).unwrap();
        let rate = NonZeroU32::new(44_100).unwrap();
        let mut track = ClickTrack::new(grid, rate);
        assert_eq!(frame_of(grid, rate, 0), Some(15_435));
        assert_eq!(frame_of(grid, rate, 4), Some(103_635));
        for frame in 0..103_637 {
            let sample = track.sample(frame);
            if [15_436, 37_486, 103_636].contains(&frame) {
                assert_ne!(sample, 0.0);
            }
            if [15_434, 37_484, 103_634].contains(&frame) {
                assert_eq!(sample, 0.0);
            }
        }
    }
}
