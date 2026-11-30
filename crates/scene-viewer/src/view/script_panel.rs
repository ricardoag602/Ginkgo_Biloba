use engine_scene::SceneObject;
use engine_script::ScriptAttachment;

use super::inspector::Draft;
use super::script_properties;
pub use super::script_properties::{Settings, input_hint};
use super::ui::{Canvas, Rect, Theme, button};

const LIST_Y: i32 = 154;
const ROW_HEIGHT: i32 = 30;

pub enum Panel {
    Attached { offset: usize },
    Picker { files: Vec<String>, offset: usize },
    Settings(Settings),
}

impl Panel {
    pub fn scroll(&mut self, offset: isize, bounds: Rect, scale: i32, object: &SceneObject) {
        let (count, current) = match self {
            Self::Attached { offset } => (
                ScriptAttachment::on(object).map_or(0, |entries| entries.len()),
                offset,
            ),
            Self::Picker { files, offset } => (files.len(), offset),
            Self::Settings(settings) => return settings.scroll(offset, bounds, scale, object),
        };
        let max = count.saturating_sub(visible_rows(bounds.height, scale).max(1));
        *current = current.saturating_add_signed(offset).min(max);
    }
}

pub enum Command {
    Toggle,
    Browse,
    Back,
    EnterPath,
    Attach(usize),
    Remove(usize),
    Inspect(usize),
    EditProperty(usize),
    ResetProperty(usize),
}

fn toggle(width: i32, scale: i32) -> Rect {
    Rect::new(width - 112 * scale, 73 * scale, 98 * scale, 24 * scale)
}

fn right_button(width: i32, scale: i32) -> Rect {
    Rect::new(width - 110 * scale, 109 * scale, 96 * scale, 30 * scale)
}

pub(super) fn back_button(scale: i32) -> Rect {
    Rect::new(14 * scale, 109 * scale, 61 * scale, 30 * scale)
}

fn visible_rows(height: i32, scale: i32) -> usize {
    ((height / scale - LIST_Y).max(0) / ROW_HEIGHT) as usize
}

fn row(width: i32, scale: i32, index: usize) -> Rect {
    Rect::new(
        14 * scale,
        (LIST_Y + index as i32 * ROW_HEIGHT) * scale,
        width - 28 * scale,
        26 * scale,
    )
}

fn remove_button(row: Rect, scale: i32) -> Rect {
    Rect::new(
        row.x + row.width - 58 * scale,
        row.y,
        58 * scale,
        row.height,
    )
}

pub fn contains_body(bounds: Rect, scale: i32, point: [f64; 2]) -> bool {
    bounds
        .local(point)
        .is_some_and(|[_, y]| y >= f64::from(98 * scale))
}

pub fn hit(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    panel: Option<&Panel>,
    object: &SceneObject,
) -> Option<Command> {
    let point = bounds.local(point)?;
    if toggle(bounds.width, scale).local(point).is_some() {
        return Some(Command::Toggle);
    }
    let right = right_button(bounds.width, scale).local(point).is_some();
    let count = visible_rows(bounds.height, scale);
    match panel? {
        Panel::Attached { offset } => {
            if right {
                return Some(Command::Browse);
            }
            let attached = ScriptAttachment::on(object).ok()?;
            (0..count.min(attached.len().saturating_sub(*offset))).find_map(|index| {
                let bounds = row(bounds.width, scale, index);
                bounds.local(point)?;
                Some(if remove_button(bounds, scale).local(point).is_some() {
                    Command::Remove(index + offset)
                } else {
                    Command::Inspect(index + offset)
                })
            })
        }
        Panel::Picker { files, offset } => {
            if back_button(scale).local(point).is_some() {
                return Some(Command::Back);
            }
            if right {
                return Some(Command::EnterPath);
            }
            (0..count.min(files.len().saturating_sub(*offset))).find_map(|index| {
                row(bounds.width, scale, index)
                    .local(point)
                    .map(|_| Command::Attach(index + offset))
            })
        }
        Panel::Settings(settings) => {
            if back_button(scale).local(point).is_some() {
                return Some(Command::Back);
            }
            script_properties::hit(bounds, scale, point, settings, object)
        }
    }
}

pub(super) fn draw_toggle(
    canvas: &mut Canvas<'_>,
    panel: Option<&Panel>,
    editable: bool,
    scale: i32,
    theme: &Theme,
) {
    let label = if panel.is_some() {
        "Properties"
    } else {
        "Scripts"
    };
    button(
        canvas,
        toggle(canvas.width, scale),
        label,
        scale,
        if editable { theme.ink } else { theme.muted },
        theme,
    );
}

pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    panel: &Panel,
    object: &SceneObject,
    draft: Option<&Draft>,
    scale: i32,
    theme: &Theme,
) {
    let count = visible_rows(canvas.height, scale);
    let right = right_button(canvas.width, scale);
    match panel {
        Panel::Attached { offset } => {
            canvas.text(14 * scale, 120 * scale, "ATTACHED", scale, theme.muted);
            button(canvas, right, "+ Attach", scale, theme.accent, theme);
            match ScriptAttachment::on(object) {
                Ok(attached) if attached.is_empty() => canvas.text(
                    14 * scale,
                    LIST_Y * scale,
                    "No scripts attached",
                    scale,
                    theme.muted,
                ),
                Ok(attached) => {
                    for (index, script) in attached.iter().skip(*offset).take(count).enumerate() {
                        let bounds = row(canvas.width, scale, index);
                        let remove = remove_button(bounds, scale);
                        let path = Rect::new(
                            bounds.x,
                            bounds.y,
                            bounds.width - remove.width - 4 * scale,
                            bounds.height,
                        );
                        path_row(canvas, path, &script.file, scale, theme);
                        button(canvas, remove, "Remove", scale, theme.muted, theme);
                    }
                }
                Err(_) => canvas.text(
                    14 * scale,
                    LIST_Y * scale,
                    "Invalid script attachments",
                    scale,
                    theme.error,
                ),
            }
        }
        Panel::Picker { files, offset } => {
            button(canvas, back_button(scale), "Back", scale, theme.ink, theme);
            button(canvas, right, "Enter Path", scale, theme.ink, theme);
            if files.is_empty() {
                canvas.text(
                    14 * scale,
                    LIST_Y * scale,
                    "No new files in scripts/",
                    scale,
                    theme.muted,
                );
            }
            for (index, file) in files.iter().skip(*offset).take(count).enumerate() {
                path_row(canvas, row(canvas.width, scale, index), file, scale, theme);
            }
        }
        Panel::Settings(settings) => {
            script_properties::draw(canvas, settings, object, draft, scale, theme)
        }
    }
}

fn path_row(canvas: &mut Canvas<'_>, bounds: Rect, file: &str, scale: i32, theme: &Theme) {
    canvas.rect(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        theme.surface,
    );
    canvas.outline(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        theme.border,
    );
    let capacity = ((bounds.width - 12 * scale) / (8 * scale)).max(0) as usize;
    if capacity == 0 {
        return;
    }
    let len = file.chars().count();
    let label = if len > capacity && capacity >= 4 {
        let suffix: String = file.chars().skip(len - capacity + 3).collect();
        format!("...{suffix}")
    } else {
        file.chars().take(capacity).collect()
    };
    canvas.text(
        bounds.x + 6 * scale,
        bounds.y + 9 * scale,
        &label,
        scale,
        theme.ink,
    );
}
