use std::num::NonZeroU32;
use std::time::Duration;

use engine_2d::Aabb;
use engine_core::{ButtonState, Buttons, FixedStep};
use engine_rhythm::{BeatGrid, TimingWindows, playback_time};
use ginkgo_game::{CombatMode, CypressTrial, ShotOutcome};

#[derive(Clone, Copy, Eq, Hash, PartialEq)]
enum Action {
    Fire,
}

fn main() {
    println!("Ginkgo Biloba cypress trial");
    for (label, mode, frame) in [
        ("Baseline near the beat", CombatMode::Baseline, 28_224),
        ("Rhythm near the beat", CombatMode::BeatInterrupt, 28_224),
        ("Rhythm between beats", CombatMode::BeatInterrupt, 17_760),
    ] {
        let outcome = run_trial(mode, frame);
        println!(
            "{label}: {:?} ({:?}), hit={}, interrupted={}",
            outcome.grade, outcome.beat.error, outcome.hit, outcome.interrupted,
        );
    }
}

fn run_trial(mode: CombatMode, audio_frame: u64) -> ShotOutcome {
    let mut trial = CypressTrial::new(
        mode,
        Aabb::new([-1.0, -1.0], [1.0, 1.0]).unwrap(),
        Duration::from_millis(350),
        BeatGrid::new(120_000, Duration::from_millis(100)).unwrap(),
        TimingWindows::new(Duration::from_millis(40), Duration::from_millis(100)).unwrap(),
    );
    let sample_rate = NonZeroU32::new(48_000).unwrap();
    let pressed_at = playback_time(audio_frame, sample_rate);
    let mut buttons = Buttons::default();
    buttons.set(Action::Fire, ButtonState::Pressed, pressed_at);
    buttons.set(
        Action::Fire,
        ButtonState::Released,
        playback_time(audio_frame + 240, sample_rate),
    );

    let mut clock = FixedStep::new(Duration::from_millis(10), NonZeroU32::new(4).unwrap()).unwrap();
    for _ in 0..clock.advance(Duration::from_millis(17)).steps {
        trial.advance(clock.interval());
    }

    let press = buttons
        .drain_events()
        .find(|event| event.action == Action::Fire && event.state == ButtonState::Pressed)
        .expect("the trial queues a fire press");
    trial.fire([-5.0, 0.0], [5.0, 0.0], press.at)
}
