use engine_scene::SceneObject;

use crate::editor::Field;

use super::ui::{Canvas, Rect, Theme};

#[derive(Clone, Copy)]
pub struct FieldSpec {
    pub field: Field,
    pub label: &'static str,
}

const POSITIONS: [FieldSpec; 2] = [
    FieldSpec {
        field: Field::PositionX,
        label: "Position X",
    },
    FieldSpec {
        field: Field::PositionY,
        label: "Position Y",
    },
];

pub struct Draft {
    pub field: Field,
    pub text: String,
    caret: usize,
    all_selected: bool,
    pub invalid: bool,
}

impl Draft {
    pub fn new(field: Field, text: String) -> Self {
        Self {
            field,
            caret: text.len(),
            text,
            all_selected: true,
            invalid: false,
        }
    }

    pub fn insert(&mut self, text: &str) {
        let incoming: String = text
            .chars()
            .filter(|c| "0123456789.+-eE".contains(*c))
            .collect();
        if incoming.is_empty() {
            return;
        }
        self.clear_selection();
        self.text.insert_str(self.caret, &incoming);
        self.caret += incoming.len();
        self.invalid = false;
    }

    pub fn select_all(&mut self) {
        self.all_selected = true;
    }

    fn clear_selection(&mut self) -> bool {
        if self.all_selected {
            self.text.clear();
            self.caret = 0;
            self.all_selected = false;
            true
        } else {
            false
        }
    }

    pub fn delete(&mut self, backwards: bool) {
        if !self.clear_selection() {
            if backwards && self.caret > 0 {
                self.caret -= 1;
                self.text.remove(self.caret);
            } else if !backwards && self.caret < self.text.len() {
                self.text.remove(self.caret);
            }
        }
        self.invalid = false;
    }

    pub fn move_caret(&mut self, requested: usize) {
        self.caret = requested.min(self.text.len());
        self.all_selected = false;
    }

    pub fn caret(&self) -> usize {
        self.caret
    }
}

fn fields<'a>(
    object: &'a SceneObject,
    custom: &'a [FieldSpec],
) -> impl Iterator<Item = (FieldSpec, String)> + 'a {
    POSITIONS
        .into_iter()
        .chain(custom.iter().copied())
        .filter_map(|spec| Some((spec, spec.field.value(object)?)))
}

fn field_rect(index: usize, width: i32, scale: i32) -> Rect {
    Rect::new(
        14 * scale,
        (125 + index as i32 * 61) * scale,
        width - 28 * scale,
        31 * scale,
    )
}

pub fn field_at(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    object: &SceneObject,
    custom: &[FieldSpec],
) -> Option<(Field, String)> {
    let local = bounds.local(point)?;
    for (index, (spec, value)) in fields(object, custom).enumerate() {
        if field_rect(index, bounds.width, scale)
            .local(local)
            .is_some()
        {
            return Some((spec.field, value));
        }
    }
    None
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    object: Option<&SceneObject>,
    custom: &[FieldSpec],
    draft: Option<&Draft>,
    scale: i32,
    theme: &Theme,
) {
    canvas.fill(theme.panel);
    canvas.rect(0, 0, 1, canvas.height, theme.border);
    canvas.text(14 * scale, 17 * scale, "INSPECTOR", scale, theme.muted);
    let Some(object) = object else {
        canvas.text(14 * scale, 56 * scale, "Select an object", scale, theme.ink);
        return;
    };
    canvas.text(14 * scale, 49 * scale, &object.name, 2 * scale, theme.ink);
    canvas.text(14 * scale, 76 * scale, &object.id, scale, theme.muted);
    canvas.rect(
        14 * scale,
        97 * scale,
        canvas.width - 28 * scale,
        1,
        theme.border,
    );
    for (index, (spec, value)) in fields(object, custom).enumerate() {
        let bounds = field_rect(index, canvas.width, scale);
        canvas.text(
            bounds.x,
            bounds.y - 14 * scale,
            spec.label,
            scale,
            theme.muted,
        );
        let focused = draft.filter(|draft| draft.field == spec.field);
        let border = match focused {
            Some(draft) if draft.invalid => theme.error,
            Some(_) => theme.accent,
            None => theme.border,
        };
        canvas.rect(
            bounds.x,
            bounds.y,
            bounds.width,
            bounds.height,
            theme.surface,
        );
        canvas.outline(bounds.x, bounds.y, bounds.width, bounds.height, border);
        let cell = 8 * scale;
        let capacity = ((bounds.width - 19 * scale) / cell).max(0) as usize;
        let text = focused.map_or(value.as_str(), |draft| draft.text.as_str());
        let offset = focused.map_or(0, |draft| draft.caret.saturating_sub(capacity));
        let visible: String = text.chars().skip(offset).take(capacity).collect();
        let x = bounds.x + 9 * scale;
        let y = bounds.y + 12 * scale;
        if let Some(draft) = focused {
            if draft.all_selected {
                canvas.rect(
                    x - 2,
                    y - 4 * scale,
                    visible.len() as i32 * cell + 4,
                    16 * scale,
                    theme.border,
                );
            } else {
                let caret = (draft.caret - offset).min(capacity) as i32;
                canvas.rect(
                    x + caret * cell,
                    y - 4 * scale,
                    scale,
                    16 * scale,
                    theme.accent,
                );
            }
        }
        canvas.text(x, y, &visible, scale, theme.ink);
    }
}
