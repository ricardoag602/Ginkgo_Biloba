use engine_scene::{BOX_COLLIDER_2D_COMPONENT, BoxCollider2D, DOORWAY_2D_COMPONENT, SceneObject};

use crate::editor::{Action, Field};

use super::render_layer;
pub use super::render_layer::{LayerCommand, LayerMenu};
use super::script_panel;
use super::ui::{Canvas, Rect, Theme, button};

#[derive(Clone, Copy)]
pub struct FieldSpec {
    pub field: Field,
    pub label: &'static str,
}

pub struct Controls<'a> {
    pub layer: LayerMenu<'a>,
    pub scripts: Option<&'a script_panel::Panel>,
}

pub fn layer_at(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    object: Option<&SceneObject>,
    menu: LayerMenu<'_>,
) -> Option<LayerCommand> {
    let selectable = render_layer::assigned(object, menu.layers).is_some();
    render_layer::hit(bounds, scale, point, menu, selectable)
}

pub fn layer_scroll_limit(bounds: Rect, scale: i32, count: usize) -> usize {
    count.saturating_sub(render_layer::visible_rows(bounds.height, scale).max(1))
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

const HITBOX_FIELDS: [FieldSpec; 2] = [
    FieldSpec {
        field: Field::ColliderWidth,
        label: "Hitbox Width",
    },
    FieldSpec {
        field: Field::ColliderHeight,
        label: "Hitbox Height",
    },
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DraftTarget {
    Object(Field),
    NewLayer,
    NewScene,
    NewPrefab,
    AttachScript,
    ScriptProperty(usize),
    TileField(super::tilemap::Field),
}

pub struct Draft {
    pub target: DraftTarget,
    pub text: String,
    caret: usize,
    all_selected: bool,
    pub invalid: bool,
    original: Option<String>,
}

impl Draft {
    pub fn new(field: Field, text: String) -> Self {
        Self::for_target(DraftTarget::Object(field), text)
    }

    pub fn new_layer() -> Self {
        Self::for_target(DraftTarget::NewLayer, String::new())
    }

    pub fn new_scene() -> Self {
        Self::for_target(DraftTarget::NewScene, String::new())
    }

    pub fn new_prefab(name: String) -> Self {
        Self::for_target(DraftTarget::NewPrefab, name)
    }

    pub fn attach_script() -> Self {
        Self::for_target(DraftTarget::AttachScript, String::new())
    }

    pub fn script_property(index: usize, text: String) -> Self {
        let original = Some(text.clone());
        Self {
            original,
            ..Self::for_target(DraftTarget::ScriptProperty(index), text)
        }
    }

    pub fn tile_field(field: super::tilemap::Field, text: String) -> Self {
        let original = Some(text.clone());
        Self {
            original,
            ..Self::for_target(DraftTarget::TileField(field), text)
        }
    }

    pub fn unchanged(&self) -> bool {
        self.original.as_ref() == Some(&self.text)
    }

    fn for_target(target: DraftTarget, text: String) -> Self {
        Self {
            target,
            caret: text.chars().count(),
            text,
            all_selected: true,
            invalid: false,
            original: None,
        }
    }

    pub fn insert(&mut self, text: &str) {
        let free_text = matches!(
            self.target,
            DraftTarget::Object(Field::Name)
                | DraftTarget::NewLayer
                | DraftTarget::NewScene
                | DraftTarget::NewPrefab
                | DraftTarget::AttachScript
                | DraftTarget::ScriptProperty(_)
                | DraftTarget::TileField(_)
        );
        let incoming: String = text
            .chars()
            .filter(|c| {
                if free_text {
                    !c.is_control()
                } else {
                    "0123456789.+-eE".contains(*c)
                }
            })
            .collect();
        if incoming.is_empty() {
            return;
        }
        self.clear_selection();
        self.text
            .insert_str(self.byte_offset(self.caret), &incoming);
        self.caret += incoming.chars().count();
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
                self.text.remove(self.byte_offset(self.caret));
            } else if !backwards && self.caret < self.text.chars().count() {
                self.text.remove(self.byte_offset(self.caret));
            }
        }
        self.invalid = false;
    }

    pub fn move_caret(&mut self, requested: usize) {
        self.caret = requested.min(self.text.chars().count());
        self.all_selected = false;
    }

    pub fn caret(&self) -> usize {
        self.caret
    }

    fn byte_offset(&self, position: usize) -> usize {
        self.text
            .char_indices()
            .nth(position)
            .map_or(self.text.len(), |(offset, _)| offset)
    }
}

fn fields<'a>(
    object: &'a SceneObject,
    custom: &'a [FieldSpec],
) -> impl Iterator<Item = (FieldSpec, String)> + 'a {
    POSITIONS
        .into_iter()
        .chain(custom.iter().copied())
        .chain(HITBOX_FIELDS)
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

fn name_rect(width: i32, scale: i32) -> Rect {
    Rect::new(14 * scale, 43 * scale, width - 28 * scale, 29 * scale)
}

fn hitbox_control(
    object: &SceneObject,
    custom: &[FieldSpec],
    width: i32,
    scale: i32,
) -> (Rect, Option<Action>, &'static str) {
    let index = POSITIONS.len()
        + custom
            .iter()
            .filter(|spec| spec.field.value(object).is_some())
            .count();
    let row = field_rect(index, width, scale);
    let Some(collider) = object
        .component::<BoxCollider2D>(BOX_COLLIDER_2D_COMPONENT)
        .ok()
        .flatten()
    else {
        return (row, Some(Action::AddHitbox), "+ Hitbox");
    };
    let toggle = Rect::new(
        width - 102 * scale,
        row.y - 20 * scale,
        88 * scale,
        18 * scale,
    );
    if object.components.contains_key(DOORWAY_2D_COMPONENT) {
        return (toggle, None, "Trigger");
    }
    let label = if collider.solid {
        "[X] Solid"
    } else {
        "[ ] Solid"
    };
    (toggle, Some(Action::SetSolid(!collider.solid)), label)
}

pub fn hitbox_action_at(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    object: &SceneObject,
    custom: &[FieldSpec],
) -> Option<Action> {
    let local = bounds.local(point)?;
    let (control, action, _) = hitbox_control(object, custom, bounds.width, scale);
    control.local(local).and(action)
}

pub fn field_at(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    object: &SceneObject,
    custom: &[FieldSpec],
) -> Option<(Field, String)> {
    let local = bounds.local(point)?;
    if name_rect(bounds.width, scale).local(local).is_some() {
        return Some((Field::Name, object.name.clone()));
    }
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
    controls: Controls<'_>,
    scale: i32,
    theme: &Theme,
) {
    canvas.fill(theme.panel);
    canvas.rect(0, 0, 1, canvas.height, theme.border);
    let layer_menu = controls.layer;
    let layer = render_layer::assigned(object, layer_menu.layers);
    let header = if canvas.width >= 242 * scale {
        "RENDER LAYER"
    } else {
        "LAYER"
    };
    canvas.text(14 * scale, 17 * scale, header, scale, theme.muted);
    if let Some(draft) = draft.filter(|draft| draft.target == DraftTarget::NewLayer) {
        canvas.text(14 * scale, 53 * scale, "New layer name", scale, theme.muted);
        draw_field(
            canvas,
            Rect::new(
                14 * scale,
                70 * scale,
                canvas.width - 28 * scale,
                29 * scale,
            ),
            "",
            Some(draft),
            scale,
            theme,
        );
        render_layer::draw(canvas, layer, layer_menu, scale, theme);
        return;
    }
    let Some(object) = object else {
        canvas.text(14 * scale, 56 * scale, "Select an object", scale, theme.ink);
        render_layer::draw(canvas, layer, layer_menu, scale, theme);
        return;
    };
    draw_field(
        canvas,
        name_rect(canvas.width, scale),
        &object.name,
        draft.filter(|draft| draft.target == DraftTarget::Object(Field::Name)),
        scale,
        theme,
    );
    canvas.text(14 * scale, 76 * scale, &object.id, scale, theme.muted);
    canvas.rect(
        14 * scale,
        97 * scale,
        canvas.width - 28 * scale,
        1,
        theme.border,
    );
    script_panel::draw_toggle(canvas, controls.scripts, layer_menu.enabled, scale, theme);
    if let Some(panel) = controls.scripts {
        if let Some(draft) = draft.filter(|draft| draft.target == DraftTarget::AttachScript) {
            canvas.text(
                14 * scale,
                119 * scale,
                "Project-relative .rhai path",
                scale,
                theme.muted,
            );
            draw_field(
                canvas,
                Rect::new(
                    14 * scale,
                    138 * scale,
                    canvas.width - 28 * scale,
                    31 * scale,
                ),
                "",
                Some(draft),
                scale,
                theme,
            );
        } else {
            script_panel::draw(canvas, panel, object, draft, scale, theme);
        }
        render_layer::draw(canvas, layer, layer_menu, scale, theme);
        return;
    }
    for (index, (spec, value)) in fields(object, custom).enumerate() {
        let bounds = field_rect(index, canvas.width, scale);
        canvas.text(
            bounds.x,
            bounds.y - 14 * scale,
            spec.label,
            scale,
            theme.muted,
        );
        let focused = draft.filter(|draft| draft.target == DraftTarget::Object(spec.field));
        draw_field(canvas, bounds, &value, focused, scale, theme);
    }
    let (control, action, label) = hitbox_control(object, custom, canvas.width, scale);
    let ink = if layer_menu.enabled && action.is_some() {
        theme.ink
    } else {
        theme.muted
    };
    button(canvas, control, label, scale, ink, theme);
    render_layer::draw(canvas, layer, layer_menu, scale, theme);
}

pub(super) fn draw_field(
    canvas: &mut Canvas<'_>,
    bounds: Rect,
    value: &str,
    focused: Option<&Draft>,
    scale: i32,
    theme: &Theme,
) {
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
    let text = focused.map_or(value, |draft| draft.text.as_str());
    let offset = focused.map_or(0, |draft| draft.caret.saturating_sub(capacity));
    let visible: String = text.chars().skip(offset).take(capacity).collect();
    let x = bounds.x + 9 * scale;
    let y = bounds.y + 12 * scale;
    if let Some(draft) = focused {
        if draft.all_selected {
            canvas.rect(
                x - 2,
                y - 4 * scale,
                visible.chars().count() as i32 * cell + 4,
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
