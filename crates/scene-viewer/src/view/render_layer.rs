use engine_scene::{
    RENDER_LAYER_2D_COMPONENT, RenderLayerDefinition, SHAPE_2D_COMPONENT, SceneObject,
};

use super::ui::{Canvas, Rect, Theme};

const MENU_Y: i32 = 42;
const ROW_HEIGHT: i32 = 27;

pub enum LayerCommand {
    Toggle,
    Create,
    Select(usize),
}

#[derive(Clone, Copy)]
pub struct LayerMenu<'a> {
    pub layers: &'a [RenderLayerDefinition],
    pub open: bool,
    pub offset: usize,
    pub enabled: bool,
}

pub(super) fn assigned(
    object: Option<&SceneObject>,
    layers: &[RenderLayerDefinition],
) -> Option<usize> {
    let object = object.filter(|object| {
        object.components.contains_key(SHAPE_2D_COMPONENT)
            || object.components.contains_key(RENDER_LAYER_2D_COMPONENT)
    })?;
    let placement = object.render_layer().ok()?;
    layers.iter().position(|layer| layer.id == placement.layer)
}

fn control(width: i32, scale: i32) -> Rect {
    Rect::new(
        (width - 132 * scale).max(0),
        8 * scale,
        118 * scale,
        30 * scale,
    )
}

fn row(width: i32, scale: i32, index: usize) -> Rect {
    Rect::new(
        14 * scale,
        (MENU_Y + index as i32 * ROW_HEIGHT) * scale,
        width - 28 * scale,
        ROW_HEIGHT * scale,
    )
}

pub(super) fn visible_rows(height: i32, scale: i32) -> usize {
    ((height.div_euclid(scale) - MENU_Y - ROW_HEIGHT).max(0) / ROW_HEIGHT).min(8) as usize
}

pub(super) fn hit(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    menu: LayerMenu<'_>,
    selectable: bool,
) -> Option<LayerCommand> {
    let point = bounds.local(point)?;
    let control = control(bounds.width, scale);
    if control.local(point).is_some() {
        return Some(LayerCommand::Toggle);
    }
    if !menu.open {
        return None;
    }
    if row(bounds.width, scale, 0).local(point).is_some() {
        return Some(LayerCommand::Create);
    }
    if selectable {
        return (0..visible_rows(bounds.height, scale)).find_map(|index| {
            let layer = menu.offset + index;
            (layer < menu.layers.len()
                && row(bounds.width, scale, index + 1).local(point).is_some())
            .then_some(LayerCommand::Select(layer))
        });
    }
    None
}

pub(super) fn draw(
    canvas: &mut Canvas<'_>,
    selected: Option<usize>,
    menu: LayerMenu<'_>,
    scale: i32,
    theme: &Theme,
) {
    let bounds = control(canvas.width, scale);
    let layer = selected.and_then(|index| menu.layers.get(index));
    let label = layer.map_or("Layers", |layer| layer.name.as_str());
    let ink = if menu.enabled { theme.ink } else { theme.muted };
    let border = if menu.open {
        theme.accent
    } else {
        theme.border
    };
    let label: String = label.chars().take(11).collect();
    draw_button(canvas, bounds, &label, scale, theme.surface, border, ink);
    if menu.enabled {
        canvas.text(
            bounds.x + bounds.width - 16 * scale,
            bounds.y + 10 * scale,
            if menu.open { "^" } else { "v" },
            scale,
            theme.muted,
        );
    }
    if !menu.open || !menu.enabled {
        return;
    }
    draw_button(
        canvas,
        row(canvas.width, scale, 0),
        "+ New Layer",
        scale,
        theme.surface,
        theme.border,
        theme.accent,
    );
    let count = visible_rows(canvas.height, scale);
    for (index, layer) in menu.layers.iter().enumerate().skip(menu.offset).take(count) {
        let active = selected == Some(index);
        let ink = match selected {
            Some(_) if active => theme.accent,
            Some(_) => theme.ink,
            None => theme.muted,
        };
        draw_button(
            canvas,
            row(canvas.width, scale, index - menu.offset + 1),
            &layer.name,
            scale,
            if active { theme.surface } else { theme.chrome },
            theme.border,
            ink,
        );
    }
}

fn draw_button(
    canvas: &mut Canvas<'_>,
    bounds: Rect,
    label: &str,
    scale: i32,
    fill: u32,
    border: u32,
    ink: u32,
) {
    canvas.rect(bounds.x, bounds.y, bounds.width, bounds.height, fill);
    canvas.outline(bounds.x, bounds.y, bounds.width, bounds.height, border);
    let capacity = ((bounds.width - 14 * scale) / (8 * scale)).max(0) as usize;
    let label: String = label.chars().take(capacity).collect();
    canvas.text(
        bounds.x + 7 * scale,
        bounds.y + 10 * scale,
        &label,
        scale,
        ink,
    );
}
