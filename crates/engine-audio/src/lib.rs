//! Native audio output for the engine.

pub mod click;
pub mod effects;

use std::error::Error;
use std::io;
use std::num::NonZeroU32;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, Stream, StreamConfig, StreamInstant};
use engine_rhythm::playback_time;

/// A mono source playing on the default native device, duplicated to each output channel.
pub struct AudioOutput {
    stream: Stream,
    sample_rate: NonZeroU32,
    state: Arc<PlaybackState>,
}

#[derive(Default)]
struct PlaybackState {
    clock: Mutex<PlaybackClock>,
    failed: AtomicBool,
}

#[derive(Default)]
struct PlaybackClock {
    anchor: Option<PlaybackAnchor>,
    last_position: Duration,
}

#[derive(Clone, Copy)]
struct PlaybackAnchor {
    starts_at: StreamInstant,
    first_frame: u64,
    end_frame: u64,
}

impl AudioOutput {
    /// Opens the device, initializes the source at its sample rate, and starts playback.
    ///
    /// The source runs on the audio thread and should return one normalized sample for each
    /// frame without blocking, allocating, or performing I/O.
    pub fn start<S>(make_source: impl FnOnce(NonZeroU32) -> S) -> Result<Self, Box<dyn Error>>
    where
        S: FnMut(u64) -> f32 + Send + 'static,
    {
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotFound, "no default audio output device")
            })?;
        let supported = device.default_output_config()?;
        let config = supported.config();
        let sample_rate = NonZeroU32::new(config.sample_rate).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "audio output sample rate is zero",
            )
        })?;
        if config.channels == 0 {
            return Err(
                io::Error::new(io::ErrorKind::InvalidData, "audio output has no channels").into(),
            );
        }
        let state = Arc::new(PlaybackState::default());
        let source = make_source(sample_rate);
        let stream = match supported.sample_format() {
            SampleFormat::F32 => build_stream::<f32, _>(&device, config, &state, source)?,
            SampleFormat::F64 => build_stream::<f64, _>(&device, config, &state, source)?,
            SampleFormat::I8 => build_stream::<i8, _>(&device, config, &state, source)?,
            SampleFormat::I16 => build_stream::<i16, _>(&device, config, &state, source)?,
            SampleFormat::I24 => build_stream::<cpal::I24, _>(&device, config, &state, source)?,
            SampleFormat::I32 => build_stream::<i32, _>(&device, config, &state, source)?,
            SampleFormat::I64 => build_stream::<i64, _>(&device, config, &state, source)?,
            SampleFormat::U8 => build_stream::<u8, _>(&device, config, &state, source)?,
            SampleFormat::U16 => build_stream::<u16, _>(&device, config, &state, source)?,
            SampleFormat::U24 => build_stream::<cpal::U24, _>(&device, config, &state, source)?,
            SampleFormat::U32 => build_stream::<u32, _>(&device, config, &state, source)?,
            SampleFormat::U64 => build_stream::<u64, _>(&device, config, &state, source)?,
            format => {
                return Err(io::Error::new(
                    io::ErrorKind::Unsupported,
                    format!("unsupported PCM output format: {format:?}"),
                )
                .into());
            }
        };
        stream.play()?;
        Ok(Self {
            stream,
            sample_rate,
            state,
        })
    }

    /// Estimates the song position currently reaching the output device.
    ///
    /// Returns no position before playback starts, after queued audio runs out, or after
    /// a stream error. Valid positions are monotonic within a stream. Read this when
    /// processing input as well as when drawing the beat.
    pub fn position(&self) -> Option<Duration> {
        if self.failed() {
            return None;
        }
        let mut clock = self.state.clock.lock().ok()?;
        clock.position_at(self.stream.now(), self.sample_rate)
    }

    pub fn failed(&self) -> bool {
        self.state.failed.load(Ordering::Relaxed)
    }
}

impl PlaybackClock {
    fn position_at(&mut self, now: StreamInstant, rate: NonZeroU32) -> Option<Duration> {
        let estimate = self.anchor?.position_at(now, rate)?;
        // A new callback's prediction can run slightly behind the previous one.
        // Hold briefly at the previous position rather than rewinding the beat.
        self.last_position = self.last_position.max(estimate);
        Some(self.last_position)
    }
}

impl PlaybackAnchor {
    fn position_at(self, now: StreamInstant, rate: NonZeroU32) -> Option<Duration> {
        let first = playback_time(self.first_frame, rate);
        let position = if let Some(elapsed) = now.checked_duration_since(self.starts_at) {
            first.checked_add(elapsed)?
        } else {
            let until = self.starts_at.checked_duration_since(now)?;
            first.checked_sub(until)?
        };
        (position < playback_time(self.end_frame, rate)).then_some(position)
    }
}

fn build_stream<T, S>(
    device: &cpal::Device,
    config: StreamConfig,
    state: &Arc<PlaybackState>,
    mut source: S,
) -> Result<Stream, cpal::Error>
where
    T: SizedSample + FromSample<f32>,
    S: FnMut(u64) -> f32 + Send + 'static,
{
    let callback_state = Arc::clone(state);
    let error_state = Arc::clone(state);
    let channels = usize::from(config.channels);
    let mut next_frame = 0_u64;
    device.build_output_stream(
        config,
        move |buffer: &mut [T], info| {
            let first_frame = next_frame;
            for frame in buffer.chunks_exact_mut(channels) {
                frame.fill(T::from_sample(source(next_frame).clamp(-1.0, 1.0)));
                next_frame += 1;
            }
            // Skip this snapshot if a reader holds the lock. The audio callback can keep playing.
            if next_frame == first_frame {
                return;
            }
            if let Ok(mut clock) = callback_state.clock.try_lock() {
                clock.anchor = Some(PlaybackAnchor {
                    starts_at: info.timestamp().playback,
                    first_frame,
                    end_frame: next_frame,
                });
            }
        },
        move |error| {
            error_state.failed.store(true, Ordering::Relaxed);
            eprintln!("Audio output stopped: {error}");
        },
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_a_timestamp_only_after_the_first_buffer_starts() {
        let rate = NonZeroU32::new(48_000).unwrap();
        let anchor = PlaybackAnchor {
            starts_at: StreamInstant::new(10, 0),
            first_frame: 0,
            end_frame: 480,
        };
        assert_eq!(
            anchor.position_at(StreamInstant::new(9, 999_000_000), rate),
            None
        );
        assert_eq!(
            anchor.position_at(StreamInstant::new(10, 4_000_000), rate),
            Some(Duration::from_millis(4)),
        );
        assert_eq!(
            anchor.position_at(StreamInstant::new(10, 10_000_000), rate),
            None
        );
    }

    #[test]
    fn maps_the_previous_buffer_while_the_next_one_is_queued() {
        let rate = NonZeroU32::new(48_000).unwrap();
        let anchor = PlaybackAnchor {
            starts_at: StreamInstant::new(10, 0),
            first_frame: 48_000,
            end_frame: 48_480,
        };
        assert_eq!(
            anchor.position_at(StreamInstant::new(9, 990_000_000), rate),
            Some(Duration::from_millis(990)),
        );
    }

    #[test]
    fn keeps_the_playback_position_monotonic_when_a_new_prediction_is_late() {
        let rate = NonZeroU32::new(48_000).unwrap();
        let mut clock = PlaybackClock {
            anchor: Some(PlaybackAnchor {
                starts_at: StreamInstant::new(10, 0),
                first_frame: 0,
                end_frame: 480,
            }),
            ..PlaybackClock::default()
        };
        assert_eq!(
            clock.position_at(StreamInstant::new(10, 8_000_000), rate),
            Some(Duration::from_millis(8)),
        );
        clock.anchor = Some(PlaybackAnchor {
            starts_at: StreamInstant::new(10, 13_000_000),
            first_frame: 480,
            end_frame: 960,
        });
        assert_eq!(
            clock.position_at(StreamInstant::new(10, 9_000_000), rate),
            Some(Duration::from_millis(8)),
        );
        assert_eq!(
            clock.position_at(StreamInstant::new(10, 15_000_000), rate),
            Some(Duration::from_millis(12)),
        );
    }
}
