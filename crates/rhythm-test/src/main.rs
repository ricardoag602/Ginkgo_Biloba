mod view;

use std::error::Error;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine_audio::AudioOutput;
use engine_audio::click::ClickTrack;
use engine_rhythm::{BeatGrid, TimingWindows};
use softbuffer::{Context, Surface};
use view::{Frame, PlaybackView, Tap};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

const BPM: u32 = 120;
const REDRAW_INTERVAL: Duration = Duration::from_nanos(16_666_667);

fn main() -> Result<(), Box<dyn Error>> {
    let event_loop = EventLoop::new()?;
    let mut app = RhythmTest {
        desktop: None,
        grid: BeatGrid::new(BPM * 1_000, Duration::from_millis(350)).expect("tempo is nonzero"),
        audio: None,
        settings: Settings::default(),
        last_tap: None,
        redraw_at: Instant::now(),
        failure: None,
    };
    event_loop.run_app(&mut app)?;
    app.failure.map_or(Ok(()), Err)
}

struct RhythmTest {
    desktop: Option<Desktop>,
    grid: BeatGrid,
    audio: Option<AudioOutput>,
    settings: Settings,
    last_tap: Option<Tap>,
    redraw_at: Instant,
    failure: Option<Box<dyn Error>>,
}

impl RhythmTest {
    fn restart_audio(&mut self) {
        self.last_tap = None;
        self.audio = None;
        let grid = self.grid;
        match AudioOutput::start(|rate| {
            let mut track = ClickTrack::new(grid, rate);
            move |frame| track.sample(frame)
        }) {
            Ok(output) => self.audio = Some(output),
            Err(error) => eprintln!("Could not start audio: {error}"),
        }
    }

    fn tap(&mut self) {
        let Some(position) = self.audio.as_ref().and_then(AudioOutput::position) else {
            return;
        };
        if self.grid.phase(position).is_none() {
            return;
        }
        let beat = self.grid.nearest_beat(position);
        let grade = self.settings.windows().grade(beat.error);
        self.last_tap = Some(Tap { beat, grade });
    }

    fn draw(&mut self) -> Result<(), Box<dyn Error>> {
        let Some(desktop) = self.desktop.as_mut() else {
            return Ok(());
        };
        let size = desktop.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let playback = match &self.audio {
            Some(audio) if !audio.failed() => {
                let phase = audio
                    .position()
                    .and_then(|position| self.grid.phase(position));
                phase.map_or(PlaybackView::Starting, PlaybackView::Playing)
            }
            _ => PlaybackView::Unavailable,
        };
        desktop.surface.resize(width, height)?;
        let mut buffer = desktop.surface.buffer_mut()?;
        view::draw(
            &mut buffer,
            size.width,
            size.height,
            Frame {
                playback,
                tap: self.last_tap,
                bpm: BPM,
                perfect_ms: self.settings.perfect_ms,
                on_beat_ms: self.settings.on_beat_ms,
            },
        );
        desktop.window.pre_present_notify();
        buffer.present()?;
        Ok(())
    }

    fn key_pressed(&mut self, key: PhysicalKey, event_loop: &ActiveEventLoop) {
        match key {
            PhysicalKey::Code(KeyCode::Space) => self.tap(),
            PhysicalKey::Code(KeyCode::ArrowLeft) => self.settings.adjust_perfect(-5),
            PhysicalKey::Code(KeyCode::ArrowRight) => self.settings.adjust_perfect(5),
            PhysicalKey::Code(KeyCode::ArrowDown) => self.settings.adjust_on_beat(-5),
            PhysicalKey::Code(KeyCode::ArrowUp) => self.settings.adjust_on_beat(5),
            PhysicalKey::Code(KeyCode::KeyR) => self.restart_audio(),
            PhysicalKey::Code(KeyCode::Escape) => {
                event_loop.exit();
                return;
            }
            _ => return,
        }
        if let Some(desktop) = &self.desktop {
            desktop.window.request_redraw();
        }
    }
}

impl ApplicationHandler for RhythmTest {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.desktop.is_none() {
            match Desktop::new(event_loop) {
                Ok(desktop) => {
                    self.desktop = Some(desktop);
                    self.restart_audio();
                }
                Err(error) => {
                    self.failure = Some(error);
                    event_loop.exit();
                }
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if !self
            .desktop
            .as_ref()
            .is_some_and(|desktop| desktop.window.id() == id)
        {
            return;
        }
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed && !event.repeat => {
                self.key_pressed(event.physical_key, event_loop);
            }
            WindowEvent::RedrawRequested => {
                if let Err(error) = self.draw() {
                    self.failure = Some(error);
                    event_loop.exit();
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.redraw_at {
            self.redraw_at = now + REDRAW_INTERVAL;
            if let Some(desktop) = &self.desktop {
                desktop.window.request_redraw();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(self.redraw_at));
    }
}

struct Desktop {
    surface: Surface<Arc<Window>, Arc<Window>>,
    window: Arc<Window>,
}

impl Desktop {
    fn new(event_loop: &ActiveEventLoop) -> Result<Self, Box<dyn Error>> {
        let window = Arc::new(
            event_loop.create_window(
                Window::default_attributes()
                    .with_title("Ginkgo Biloba - Rhythm Test")
                    .with_inner_size(LogicalSize::new(view::WIDTH, view::HEIGHT))
                    .with_min_inner_size(LogicalSize::new(510, 321)),
            )?,
        );
        let context = Context::new(Arc::clone(&window))?;
        let surface = Surface::new(&context, Arc::clone(&window))?;
        Ok(Self { surface, window })
    }
}

struct Settings {
    perfect_ms: u64,
    on_beat_ms: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            perfect_ms: 40,
            on_beat_ms: 100,
        }
    }
}

impl Settings {
    fn windows(&self) -> TimingWindows {
        TimingWindows::new(
            Duration::from_millis(self.perfect_ms),
            Duration::from_millis(self.on_beat_ms),
        )
        .expect("the perfect window fits inside the on-beat window")
    }

    fn adjust_perfect(&mut self, delta: i64) {
        self.perfect_ms = self
            .perfect_ms
            .saturating_add_signed(delta)
            .clamp(5, self.on_beat_ms);
    }

    fn adjust_on_beat(&mut self, delta: i64) {
        self.on_beat_ms = self
            .on_beat_ms
            .saturating_add_signed(delta)
            .clamp(self.perfect_ms, 200);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_rhythm::{TimingError, TimingGrade};

    #[test]
    fn changing_windows_applies_to_the_next_judgment() {
        let mut settings = Settings::default();
        let error = TimingError::Early(Duration::from_millis(45));
        assert_eq!(settings.windows().grade(error), TimingGrade::OnBeat);
        settings.adjust_perfect(5);
        assert_eq!(settings.windows().grade(error), TimingGrade::Perfect);
    }

    #[test]
    fn keeps_inclusive_window_order_when_adjusting_either_value() {
        let mut settings = Settings::default();
        settings.adjust_perfect(500);
        settings.adjust_on_beat(-500);
        assert_eq!(settings.perfect_ms, 100);
        assert_eq!(settings.on_beat_ms, 100);
        settings.adjust_perfect(-500);
        settings.adjust_on_beat(-500);
        assert_eq!(settings.perfect_ms, 5);
        assert_eq!(settings.on_beat_ms, 5);
        settings.adjust_on_beat(500);
        assert_eq!(settings.on_beat_ms, 200);
    }
}
