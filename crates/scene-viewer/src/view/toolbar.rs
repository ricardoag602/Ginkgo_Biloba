use super::Mode;
use super::ui::{Canvas, Rect, Theme};

#[derive(Clone, Copy)]
pub enum Command {
    View(Mode),
    Undo,
    Redo,
    SaveCopy,
}

pub struct State {
    pub mode: Mode,
    pub dirty: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

fn buttons(width: i32, scale: i32) -> impl Iterator<Item = (Rect, &'static str, Command)> {
    let mut right = width - 14 * scale;
    [
        (103, "Save Copy", Command::SaveCopy),
        (64, "Redo", Command::Redo),
        (64, "Undo", Command::Undo),
        (70, "Game", Command::View(Mode::Game)),
        (70, "Scene", Command::View(Mode::Scene)),
    ]
    .into_iter()
    .map(move |(width, label, command)| {
        let left = right - width * scale;
        let bounds = Rect::new(left, 14 * scale, width * scale, 30 * scale);
        right = left - 9 * scale;
        (bounds, label, command)
    })
}

pub fn hit(bounds: Rect, scale: i32, point: [f64; 2]) -> Option<Command> {
    let local = bounds.local(point)?;
    buttons(bounds.width, scale)
        .find_map(|(bounds, _, command)| bounds.local(local).map(|_| command))
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    name: &str,
    file: &str,
    state: State,
    scale: i32,
    theme: &Theme,
) {
    canvas.fill(theme.chrome);
    canvas.rect(0, canvas.height - 1, canvas.width, 1, theme.border);
    let controls_left = buttons(canvas.width, scale)
        .last()
        .map_or(canvas.width, |(bounds, _, _)| bounds.x);
    let title_width = (controls_left - 30 * scale).max(0);
    let title_size = if name.chars().count() <= (title_width / (16 * scale)) as usize {
        2 * scale
    } else {
        scale
    };
    let title: String = name
        .chars()
        .take((title_width / (8 * title_size)) as usize)
        .collect();
    canvas.text(15 * scale, 12 * scale, &title, title_size, theme.ink);
    let file = if state.dirty {
        format!("{file}  *")
    } else {
        file.to_owned()
    };
    let file: String = file
        .chars()
        .take((title_width / (8 * scale)) as usize)
        .collect();
    canvas.text(15 * scale, 35 * scale, &file, scale, theme.muted);
    for (bounds, label, command) in buttons(canvas.width, scale) {
        let (fill, ink) = match command {
            Command::View(view) if view == state.mode => (theme.surface, theme.accent),
            Command::SaveCopy => (theme.accent, theme.chrome),
            Command::Undo if !state.can_undo => (theme.chrome, theme.muted),
            Command::Redo if !state.can_redo => (theme.chrome, theme.muted),
            _ => (theme.chrome, theme.ink),
        };
        canvas.rect(bounds.x, bounds.y, bounds.width, bounds.height, fill);
        canvas.outline(
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            theme.border,
        );
        canvas.text(
            bounds.x + (bounds.width - label.len() as i32 * 8 * scale) / 2,
            bounds.y + 11 * scale,
            label,
            scale,
            ink,
        );
    }
}
