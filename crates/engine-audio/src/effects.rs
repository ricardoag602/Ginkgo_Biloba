//! Cached one-shot sounds mixed into the existing native output stream.

use std::io::{self, Read};
use std::num::NonZeroU32;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

const QUEUE_CAPACITY: usize = 32;
const MAX_VOICES: usize = 8;
const POLL_INTERVAL: u64 = 32;
const MAX_CLIP_FRAMES: u32 = 4_000_000;

pub struct SoundClip {
    rate: NonZeroU32,
    mono: Vec<f32>,
}

impl SoundClip {
    /// Loads a mono or stereo PCM WAV. Stereo frames are averaged to mono.
    pub fn decode_wav(input: impl Read) -> io::Result<Self> {
        let invalid =
            |message: &str| io::Error::new(io::ErrorKind::InvalidData, message.to_owned());
        let mut reader = hound::WavReader::new(input).map_err(wav_error)?;
        let spec = reader.spec();
        let rate =
            NonZeroU32::new(spec.sample_rate).ok_or_else(|| invalid("WAV sample rate is zero"))?;
        if !matches!(spec.channels, 1 | 2) {
            return Err(invalid("Choose a mono or stereo WAV clip"));
        }
        let frames = reader.duration();
        if frames == 0 || frames > MAX_CLIP_FRAMES {
            return Err(invalid(
                "WAV clip is empty or exceeds the sound effect size limit",
            ));
        }
        let channels = usize::from(spec.channels);
        let mono = match spec.sample_format {
            hound::SampleFormat::Int if matches!(spec.bits_per_sample, 8 | 16 | 24 | 32) => {
                let scale = 2.0_f32.powi(i32::from(spec.bits_per_sample) - 1);
                read_frames(
                    reader
                        .samples::<i32>()
                        .map(|sample| sample.map(|sample| sample as f32 / scale)),
                    channels,
                    frames,
                )?
            }
            hound::SampleFormat::Float if spec.bits_per_sample == 32 => {
                read_frames(reader.samples::<f32>(), channels, frames)?
            }
            _ => {
                return Err(invalid(
                    "Choose an 8-, 16-, 24-, or 32-bit PCM WAV, or a 32-bit float WAV",
                ));
            }
        };
        Ok(Self { rate, mono })
    }
}

fn read_frames(
    mut samples: impl Iterator<Item = hound::Result<f32>>,
    channels: usize,
    frames: u32,
) -> io::Result<Vec<f32>> {
    let mut mono = Vec::with_capacity(frames as usize);
    for _ in 0..frames {
        let mut total = 0.0;
        for _ in 0..channels {
            let sample = samples
                .next()
                .ok_or_else(|| {
                    io::Error::new(io::ErrorKind::UnexpectedEof, "Incomplete WAV frame")
                })?
                .map_err(wav_error)?;
            if !sample.is_finite() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "WAV contains a non-finite sample",
                ));
            }
            total += sample.clamp(-1.0, 1.0);
        }
        mono.push(total / channels as f32);
    }
    Ok(mono)
}

fn wav_error(error: hound::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

pub struct SoundSender(SyncSender<Arc<SoundClip>>);

impl SoundSender {
    /// Enqueues a clip without waiting on the audio thread.
    pub fn play(&self, clip: Arc<SoundClip>) -> bool {
        self.0.try_send(clip).is_ok()
    }
}

pub struct SoundMixer {
    pending: Receiver<Arc<SoundClip>>,
    voices: Vec<Voice>,
}

struct Voice {
    clip: Arc<SoundClip>,
    position: f64,
    step: f64,
}

pub fn sound_effects() -> (SoundSender, SoundMixer) {
    let (sender, pending) = sync_channel(QUEUE_CAPACITY);
    (
        SoundSender(sender),
        SoundMixer {
            pending,
            voices: Vec::with_capacity(MAX_VOICES),
        },
    )
}

impl SoundMixer {
    /// Mixes the active one-shots on the output frame clock. Clips are decoded before enqueueing.
    pub fn sample(&mut self, frame: u64, output_rate: NonZeroU32) -> f32 {
        if frame % POLL_INTERVAL == 0 {
            for _ in 0..QUEUE_CAPACITY {
                let Ok(clip) = self.pending.try_recv() else {
                    break;
                };
                if self.voices.len() < MAX_VOICES {
                    let step = f64::from(clip.rate.get()) / f64::from(output_rate.get());
                    self.voices.push(Voice {
                        clip,
                        position: 0.0,
                        step,
                    });
                }
            }
        }
        let mut mix = 0.0;
        self.voices.retain_mut(|voice| {
            let index = voice.position as usize;
            let samples = &voice.clip.mono;
            let fraction = (voice.position - index as f64) as f32;
            let a = samples[index];
            let b = samples.get(index + 1).copied().unwrap_or(a);
            mix += a + (b - a) * fraction;
            voice.position += voice.step;
            voice.position < samples.len() as f64
        });
        (mix * 0.65).clamp(-0.65, 0.65)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn decodes_stereo_and_resamples_a_one_shot_on_the_output_clock() {
        let mut bytes = Vec::new();
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: 24_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(Cursor::new(&mut bytes), spec).unwrap();
        for sample in [0_i16, 0, 8_192, 24_576, -8_192, -24_576] {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
        let clip = SoundClip::decode_wav(Cursor::new(bytes)).unwrap();
        assert_eq!(clip.mono, [0.0, 0.5, -0.5]);

        let (sender, mut mixer) = sound_effects();
        assert!(sender.play(Arc::new(clip)));
        let rate = NonZeroU32::new(48_000).unwrap();
        let actual: Vec<_> = (0..7).map(|frame| mixer.sample(frame, rate)).collect();
        assert_eq!(actual, [0.0, 0.1625, 0.325, 0.0, -0.325, -0.325, 0.0]);
    }
}
