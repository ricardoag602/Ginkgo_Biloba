use engine_2d::CameraProjection;
use engine_rhythm::{BeatPhase, TimingGrade};
use ginkgo_game::melee::{MeleeView, SweepArc};

use super::ui::{Canvas, Theme};

#[derive(Clone, Copy)]
pub enum Playback {
    Starting,
    Beat(BeatPhase),
    Unavailable,
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    melee: MeleeView,
    playback: Option<Playback>,
    scale: i32,
    theme: &Theme,
) {
    if let Some(arc) = melee.arc {
        let interrupted = melee.feedback.is_some_and(|feedback| feedback.interrupted);
        draw_arc(
            canvas,
            projection,
            arc,
            scale,
            if interrupted {
                theme.success
            } else {
                theme.accent
            },
        );
    }
    if let Some(playback) = playback {
        let width = 104 * scale;
        let (x, y) = if canvas.width >= 330 * scale {
            (canvas.width - width - 16 * scale, 16 * scale)
        } else {
            (14 * scale, 82 * scale)
        };
        let label = match playback {
            Playback::Starting => "Beat loading",
            Playback::Beat(_) => "Beat 120 BPM",
            Playback::Unavailable => "Audio unavailable",
        };
        let x = x.min((canvas.width - label.len() as i32 * 8 * scale).max(0));
        canvas.text(x, y, label, scale, theme.ink);
        if let Playback::Beat(phase) = playback {
            let color = if phase.progress < 0.16 {
                theme.success
            } else {
                theme.accent
            };
            canvas.rect(x, y + 15 * scale, width, 5 * scale, theme.surface);
            canvas.rect(
                x,
                y + 15 * scale,
                (f64::from(width) * (1.0 - phase.progress)).round() as i32,
                5 * scale,
                color,
            );
        }
    }
    let x = 14 * scale;
    if melee.dashing || melee.combo_ready {
        let label = if melee.dashing { "DASH" } else { "COMBO READY" };
        canvas.text(x, 58 * scale, label, scale, theme.success);
    }
    if let Some(feedback) = melee.feedback {
        let grade = match feedback.grade {
            Some(TimingGrade::Perfect) => "PERFECT",
            Some(TimingGrade::OnBeat) => "ON BEAT",
            Some(TimingGrade::OffBeat) => "OFF BEAT",
            None => "SLASH",
        };
        let outcome = if feedback.hits == 0 {
            format!("{grade}  MISS")
        } else if feedback.interrupted {
            format!("{grade}  {} DMG  SLAM INTERRUPTED", feedback.damage)
        } else {
            format!("{grade}  {} DMG", feedback.damage)
        };
        canvas.text(
            x,
            71 * scale,
            &outcome,
            scale,
            if feedback.interrupted {
                theme.success
            } else {
                theme.ink
            },
        );
    }
}

fn draw_arc(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    arc: SweepArc,
    scale: i32,
    color: u32,
) {
    let mut previous = projection.world_to_screen(arc.point(0.0));
    for segment in 1..=24 {
        let progress = (f64::from(segment) / 24.0).min(arc.progress);
        let next = projection.world_to_screen(arc.point(progress));
        canvas.line(previous, next, 3 * scale, color);
        previous = next;
        if progress >= arc.progress {
            break;
        }
    }
    if arc.orbit {
        canvas.line(
            previous,
            projection.world_to_screen(arc.center),
            scale,
            color,
        );
    }
}
