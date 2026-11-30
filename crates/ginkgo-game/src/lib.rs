//! Ginkgo Biloba game rules and runtime.

pub mod encounter;
pub mod melee;
pub mod play;
mod rooms;
mod world_collision;

use std::time::Duration;

use engine_2d::Aabb;
use engine_rhythm::{BeatGrid, BeatMatch, TimingGrade, TimingWindows};
use engine_scene::ObjectReference;

pub const PREFAB_REFERENCES: &[ObjectReference<'static>] = &[ObjectReference {
    component: encounter::CYPRESS_COMPONENT,
    path: "/attack_hitbox",
}];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CombatMode {
    Baseline,
    BeatInterrupt,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShotOutcome {
    pub beat: BeatMatch,
    pub grade: TimingGrade,
    pub hit: bool,
    pub interrupted: bool,
}

/// The cypress windup experiment shared by both combat variants.
#[derive(Debug)]
pub struct CypressTrial {
    mode: CombatMode,
    hitbox: Aabb,
    windup_remaining: Duration,
    beat_grid: BeatGrid,
    windows: TimingWindows,
}

impl CypressTrial {
    pub fn new(
        mode: CombatMode,
        hitbox: Aabb,
        windup: Duration,
        beat_grid: BeatGrid,
        windows: TimingWindows,
    ) -> Self {
        Self {
            mode,
            hitbox,
            windup_remaining: windup,
            beat_grid,
            windows,
        }
    }

    /// Advances the windup. Returns true on the update that releases the swing.
    pub fn advance(&mut self, elapsed: Duration) -> bool {
        let winding_up = !self.windup_remaining.is_zero();
        self.windup_remaining = self.windup_remaining.saturating_sub(elapsed);
        winding_up && self.windup_remaining.is_zero()
    }

    /// Evaluates a shot path using the song position at the time the player fired.
    pub fn fire(&mut self, start: [f32; 2], end: [f32; 2], song_position: Duration) -> ShotOutcome {
        let beat = self.beat_grid.nearest_beat(song_position);
        let grade = self.windows.grade(beat.error);
        let hit = self.hitbox.intersects_segment(start, end);
        let interrupted = self.mode == CombatMode::BeatInterrupt
            && hit
            && grade != TimingGrade::OffBeat
            && !self.windup_remaining.is_zero();
        if interrupted {
            self.windup_remaining = Duration::ZERO;
        }
        ShotOutcome {
            beat,
            grade,
            hit,
            interrupted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trial(mode: CombatMode) -> CypressTrial {
        CypressTrial::new(
            mode,
            Aabb::new([-1.0, -1.0], [1.0, 1.0]).unwrap(),
            Duration::from_millis(500),
            BeatGrid::new(120_000, Duration::ZERO).unwrap(),
            TimingWindows::new(Duration::from_millis(40), Duration::from_millis(100)).unwrap(),
        )
    }

    #[test]
    fn the_same_on_beat_hit_interrupts_only_in_the_rhythm_variant() {
        let mut baseline = trial(CombatMode::Baseline);
        let mut rhythm = trial(CombatMode::BeatInterrupt);
        let fire_time = Duration::from_millis(500);
        let start = [-5.0, 0.0];
        let end = [5.0, 0.0];

        let baseline_shot = baseline.fire(start, end, fire_time);
        let rhythm_shot = rhythm.fire(start, end, fire_time);
        assert!(baseline_shot.hit && rhythm_shot.hit);
        assert_eq!(baseline_shot.grade, rhythm_shot.grade);
        assert!(!baseline_shot.interrupted && rhythm_shot.interrupted);
        assert!(baseline.advance(Duration::from_secs(1)));
        assert!(!rhythm.advance(Duration::from_secs(1)));
        assert!(!rhythm.fire(start, end, fire_time).interrupted);
    }

    #[test]
    fn misses_and_off_beat_hits_leave_the_windup_active() {
        let mut rhythm = trial(CombatMode::BeatInterrupt);
        let miss = rhythm.fire([-5.0, 3.0], [5.0, 3.0], Duration::ZERO);
        let off_beat_hit = rhythm.fire([-5.0, 0.0], [5.0, 0.0], Duration::from_millis(250));

        assert!(!miss.hit && !miss.interrupted);
        assert!(off_beat_hit.hit && !off_beat_hit.interrupted);
        assert!(rhythm.advance(Duration::from_millis(500)));
        assert!(!rhythm.advance(Duration::from_millis(500)));
        assert!(
            !rhythm
                .fire([-5.0, 0.0], [5.0, 0.0], Duration::ZERO)
                .interrupted
        );
    }
}
