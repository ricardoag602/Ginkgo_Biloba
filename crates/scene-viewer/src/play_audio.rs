use std::collections::HashMap;
use std::error::Error;
use std::fs::{self, File};
use std::io::{self, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use engine_audio::AudioOutput;
use engine_audio::click::ClickTrack;
use engine_audio::effects::{SoundClip, SoundSender, sound_effects};
use ginkgo_game::melee::beat_grid;

use crate::workspace::resolve_asset;

pub struct PlayAudio {
    output: AudioOutput,
    sender: SoundSender,
    root: PathBuf,
    clips: HashMap<String, Option<Arc<SoundClip>>>,
    metronome: bool,
}

impl PlayAudio {
    pub fn start(project: &Path, metronome: bool) -> Result<Self, Box<dyn Error>> {
        let root = fs::canonicalize(project)?;
        let (sender, mut effects) = sound_effects();
        let output = AudioOutput::start(|rate| {
            let mut beat = metronome.then(|| ClickTrack::new(beat_grid(), rate));
            move |frame| {
                let click = beat.as_mut().map_or(0.0, |beat| beat.sample(frame));
                click + effects.sample(frame, rate)
            }
        })?;
        Ok(Self {
            output,
            sender,
            root,
            clips: HashMap::new(),
            metronome,
        })
    }

    pub fn failed(&self) -> bool {
        self.output.failed()
    }

    pub fn position(&self) -> Option<Duration> {
        if self.metronome {
            self.output.position()
        } else {
            None
        }
    }

    pub fn submit(&mut self, requests: impl IntoIterator<Item = String>) -> Option<String> {
        let mut warning = None;
        if self.failed() {
            return warning;
        }
        for path in requests {
            let clip = self.clips.entry(path).or_insert_with_key(|path| {
                match load_clip(&self.root, path) {
                    Ok(clip) => Some(Arc::new(clip)),
                    Err(error) => {
                        eprintln!("Could not load sound {path}. {error}");
                        warning = Some(format!("Could not load sound {path}."));
                        None
                    }
                }
            });
            if let Some(clip) = clip {
                self.sender.play(Arc::clone(clip));
            }
        }
        warning
    }
}

fn load_clip(root: &Path, path: &str) -> io::Result<SoundClip> {
    SoundClip::decode_wav(BufReader::new(File::open(resolve_asset(
        root, path, "wav",
    )?)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::num::NonZeroU32;

    use engine_scene::Scene;
    use ginkgo_game::play::STEP_INTERVAL;
    use winit::keyboard::KeyCode;

    use crate::play::PlayPreview;
    use crate::workspace::project_root;

    #[test]
    fn swamp_explorer_uses_the_bundled_texture_and_queues_one_sound_per_movement_start() {
        let scene =
            Scene::from_json(include_str!("../../../scenes/swamp-test.scene.json")).unwrap();
        let mut play = PlayPreview::start(&scene).unwrap();
        assert!(play.take_texture_warning().is_none());
        let player = play
            .document
            .shapes
            .iter()
            .find(|shape| play.document.scene.objects[shape.object_index].id == "player-spawn")
            .unwrap();
        let image = player.texture.as_ref().unwrap();
        assert_eq!(image.sample([0.0, 0.0]).unwrap()[3], 0);
        assert!(image.sample([0.5, 0.5]).unwrap()[3] > 0);
        assert!(play.drain_sounds().next().is_none());
        play.set_key(KeyCode::KeyD, true);
        play.advance(STEP_INTERVAL, None).unwrap();
        let requests: Vec<_> = play.drain_sounds().collect();
        assert_eq!(requests, ["assets/sounds/swamp-step.wav"]);

        let root = fs::canonicalize(project_root()).unwrap();
        let clip = Arc::new(load_clip(&root, &requests[0]).unwrap());
        let (sender, mut mixer) = sound_effects();
        assert!(sender.play(clip));
        let rate = NonZeroU32::new(48_000).unwrap();
        assert!((0..768).any(|frame| mixer.sample(frame, rate).abs() > 0.02));

        play.advance(STEP_INTERVAL, None).unwrap();
        assert!(play.drain_sounds().next().is_none());
        play.set_key(KeyCode::KeyD, false);
        play.advance(STEP_INTERVAL, None).unwrap();
        play.set_key(KeyCode::KeyA, true);
        play.advance(STEP_INTERVAL, None).unwrap();
        assert_eq!(play.drain_sounds().collect::<Vec<_>>(), requests);
    }
}
