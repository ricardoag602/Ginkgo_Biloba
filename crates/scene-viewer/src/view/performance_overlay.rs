use crate::diagnostics::Report;

use super::ui::{Canvas, Theme};

pub fn draw(canvas: &mut Canvas<'_>, report: &Report, scale: i32, theme: &Theme) {
    let margin = 12 * scale;
    let width = (292 * scale).min(canvas.width - 2 * margin);
    let height = 172 * scale;
    if width < 96 * scale || canvas.height < height + margin {
        return;
    }
    let x = canvas.width - width - margin;
    let y = canvas.height - height - margin;
    let left = x + 8 * scale;
    canvas.rect(x, y, width, height, theme.chrome);
    canvas.outline(x, y, width, height, theme.border);
    canvas.text(left, y + 10 * scale, "PERFORMANCE", scale, theme.ink);
    if report.work.updates == 0 {
        canvas.text(
            left,
            y + 28 * scale,
            "Collecting Play samples...",
            scale,
            theme.muted,
        );
        return;
    }
    canvas.text(
        left,
        y + 27 * scale,
        "Stage             p95 us",
        scale,
        theme.muted,
    );
    for (index, (label, timing)) in [
        "Update",
        "Scripts",
        "Transforms",
        "Collision",
        "Viewport sync",
        "Draw",
        "Present",
    ]
    .into_iter()
    .zip(report.stages)
    .enumerate()
    {
        let line = if timing.samples == 0 {
            format!("{label:<15}      -")
        } else {
            format!("{label:<15} {:>7.1}", timing.p95.as_secs_f64() * 1e6)
        };
        let color = if timing.over_budget == 0 {
            theme.ink
        } else {
            theme.error
        };
        canvas.text(
            left,
            y + (41 + 13 * index as i32) * scale,
            &line,
            scale,
            color,
        );
    }
    let work = report.work;
    let per_step = work.transforms_updated as f64 / work.fixed_steps.max(1) as f64;
    let dropped = (work.discarded.as_secs_f64() * 1e3).round();
    canvas.text(
        left,
        y + 139 * scale,
        &format!("Transforms/step {per_step:.1}"),
        scale,
        theme.muted,
    );
    canvas.text(
        left,
        y + 154 * scale,
        &format!("Skipped sim time {dropped:.0} ms"),
        scale,
        if work.discarded.is_zero() {
            theme.muted
        } else {
            theme.error
        },
    );
}
