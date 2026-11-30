//! Bounded profiling captures shared by editor diagnostics and headless benchmarks.

use std::collections::VecDeque;
use std::io::{self, Write};
use std::num::NonZeroUsize;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub struct UpdateSample {
    pub total: Duration,
    pub scripts: Duration,
    pub transforms: Duration,
    pub collision: Duration,
    pub viewport_sync: Duration,
    pub fixed_steps: u32,
    pub discarded: Duration,
    pub transforms_updated: usize,
}

#[derive(Clone, Copy, Default)]
pub struct DrawSample {
    pub render: Duration,
    pub present: Duration,
    pub redraw_interval: Option<Duration>,
}

#[derive(Clone, Copy)]
pub enum Sample {
    Update(UpdateSample),
    Draw(DrawSample),
}

#[derive(Clone, Copy)]
pub enum Metric {
    Update,
    Scripts,
    Transforms,
    Collision,
    ViewportSync,
    Render,
    Present,
    RedrawInterval,
}

impl Metric {
    fn duration(self, sample: Sample) -> Option<Duration> {
        match (self, sample) {
            (Self::Update, Sample::Update(sample)) => Some(sample.total),
            (Self::Scripts, Sample::Update(sample)) => Some(sample.scripts),
            (Self::Transforms, Sample::Update(sample)) => Some(sample.transforms),
            (Self::Collision, Sample::Update(sample)) => Some(sample.collision),
            (Self::ViewportSync, Sample::Update(sample)) => Some(sample.viewport_sync),
            (Self::Render, Sample::Draw(sample)) => Some(sample.render),
            (Self::Present, Sample::Draw(sample)) => Some(sample.present),
            (Self::RedrawInterval, Sample::Draw(sample)) => sample.redraw_interval,
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Distribution {
    pub samples: usize,
    pub median: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub max: Duration,
    pub over_budget: usize,
}

#[derive(Clone, Copy, Default)]
pub struct WorkTotals {
    pub updates: usize,
    pub fixed_steps: u64,
    pub discarded: Duration,
    pub transforms_updated: usize,
}

pub struct Capture {
    start: Instant,
    records: VecDeque<(Duration, Sample)>,
    capacity: NonZeroUsize,
    evicted: usize,
}

impl Capture {
    pub fn new(capacity: NonZeroUsize, now: Instant) -> Self {
        Self {
            start: now,
            records: VecDeque::with_capacity(capacity.get()),
            capacity,
            evicted: 0,
        }
    }

    pub fn record(&mut self, now: Instant, sample: Sample) {
        if self.records.len() == self.capacity.get() {
            self.records.pop_front();
            self.evicted += 1;
        }
        self.records
            .push_back((now.saturating_duration_since(self.start), sample));
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn distribution(&self, metric: Metric, budget: Duration) -> Distribution {
        let mut values: Vec<_> = self
            .records
            .iter()
            .filter_map(|&(_, sample)| metric.duration(sample))
            .collect();
        if values.is_empty() {
            return Distribution::default();
        }
        values.sort_unstable();
        let count = values.len();
        let percentile = |percent: usize| values[(count * percent).div_ceil(100) - 1];
        Distribution {
            samples: count,
            median: percentile(50),
            p95: percentile(95),
            p99: percentile(99),
            max: values[count - 1],
            over_budget: count - values.partition_point(|&value| value <= budget),
        }
    }

    pub fn work(&self) -> WorkTotals {
        let mut work = WorkTotals::default();
        for &(_, sample) in &self.records {
            if let Sample::Update(sample) = sample {
                work.updates += 1;
                work.fixed_steps += u64::from(sample.fixed_steps);
                work.discarded += sample.discarded;
                work.transforms_updated += sample.transforms_updated;
            }
        }
        work
    }

    pub fn write_csv(&self, mut out: impl Write) -> io::Result<()> {
        writeln!(
            out,
            "sample,elapsed_ns,event,update_ns,scripts_ns,transforms_ns,collision_ns,viewport_sync_ns,render_ns,present_ns,redraw_interval_ns,fixed_steps,discarded_ns,transforms_updated"
        )?;
        for (index, &(elapsed, sample)) in self.records.iter().enumerate() {
            let sequence = self.evicted + index + 1;
            let time = elapsed.as_nanos();
            match sample {
                Sample::Update(sample) => writeln!(
                    out,
                    "{sequence},{time},update,{},{},{},{},{},,,,{},{},{}",
                    sample.total.as_nanos(),
                    sample.scripts.as_nanos(),
                    sample.transforms.as_nanos(),
                    sample.collision.as_nanos(),
                    sample.viewport_sync.as_nanos(),
                    sample.fixed_steps,
                    sample.discarded.as_nanos(),
                    sample.transforms_updated
                )?,
                Sample::Draw(sample) => {
                    let interval = sample
                        .redraw_interval
                        .map(|value| value.as_nanos().to_string())
                        .unwrap_or_default();
                    writeln!(
                        out,
                        "{sequence},{time},draw,,,,,,{},{},{interval},,,",
                        sample.render.as_nanos(),
                        sample.present.as_nanos()
                    )?;
                }
            }
        }
        out.flush()
    }
}

/// Avoids reading the clock while instrumentation is disabled.
pub fn time<T>(duration: Option<&mut Duration>, operation: impl FnOnce() -> T) -> T {
    match duration {
        Some(duration) => {
            let start = Instant::now();
            let result = operation();
            *duration += start.elapsed();
            result
        }
        None => operation(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rolling_capture_keeps_latest_samples_and_exports_typed_rows() {
        let now = Instant::now();
        let millis = Duration::from_millis;
        let mut capture = Capture::new(NonZeroUsize::new(4).unwrap(), now);
        for (index, duration) in [5, 1, 3, 9].into_iter().enumerate() {
            capture.record(
                now + millis(index as u64),
                Sample::Update(UpdateSample {
                    total: millis(duration),
                    fixed_steps: 1,
                    transforms_updated: 2,
                    ..UpdateSample::default()
                }),
            );
        }
        capture.record(
            now + millis(5),
            Sample::Draw(DrawSample {
                render: millis(7),
                ..DrawSample::default()
            }),
        );
        let update = capture.distribution(Metric::Update, millis(3));
        assert_eq!(update.samples, 3);
        assert_eq!(update.median, millis(3));
        assert_eq!(update.p95, millis(9));
        assert_eq!(update.over_budget, 1);
        assert_eq!(
            capture.distribution(Metric::Render, millis(8)).median,
            millis(7)
        );
        assert_eq!(
            capture
                .distribution(Metric::RedrawInterval, millis(8))
                .samples,
            0
        );
        assert_eq!(capture.work().fixed_steps, 3);
        assert_eq!(capture.work().transforms_updated, 6);
        let mut csv = Vec::new();
        capture.write_csv(&mut csv).unwrap();
        let text = String::from_utf8(csv).unwrap();
        let lines: Vec<_> = text.lines().collect();
        assert_eq!(lines.len(), 5);
        assert!(lines.iter().all(|line| line.split(',').count() == 14));
        assert!(lines[1].starts_with("2,1000000,update,1000000,"));
        assert!(lines[4].starts_with("5,5000000,draw,,,,,,7000000,"));
    }
}
