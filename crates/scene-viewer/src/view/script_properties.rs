use std::collections::BTreeMap;

use engine_scene::SceneObject;
use engine_script::{Property, PropertyKind, ScriptAttachment};
use serde_json::Value;

use super::inspector::{Draft, DraftTarget, draw_field};
use super::script_panel::{Command, back_button};
use super::ui::{Canvas, Rect, Theme, button};

const FIRST_ROW: i32 = 154;
const ROW_HEIGHT: i32 = 61;

pub struct Setting {
    pub name: String,
    pub definition: Option<Property>,
}

pub struct Settings {
    pub attachment: usize,
    file: String,
    fields: Vec<Setting>,
    offset: usize,
}

impl Settings {
    pub fn new(
        attachment: usize,
        script: ScriptAttachment,
        schema: BTreeMap<String, Property>,
    ) -> Self {
        let mut fields: BTreeMap<_, _> = schema
            .into_iter()
            .map(|(name, property)| (name, Some(property)))
            .collect();
        for name in script.properties.keys() {
            fields.entry(name.clone()).or_insert(None);
        }
        Self {
            attachment,
            file: script.file,
            fields: fields
                .into_iter()
                .map(|(name, definition)| Setting { name, definition })
                .collect(),
            offset: 0,
        }
    }

    pub fn script(&self, object: &SceneObject) -> Option<ScriptAttachment> {
        ScriptAttachment::on(object)
            .ok()?
            .into_iter()
            .nth(self.attachment)
            .filter(|script| script.file == self.file)
    }

    pub fn field(&self, index: usize) -> Option<&Setting> {
        self.fields.get(index)
    }

    pub fn value(&self, index: usize, object: &SceneObject) -> Option<String> {
        let script = self.script(object)?;
        self.field(index)?.value(&script).map(display_value)
    }

    pub fn scroll(&mut self, delta: isize, bounds: Rect, scale: i32, object: &SceneObject) {
        let max = self.script(object).map_or(0, |script| {
            self.rows(&script)
                .count()
                .saturating_sub(visible_rows(bounds.height, scale))
        });
        self.offset = self.offset.saturating_add_signed(delta).min(max);
    }

    fn rows<'a>(
        &'a self,
        script: &'a ScriptAttachment,
    ) -> impl Iterator<Item = (usize, &'a Setting)> {
        self.fields
            .iter()
            .enumerate()
            .filter(|(_, field)| field.value(script).is_some())
    }

    fn visible<'a>(
        &'a self,
        script: &'a ScriptAttachment,
        height: i32,
        scale: i32,
    ) -> impl Iterator<Item = (usize, &'a Setting)> {
        let count = visible_rows(height, scale);
        let offset = self
            .offset
            .min(self.rows(script).count().saturating_sub(count));
        self.rows(script).skip(offset).take(count)
    }
}

impl Setting {
    fn value<'a>(&'a self, script: &'a ScriptAttachment) -> Option<&'a Value> {
        script
            .properties
            .get(&self.name)
            .or_else(|| self.definition.as_ref().map(|property| &property.default))
    }
}

fn display_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(items) if items.len() == 2 && items.iter().all(Value::is_number) => {
            format!("{}, {}", items[0], items[1])
        }
        _ => value.to_string(),
    }
}

fn visible_rows(height: i32, scale: i32) -> usize {
    ((height / scale - FIRST_ROW).max(0) / ROW_HEIGHT) as usize
}

fn controls(width: i32, scale: i32, index: usize) -> (Rect, Rect) {
    let value = Rect::new(
        14 * scale,
        (FIRST_ROW + index as i32 * ROW_HEIGHT + 20) * scale,
        width - 90 * scale,
        30 * scale,
    );
    let reset = Rect::new(width - 71 * scale, value.y, 57 * scale, value.height);
    (value, reset)
}

pub(super) fn hit(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    settings: &Settings,
    object: &SceneObject,
) -> Option<Command> {
    let script = settings.script(object)?;
    settings
        .visible(&script, bounds.height, scale)
        .enumerate()
        .find_map(|(row, (index, field))| {
            let (value, reset) = controls(bounds.width, scale, row);
            if reset.local(point).is_some() && script.properties.contains_key(&field.name) {
                Some(Command::ResetProperty(index))
            } else if value.local(point).is_some() && field.definition.is_some() {
                Some(Command::EditProperty(index))
            } else {
                None
            }
        })
}

pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    settings: &Settings,
    object: &SceneObject,
    draft: Option<&Draft>,
    scale: i32,
    theme: &Theme,
) {
    button(canvas, back_button(scale), "Back", scale, theme.ink, theme);
    canvas.text(
        86 * scale,
        120 * scale,
        settings
            .file
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(&settings.file),
        scale,
        theme.ink,
    );
    let Some(script) = settings.script(object) else {
        return;
    };
    if settings.rows(&script).next().is_none() {
        canvas.text(
            14 * scale,
            FIRST_ROW * scale,
            "No script properties",
            scale,
            theme.muted,
        );
    }
    for (row, (index, field)) in settings.visible(&script, canvas.height, scale).enumerate() {
        let (value, reset) = controls(canvas.width, scale, row);
        let overridden = script.properties.contains_key(&field.name);
        let status = if field.definition.is_none() {
            "Undeclared"
        } else if overridden {
            "Override"
        } else {
            "Default"
        };
        let label_y = value.y - 15 * scale;
        let status_x = (canvas.width - (status.len() as i32 * 8 + 14) * scale).max(14 * scale);
        let capacity = ((status_x - value.x - 8 * scale) / (8 * scale)).max(0) as usize;
        let label: String = field.name.chars().take(capacity).collect();
        canvas.text(value.x, label_y, &label, scale, theme.muted);
        canvas.text(
            status_x,
            label_y,
            status,
            scale,
            if overridden {
                theme.accent
            } else {
                theme.muted
            },
        );
        let text = field.value(&script).map_or_else(String::new, display_value);
        let draft = draft.filter(|draft| draft.target == DraftTarget::ScriptProperty(index));
        draw_field(canvas, value, &text, draft, scale, theme);
        button(
            canvas,
            reset,
            "Reset",
            scale,
            if overridden { theme.ink } else { theme.muted },
            theme,
        );
    }
}

pub fn input_hint(kind: PropertyKind) -> &'static str {
    match kind {
        PropertyKind::Number => "Enter a number   |   Esc to cancel",
        PropertyKind::Integer => "Enter a whole number   |   Esc to cancel",
        PropertyKind::Vec2 => "Enter x, y   |   Esc to cancel",
        PropertyKind::Texture | PropertyKind::Sound => {
            "Enter a project-relative path   |   Esc to cancel"
        }
    }
}
