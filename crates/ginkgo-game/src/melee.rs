//! Dash and sweeping slash state for the player.

use std::f64::consts::{FRAC_PI_2, PI};
use std::time::Duration;

use engine_2d::Aabb;
use engine_rhythm::{BeatGrid, TimingGrade, TimingWindows};

const DASH_TIME: Duration = Duration::from_millis(150);
const DASH_COOLDOWN: Duration = Duration::from_millis(400);
const COMBO_WINDOW: Duration = Duration::from_millis(400);
const SWEEP_TIME: Duration = Duration::from_millis(180);
const SLASH_COOLDOWN: Duration = Duration::from_millis(330);
const FEEDBACK_TIME: Duration = Duration::from_millis(700);
const DASH_STANDOFF: f64 = 1.6;
pub(crate) const REACH: f64 = 3.2;

pub fn beat_grid() -> BeatGrid {
    BeatGrid::new(120_000, Duration::from_millis(350)).unwrap()
}

pub(crate) fn grade(song_position: Option<Duration>) -> Option<TimingGrade> {
    let beat = beat_grid().nearest_beat(song_position?);
    let windows =
        TimingWindows::new(Duration::from_millis(40), Duration::from_millis(100)).unwrap();
    Some(windows.grade(beat.error))
}

pub(crate) fn windup_fits_next_beat(windup: Duration, song_position: Option<Duration>) -> bool {
    let Some(position) = song_position else {
        return true;
    };
    if windup < Duration::from_millis(80) {
        return true;
    }
    let grid = beat_grid();
    let next = grid.phase(position).map_or(0, |phase| phase.index + 1);
    let Some(beat) = u64::try_from(next)
        .ok()
        .and_then(|index| grid.beat_position(index))
    else {
        return true;
    };
    let until = beat.saturating_sub(position);
    let earliest = (windup - windup / 4).min(Duration::from_millis(250));
    let latest = (windup / 2).min(Duration::from_millis(150));
    (latest..=earliest).contains(&until)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlashFeedback {
    pub grade: Option<TimingGrade>,
    pub hits: u32,
    pub damage: u32,
    pub interrupted: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SweepArc {
    pub center: [f64; 2],
    pub radius: f64,
    pub start: f64,
    pub progress: f64,
    pub orbit: bool,
}

impl SweepArc {
    pub(crate) fn front(origin: [f64; 2], facing: [f64; 2]) -> Self {
        Self {
            center: origin,
            radius: REACH,
            start: facing[1].atan2(facing[0]) - FRAC_PI_2,
            progress: 0.0,
            orbit: false,
        }
    }

    pub(crate) fn around(origin: [f64; 2], target: [f64; 2]) -> Option<Self> {
        let from_target = difference(origin, target);
        let radius = from_target[0].hypot(from_target[1]);
        (radius > 0.01 && radius <= REACH).then(|| Self {
            center: target,
            radius,
            start: from_target[1].atan2(from_target[0]),
            progress: 0.0,
            orbit: true,
        })
    }

    pub fn point(self, progress: f64) -> [f64; 2] {
        let (sin, cos) = (self.start + PI * progress).sin_cos();
        [
            self.center[0] + self.radius * cos,
            self.center[1] + self.radius * sin,
        ]
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct MeleeView {
    pub arc: Option<SweepArc>,
    pub feedback: Option<SlashFeedback>,
    pub combo_ready: bool,
    pub dashing: bool,
}

#[derive(Default)]
pub(crate) struct Melee {
    dash: Option<Dash>,
    dash_cooldown: Duration,
    combo: Duration,
    pending: Option<SlashRequest>,
    arc: Option<SweepArc>,
    arc_time: Duration,
    slash_cooldown: Duration,
    feedback: Option<SlashFeedback>,
    feedback_remaining: Duration,
}

struct Dash {
    direction: [f64; 2],
    target: Option<[f64; 2]>,
    remaining: Duration,
}

#[derive(Clone, Copy)]
pub(crate) struct SlashRequest {
    pub aim: [f64; 2],
    pub grade: Option<TimingGrade>,
}

pub(crate) enum Motion {
    Walk,
    Dash {
        direction: [f64; 2],
        limit: Option<f64>,
    },
    Sweep([f64; 2]),
}

impl Melee {
    pub(crate) fn view(&self) -> MeleeView {
        MeleeView {
            arc: self.arc,
            feedback: self.feedback,
            combo_ready: !self.combo.is_zero(),
            dashing: self.dash.is_some(),
        }
    }

    pub(crate) fn dash(&mut self, direction: [f64; 2], target: Option<[f64; 2]>) {
        if !self.dash_cooldown.is_zero() || self.arc.is_some() {
            return;
        }
        self.dash = Some(Dash {
            direction,
            target,
            remaining: DASH_TIME,
        });
        self.dash_cooldown = DASH_COOLDOWN;
        self.combo = Duration::ZERO;
    }

    pub(crate) fn slash(&mut self, request: SlashRequest) {
        if self.slash_cooldown.is_zero() && self.pending.is_none() {
            self.pending = Some(request);
        }
    }

    pub(crate) fn next_slash(&mut self) -> Option<(SlashRequest, bool)> {
        if self.dash.is_some() {
            return None;
        }
        let request = self.pending.take()?;
        let combo = !self.combo.is_zero();
        self.combo = Duration::ZERO;
        Some((request, combo))
    }

    pub(crate) fn show_slash(&mut self, arc: SweepArc, feedback: SlashFeedback) {
        self.arc = Some(arc);
        self.arc_time = Duration::ZERO;
        self.slash_cooldown = SLASH_COOLDOWN;
        self.feedback = Some(feedback);
        self.feedback_remaining = FEEDBACK_TIME;
    }

    pub(crate) fn motion(&mut self, elapsed: Duration, origin: [f64; 2]) -> Motion {
        self.dash_cooldown = self.dash_cooldown.saturating_sub(elapsed);
        self.slash_cooldown = self.slash_cooldown.saturating_sub(elapsed);
        self.combo = self.combo.saturating_sub(elapsed);
        self.feedback_remaining = self.feedback_remaining.saturating_sub(elapsed);
        if self.feedback_remaining.is_zero() {
            self.feedback = None;
        }
        if let Some(mut dash) = self.dash.take() {
            dash.remaining = dash.remaining.saturating_sub(elapsed);
            let direction = dash.direction;
            let limit = dash.target.map(|target| {
                let delta = difference(target, origin);
                (dot(delta, direction) - DASH_STANDOFF).max(0.0)
            });
            if dash.remaining.is_zero() {
                self.combo = COMBO_WINDOW;
            } else {
                self.dash = Some(dash);
            }
            return Motion::Dash { direction, limit };
        }
        if self.arc_time >= SWEEP_TIME {
            self.arc = None;
        }
        if let Some(arc) = &mut self.arc {
            self.arc_time = (self.arc_time + elapsed).min(SWEEP_TIME);
            arc.progress = self.arc_time.as_secs_f64() / SWEEP_TIME.as_secs_f64();
            if arc.orbit {
                return Motion::Sweep(arc.point(arc.progress));
            }
        }
        Motion::Walk
    }

    pub(crate) fn cancel(&mut self) {
        *self = Self::default();
    }
}

pub(crate) fn difference(to: [f64; 2], from: [f64; 2]) -> [f64; 2] {
    [to[0] - from[0], to[1] - from[1]]
}

pub(crate) fn direction(delta: [f64; 2]) -> Option<[f64; 2]> {
    let length = delta[0].hypot(delta[1]);
    (length > 1e-8 && length.is_finite()).then(|| delta.map(|component| component / length))
}

fn dot(a: [f64; 2], b: [f64; 2]) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

/// The slash covers a radius-limited front half-plane. Test the portion of each box edge
/// in front of the player, including cases where the visible arc only grazes a corner.
pub(crate) fn front_hits(bounds: Aabb, origin: [f64; 2], facing: [f64; 2]) -> bool {
    let point = origin.map(|value| value as f32);
    if bounds.intersects_segment(point, point) {
        return true;
    }
    let corners = bounds
        .corners()
        .map(|corner| difference(corner.map(f64::from), origin));
    corners
        .into_iter()
        .zip(corners.into_iter().cycle().skip(1))
        .any(|(mut a, mut b)| {
            let side_a = dot(a, facing);
            let side_b = dot(b, facing);
            if side_a < 0.0 && side_b < 0.0 {
                return false;
            }
            if side_a < 0.0 || side_b < 0.0 {
                let fraction = side_a / (side_a - side_b);
                let cut = [
                    a[0] + (b[0] - a[0]) * fraction,
                    a[1] + (b[1] - a[1]) * fraction,
                ];
                if side_a < 0.0 {
                    a = cut;
                } else {
                    b = cut;
                }
            }
            let edge = difference(b, a);
            let length_sq = dot(edge, edge);
            let fraction = if length_sq > 0.0 {
                (-dot(a, edge) / length_sq).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let closest = [a[0] + edge[0] * fraction, a[1] + edge[1] * fraction];
            dot(closest, closest) <= REACH * REACH
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forward_sweep_hits_a_grazing_box_but_misses_behind_and_beyond_reach() {
        let forward = [1.0, 0.0];
        let origin = [0.0, 0.0];
        let near_edge = Aabb::new([-0.25, 3.0], [0.25, 3.5]).unwrap();
        let behind = Aabb::new([-2.0, -0.5], [-1.0, 0.5]).unwrap();
        let distant = Aabb::new([3.3, -0.5], [4.0, 0.5]).unwrap();
        assert!(front_hits(near_edge, origin, forward));
        assert!(!front_hits(behind, origin, forward));
        assert!(!front_hits(distant, origin, forward));
    }
}
