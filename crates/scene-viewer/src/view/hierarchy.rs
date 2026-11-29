use crate::document::Document;

use super::ui::{Canvas, Rect, Theme};

const ROW_HEIGHT: i32 = 30;
const FIRST_ROW: i32 = 44;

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
    scale: i32,
    theme: &Theme,
) {
    canvas.fill(theme.panel);
    canvas.rect(canvas.width - 1, 0, 1, canvas.height, theme.border);
    canvas.text(14 * scale, 17 * scale, "HIERARCHY", scale, theme.muted);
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
