use engine_2d::CameraProjection;
use ginkgo_game::encounter::{AttackCue, Encounter, Health};

use super::ui::{Canvas, Theme};
use super::viewport::draw_bounds;

pub fn draw(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    encounter: &Encounter,
    scale: i32,
    theme: &Theme,
) {
    for (bounds, cue) in encounter.cues() {
        let (thickness, color) = match cue {
            AttackCue::Windup => (2 * scale, theme.accent),
            AttackCue::Impact => (4 * scale, theme.error),
            AttackCue::Interrupted => (4 * scale, theme.success),
        };
        draw_bounds(canvas, projection, bounds, thickness, color);
    }
    for (bounds, health) in encounter.enemies() {
        let [left, top] = bounds.corners()[0].map(f64::from);
        let right = f64::from(bounds.corners()[1][0]);
        let [x, y] = projection.world_to_screen([(left + right) * 0.5, top]);
        if !x.is_finite()
            || !y.is_finite()
            || x < 0.0
            || x >= f64::from(canvas.width)
            || y < 0.0
            || y >= f64::from(canvas.height)
        {
            continue;
        }
        let x = x.round() as i32;
        let y = y.round() as i32;
        if health.current == 0 {
            canvas.text(
                (x - 32 * scale).max(0),
                y - 16 * scale,
                "Defeated",
                scale,
                theme.muted,
            );
        } else {
            let width = 42 * scale;
            let filled =
                (i64::from(width) * i64::from(health.current) / i64::from(health.max)) as i32;
            canvas.rect(
                x - width / 2,
                y - 10 * scale,
                width,
                5 * scale,
                theme.surface,
            );
            canvas.rect(
                x - width / 2,
                y - 10 * scale,
                filled,
                5 * scale,
                theme.error,
            );
        }
    }
    if let Some(health) = encounter.health() {
        draw_health(canvas, health, scale, theme);
    }
}

fn draw_health(canvas: &mut Canvas<'_>, health: Health, scale: i32, theme: &Theme) {
    let margin = 14 * scale;
    let width = (180 * scale).min(canvas.width - 2 * margin);
    if width <= 16 * scale {
        return;
    }
    let x = margin + 8 * scale;
    canvas.rect(margin, margin, width, 38 * scale, theme.chrome);
    canvas.outline(margin, margin, width, 38 * scale, theme.border);
    let label = format!("HP {}/{}", health.current, health.max);
    canvas.text(x, margin + 7 * scale, &label, scale, theme.ink);
    let bar = width - 16 * scale;
    let filled = (i64::from(bar) * i64::from(health.current) / i64::from(health.max)) as i32;
    let color = if health.current <= health.max / 3 {
        theme.error
    } else {
        theme.accent
    };
    canvas.rect(x, margin + 23 * scale, bar, 8 * scale, theme.surface);
    canvas.rect(x, margin + 23 * scale, filled, 8 * scale, color);
    if health.current == 0 {
        canvas.text(
            margin,
            margin + 46 * scale,
            "Downed. Stop and Play to retry.",
            scale,
            theme.error,
        );
    }
}
