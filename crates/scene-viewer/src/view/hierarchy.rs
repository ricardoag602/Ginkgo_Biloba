use crate::document::Document;

use super::ui::{Canvas, Rect, Theme};

const ROW_HEIGHT: i32 = 30;
const FIRST_ROW: i32 = 44;

fn create_button(width: i32, scale: i32) -> Rect {
    Rect::new(width - 94 * scale, 8 * scale, 80 * scale, 27 * scale)
}

pub fn create_at(bounds: Rect, scale: i32, point: [f64; 2]) -> bool {
    bounds
        .local(point)
        .and_then(|point| create_button(bounds.width, scale).local(point))
        .is_some()
}

pub fn visible_rows(bounds: Rect, scale: i32) -> usize {
    ((bounds.height - FIRST_ROW * scale).max(0) / (ROW_HEIGHT * scale)) as usize
}

pub fn row_at(bounds: Rect, scale: i32, point: [f64; 2], offset: usize) -> Option<usize> {
    let [_, y] = bounds.local(point)?;
    let row = ((y as i32 - FIRST_ROW * scale) as f64 / f64::from(ROW_HEIGHT * scale)).floor();
    (row >= 0.0 && row < visible_rows(bounds, scale) as f64).then(|| offset + row as usize)
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    document: &Document,
    selected_id: Option<&str>,
    offset: usize,
    editable: bool,
    scale: i32,
    theme: &Theme,
) {
    canvas.fill(theme.panel);
    canvas.rect(canvas.width - 1, 0, 1, canvas.height, theme.border);
    canvas.text(14 * scale, 17 * scale, "HIERARCHY", scale, theme.muted);
    let button = create_button(canvas.width, scale);
    canvas.rect(
        button.x,
        button.y,
        button.width,
        button.height,
        theme.surface,
    );
    canvas.outline(
        button.x,
        button.y,
        button.width,
        button.height,
        theme.border,
    );
    canvas.text(
        button.x + 8 * scale,
        button.y + 10 * scale,
        "+ Object",
        scale,
        if editable { theme.ink } else { theme.muted },
    );
    let count = ((canvas.height - FIRST_ROW * scale).max(0) / (ROW_HEIGHT * scale)) as usize;
    for (index, row) in document
        .hierarchy
        .iter()
        .skip(offset)
        .take(count)
        .enumerate()
    {
        let object = &document.scene.objects[row.object_index];
        let y = (FIRST_ROW + index as i32 * ROW_HEIGHT) * scale;
        let selected = selected_id == Some(object.id.as_str());
        if selected {
            canvas.rect(
                6 * scale,
                y,
                canvas.width - 13 * scale,
                27 * scale,
                theme.surface,
            );
            canvas.rect(6 * scale, y, 2 * scale, 27 * scale, theme.accent);
        }
        let indent = (row.depth.min(6) as i32 * 12 + 14) * scale;
        canvas.rect(indent, y + 11 * scale, 5 * scale, 5 * scale, theme.border);
        canvas.text(
            indent + 12 * scale,
            y + 10 * scale,
            &object.name,
            scale,
            if selected { theme.accent } else { theme.ink },
        );
    }
}
