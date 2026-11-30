use engine_scene::Tile;

use super::super::inspector::{Draft, DraftTarget, draw_field};
use super::super::ui::{Canvas, Rect, Theme, button, scrollbar};
use super::{Command, Field, columns};

pub(super) fn content_height(tile: &Tile) -> i32 {
    if tile.sprite.is_some() { 399 } else { 242 }
}

#[derive(Clone, Copy)]
pub(super) struct Properties {
    pub width: i32,
    pub scale: i32,
    pub offset: i32,
}

impl Properties {
    fn field(self, y: i32) -> Rect {
        let scale = self.scale;
        Rect::new(
            14 * scale,
            (y - self.offset) * scale,
            self.width - 28 * scale,
            25 * scale,
        )
    }

    pub(super) fn fields(self, tile: &Tile) -> Vec<(Rect, &'static str, Field)> {
        let mut fields = vec![
            (self.field(51), "Tile name", Field::Name),
            (self.field(100), "Base color", Field::Color),
        ];
        if tile.sprite.is_some() {
            fields.extend([
                (self.field(266), "Region x, y, w, h", Field::Region),
                (self.field(313), "Sprite tint", Field::Tint),
            ]);
        }
        fields
    }

    pub(super) fn buttons(self, tile: &Tile) -> Vec<(Rect, String, Command)> {
        let fill = if tile.transparent {
            "Base Off"
        } else {
            "Base On"
        };
        let solid = if tile.solid { "Solid" } else { "Passable" };
        let mut buttons = Vec::with_capacity(8);
        buttons.extend(
            columns(
                self.width,
                self.scale,
                136 - self.offset,
                [(fill, Command::ToggleBase), (solid, Command::ToggleSolid)],
            )
            .map(|(rect, label, action)| (rect, label.into(), action)),
        );
        buttons.extend(
            columns(
                self.width,
                self.scale,
                190 - self.offset,
                [
                    ("Choose PNG", Command::Browse),
                    ("Clear", Command::ClearSprite),
                ],
            )
            .map(|(rect, label, action)| (rect, label.into(), action)),
        );
        if let Some(sprite) = &tile.sprite {
            buttons.push((self.field(370), "Use Whole PNG".into(), Command::WholeImage));
            buttons.extend(
                columns(
                    self.width,
                    self.scale,
                    344 - self.offset,
                    [
                        (
                            if sprite.flip_x { "X On" } else { "Flip X" },
                            Command::FlipX,
                        ),
                        (
                            if sprite.flip_y { "Y On" } else { "Flip Y" },
                            Command::FlipY,
                        ),
                        ("", Command::Rotate),
                    ],
                )
                .map(|(rect, label, action)| {
                    let label = if matches!(action, Command::Rotate) {
                        format!("{} deg", u16::from(sprite.quarter_turns) * 90)
                    } else {
                        label.to_owned()
                    };
                    (rect, label, action)
                }),
            );
        }
        buttons
    }
}

pub(super) fn draw_properties(
    canvas: &mut Canvas<'_>,
    metrics: Properties,
    tile: &Tile,
    draft: Option<&Draft>,
    theme: &Theme,
) {
    canvas.fill(theme.panel);
    canvas.rect(0, 0, 1, canvas.height, theme.border);
    let scale = metrics.scale;
    canvas.text(
        14 * scale,
        (16 - metrics.offset) * scale,
        "TILE PROPERTIES",
        scale,
        theme.accent,
    );
    canvas.text(
        14 * scale,
        (173 - metrics.offset) * scale,
        "SPRITE",
        scale,
        theme.accent,
    );
    let sprite_path = tile
        .sprite
        .as_ref()
        .map_or("No sprite assigned", |sprite| sprite.path.as_str());
    let capacity = ((canvas.width - 28 * scale) / (8 * scale)).max(0) as usize;
    let sprite_label = if sprite_path.chars().count() > capacity {
        sprite_path.rsplit('/').next().unwrap_or(sprite_path)
    } else {
        sprite_path
    };
    canvas.text(
        14 * scale,
        (223 - metrics.offset) * scale,
        sprite_label,
        scale,
        theme.muted,
    );
    for (rect, label, field) in metrics.fields(tile) {
        let value = field.value(tile);
        let display = if field == Field::Region && value.is_empty() {
            "Whole PNG"
        } else {
            &value
        };
        canvas.text(rect.x, rect.y - 13 * scale, label, scale, theme.muted);
        draw_field(
            canvas,
            rect,
            display,
            draft.filter(|draft| draft.target == DraftTarget::TileField(field)),
            scale,
            theme,
        );
    }
    for (rect, label, command) in metrics.buttons(tile) {
        let ink = if matches!(command, Command::ClearSprite) && tile.sprite.is_none() {
            theme.muted
        } else {
            theme.ink
        };
        button(canvas, rect, &label, scale, ink, theme);
    }
    scrollbar(
        canvas,
        Rect::new(
            canvas.width - 5 * scale,
            4 * scale,
            2 * scale,
            canvas.height - 8 * scale,
        ),
        metrics.offset as usize,
        (canvas.height / scale).max(0) as usize,
        content_height(tile) as usize,
        theme,
    );
}
