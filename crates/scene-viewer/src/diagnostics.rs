use std::fs::OpenOptions;
use std::io::{self, BufWriter};
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use engine_core::profile::{Capture, Distribution, DrawSample, Metric, Sample, WorkTotals};
use ginkgo_game::play::STEP_INTERVAL;

const CAPACITY: usize = 4096;
const REFRESH_INTERVAL: Duration = Duration::from_millis(500);

#[derive(Default)]
pub struct Diagnostics {
    enabled: bool,
    capture: Option<Capture>,
    last_draw: Option<Instant>,
    refresh_at: Option<Instant>,
    report: Report,
}

#[derive(Default)]
pub struct Report {
    pub stages: [Distribution; 7],
    pub work: WorkTotals,
}

impl Diagnostics {
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn toggle(&mut self, now: Instant) {
        self.enabled = !self.enabled;
        if self.enabled {
            self.reset(now);
        }
    }

    pub fn reset(&mut self, now: Instant) {
        if self.enabled {
            self.capture = Some(Capture::new(NonZeroUsize::new(CAPACITY).unwrap(), now));
            self.last_draw = None;
            self.refresh_at = Some(now + REFRESH_INTERVAL);
            self.report = Report::default();
        }
    }

    pub fn begin_draw(&mut self, now: Instant) -> DrawSample {
        let interval = self
            .last_draw
            .replace(now)
            .map(|previous| now.duration_since(previous));
        DrawSample {
            redraw_interval: interval,
            ..DrawSample::default()
        }
    }

    pub fn record(&mut self, now: Instant, sample: Sample) {
        if let Some(capture) = self.capture.as_mut().filter(|_| self.enabled) {
            capture.record(now, sample);
        }
    }

    pub fn refresh(&mut self, now: Instant) -> bool {
        if !self.enabled || self.refresh_at.is_none_or(|deadline| now < deadline) {
            return false;
        }
        let Some(capture) = self.capture.as_ref().filter(|capture| !capture.is_empty()) else {
            return false;
        };
        self.refresh_at = Some(now + REFRESH_INTERVAL);
        self.report = Report {
            stages: [
                Metric::Update,
                Metric::Scripts,
                Metric::Transforms,
                Metric::Collision,
                Metric::ViewportSync,
                Metric::Render,
                Metric::Present,
            ]
            .map(|metric| capture.distribution(metric, STEP_INTERVAL)),
            work: capture.work(),
        };
        true
    }

    pub fn report(&self) -> Option<&Report> {
        self.enabled.then_some(&self.report)
    }

    pub fn export(&self, directory: &Path) -> io::Result<PathBuf> {
        let capture = self
            .capture
            .as_ref()
            .filter(|capture| !capture.is_empty())
            .ok_or_else(|| io::Error::other("Press F3 in Play to capture samples first."))?;
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let filename = format!("ginkgo-profile-{time}.csv");
        let path = directory.join(filename);
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        capture.write_csv(BufWriter::new(file))?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine_core::profile::UpdateSample;

    #[test]
    fn disabled_capture_preserves_its_last_trace_for_export() {
        let directory = tempfile::tempdir().unwrap();
        let mut diagnostics = Diagnostics::default();
        let now = Instant::now();
        assert!(diagnostics.export(directory.path()).is_err());
        diagnostics.toggle(now);
        diagnostics.record(
            now,
            Sample::Update(UpdateSample {
                total: Duration::from_nanos(250),
                transforms_updated: 1,
                fixed_steps: 1,
                ..UpdateSample::default()
            }),
        );
        assert!(diagnostics.refresh(now + REFRESH_INTERVAL));
        assert_eq!(diagnostics.report().unwrap().work.transforms_updated, 1);
        diagnostics.toggle(now);
        diagnostics.record(now, Sample::Draw(DrawSample::default()));
        assert!(diagnostics.report().is_none());
        let path = diagnostics.export(directory.path()).unwrap();
        let csv = std::fs::read_to_string(path).unwrap();
        assert_eq!(csv.lines().count(), 2);
        assert!(csv.contains("1,0,update,250,"));
    }
}
