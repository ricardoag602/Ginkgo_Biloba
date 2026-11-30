mod preview;
mod properties;

use std::error::Error;
use std::rc::Rc;

use engine_2d::Texture2D;
use engine_scene::{SpriteRegion, Tile, TileSprite};

use crate::document::Document;

use self::preview::{checker, crop_region, draw_repeat, draw_sheet, sheet_pixel};
use self::properties::{Properties, content_height, draw_properties};
use super::inspector::{Draft, DraftTarget, draw_field};
use super::terrain;
use super::ui::{Canvas, Layout, Rect, Theme, button, scrollbar};

const TILE_LIST_TOP: i32 = 103;
const PICKER_LIST_TOP: i32 = 68;
const ROW: i32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Color,
    SpritePath,
    Region,
    Tint,
}

impl Field {
    pub fn value(self, tile: &Tile) -> String {
        match self {
            Self::Name => tile.name.clone(),
            Self::Color => hex(tile.color),
            Self::SpritePath => tile
                .sprite
                .as_ref()
                .map_or_else(String::new, |sprite| sprite.path.clone()),
            Self::Region => tile
                .sprite
                .as_ref()
                .and_then(|sprite| sprite.region)
                .map_or_else(String::new, |region| {
                    format!(
                        "{}, {}, {}, {}",
                        region.x, region.y, region.width, region.height
                    )
                }),
            Self::Tint => hex(tile.sprite.as_ref().map_or([255; 3], |sprite| sprite.tint)),
        }
    }

    pub fn edit(self, tile: &mut Tile, text: &str) -> Result<(), Box<dyn Error>> {
        let text = text.trim();
        match self {
            Self::Name => tile.name = text.to_owned(),
            Self::Color => tile.color = parse_hex(text)?,
            Self::SpritePath => {
                if text.is_empty() {
                    tile.sprite = None;
                } else {
                    let path = text.replace('\\', "/");
                    if let Some(sprite) = &mut tile.sprite {
                        if sprite.path != path {
                            sprite.path = path;
                            sprite.region = None;
                        }
                    } else {
                        tile.sprite = Some(TileSprite::new(path));
                    }
                }
            }
            Self::Region => {
                let sprite = tile.sprite.as_mut().ok_or("Choose a PNG first.")?;
                sprite.region = if text.is_empty() {
                    None
                } else {
                    let values = text
                        .split([',', ' '])
                        .filter(|value| !value.is_empty())
                        .map(str::parse::<u32>)
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|_| "Enter x, y, width, height in whole pixels.")?;
                    let [x, y, width, height] = values.as_slice() else {
                        return Err("Enter x, y, width, height in whole pixels.".into());
                    };
                    Some(SpriteRegion {
                        x: *x,
                        y: *y,
                        width: *width,
                        height: *height,
                    })
                };
            }
            Self::Tint => {
                tile.sprite.as_mut().ok_or("Choose a PNG first.")?.tint = parse_hex(text)?
            }
        }
        Ok(())
    }
}

fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn parse_hex(text: &str) -> Result<[u8; 3], Box<dyn Error>> {
    let text = text.strip_prefix('#').unwrap_or(text);
    if text.len() != 6 || !text.bytes().all(|value| value.is_ascii_hexdigit()) {
        return Err("Enter a six-digit RGB color such as #295D46.".into());
    }
    let value = u32::from_str_radix(text, 16)?;
    let [_, red, green, blue] = value.to_be_bytes();
    Ok([red, green, blue])
}

#[derive(Clone, Copy)]
pub enum Command {
    Back,
    Select(usize),
    Add,
    Copy,
    Delete,
    ConfirmDelete,
    CancelDelete,
    Edit(Field),
    ToggleBase,
    ToggleSolid,
    Browse,
    Choose(usize),
    ClearSprite,
    Preview,
    Sheet,
    Crop([u32; 2]),
    WholeImage,
    FlipX,
    FlipY,
    Rotate,
}

pub enum Stage {
    Preview,
    Picker {
        files: Vec<String>,
        offset: usize,
    },
    Sheet {
        path: String,
        texture: Rc<Texture2D>,
    },
}

pub struct Panel {
    pub selected: usize,
    pub stage: Stage,
    pub delete_pending: bool,
    crop: Option<[[u32; 2]; 2]>,
    list_offset: usize,
    properties_offset: i32,
}

impl Panel {
    pub fn new(selected: usize) -> Self {
        Self {
            selected,
            stage: Stage::Preview,
            delete_pending: false,
            crop: None,
            list_offset: selected,
            properties_offset: 0,
        }
    }

    pub fn select(&mut self, index: usize, layout: Option<Layout>) {
        self.selected = index;
        if let Some(layout) = layout {
            let visible = rows(layout.hierarchy.height, layout.scale, TILE_LIST_TOP).max(1);
            self.list_offset = self
                .list_offset
                .clamp((index + 1).saturating_sub(visible), index);
        } else {
            self.list_offset = index;
        }
        self.stage = Stage::Preview;
        self.crop = None;
        self.properties_offset = 0;
    }

    pub fn sync(&mut self, document: &Document) {
        let palette = &document.scene.terrain.palette;
        self.selected = self.selected.min(palette.len().saturating_sub(1));
        if let Stage::Sheet { path, .. } = &self.stage {
            let sprite = palette
                .get(self.selected)
                .and_then(|tile| tile.sprite.as_ref());
            if sprite.is_none_or(|sprite| &sprite.path != path) {
                self.stage = Stage::Preview;
                self.crop = None;
            }
        }
    }

    pub fn sheet(&mut self, path: String, texture: Rc<Texture2D>) {
        self.stage = Stage::Sheet { path, texture };
        self.crop = None;
    }

    pub fn begin_crop(&mut self, pixel: [u32; 2]) {
        self.crop = Some([pixel; 2]);
    }

    pub fn cropping(&self) -> bool {
        self.crop.is_some()
    }

    pub fn cancel_crop(&mut self) -> bool {
        self.crop.take().is_some()
    }

    pub fn update_crop(&mut self, layout: Layout, point: [f64; 2]) {
        if let (Some(crop), Stage::Sheet { texture, .. }) = (&mut self.crop, &self.stage) {
            if let Some(pixel) = sheet_pixel(layout.viewport, layout.scale, point, texture, true) {
                crop[1] = pixel;
            }
        }
    }

    pub fn finish_crop(&mut self) -> Option<SpriteRegion> {
        self.crop.take().map(crop_region)
    }

    pub fn scroll(&mut self, layout: Layout, point: [f64; 2], delta: isize, document: &Document) {
        let scale = layout.scale;
        let palette = &document.scene.terrain.palette;
        if layout.hierarchy.local(point).is_some() {
            let limit =
                palette
                    .len()
                    .saturating_sub(rows(layout.hierarchy.height, scale, TILE_LIST_TOP));
            self.list_offset = self
                .list_offset
                .min(limit)
                .saturating_add_signed(delta)
                .min(limit);
        } else if layout.inspector.local(point).is_some() {
            let Some(tile) = palette.get(self.selected) else {
                return;
            };
            let limit = (content_height(tile) - layout.inspector.height / scale).max(0);
            let offset = delta
                .saturating_mul(16)
                .clamp(i32::MIN as isize, i32::MAX as isize) as i32;
            self.properties_offset = self
                .properties_offset
                .saturating_add(offset)
                .clamp(0, limit);
        } else if let Stage::Picker { files, offset } = &mut self.stage {
            let limit =
                files
                    .len()
                    .saturating_sub(rows(layout.viewport.height, scale, PICKER_LIST_TOP));
            *offset = (*offset).min(limit).saturating_add_signed(delta).min(limit);
        }
    }

    pub fn hit(&self, layout: Layout, point: [f64; 2], document: &Document) -> Option<Command> {
        let scale = layout.scale;
        let palette = &document.scene.terrain.palette;
        let tile = palette.get(self.selected)?;
        if self.delete_pending {
            let local = layout.viewport.local(point)?;
            return delete_buttons(scale)
                .into_iter()
                .find_map(|(rect, _, command)| rect.local(local).map(|_| command));
        }
        if let Some(local) = layout.hierarchy.local(point) {
            let width = layout.hierarchy.width;
            if back_rect(width, scale).local(local).is_some() {
                return Some(Command::Back);
            }
            if let Some(command) = palette_buttons(width, scale)
                .into_iter()
                .filter(|(_, _, command)| !matches!(command, Command::Delete) || palette.len() > 1)
                .find_map(|(rect, _, command)| rect.local(local).map(|_| command))
            {
                return Some(command);
            }
            let visible = rows(layout.hierarchy.height, scale, TILE_LIST_TOP);
            let offset = self.list_offset.min(palette.len().saturating_sub(visible));
            return hit_list(
                local,
                width,
                scale,
                TILE_LIST_TOP,
                visible,
                offset,
                palette.len(),
            )
            .map(Command::Select);
        }
        if let Some(local) = layout.inspector.local(point) {
            let metrics = self.properties(layout.inspector, scale, tile);
            return metrics
                .buttons(tile)
                .into_iter()
                .find_map(|(rect, _, command)| rect.local(local).map(|_| command))
                .or_else(|| {
                    metrics
                        .fields(tile)
                        .into_iter()
                        .find_map(|(rect, _, field)| {
                            rect.local(local).map(|_| Command::Edit(field))
                        })
                });
        }
        let local = layout.viewport.local(point)?;
        if let Stage::Picker { files, offset } = &self.stage {
            let visible = rows(layout.viewport.height, scale, PICKER_LIST_TOP);
            let offset = (*offset).min(files.len().saturating_sub(visible));
            return picker_controls(scale)
                .into_iter()
                .find_map(|(rect, _, command)| rect.local(local).map(|_| command))
                .or_else(|| {
                    hit_list(
                        local,
                        layout.viewport.width,
                        scale,
                        PICKER_LIST_TOP,
                        visible,
                        offset,
                        files.len(),
                    )
                    .map(Command::Choose)
                });
        }
        if let Some(command) = stage_controls(scale)
            .into_iter()
            .filter(|(_, _, command)| tile.sprite.is_some() || !matches!(command, Command::Sheet))
            .find_map(|(rect, _, command)| rect.local(local).map(|_| command))
        {
            return Some(command);
        }
        if let Stage::Sheet { texture, .. } = &self.stage {
            return sheet_pixel(layout.viewport, scale, point, texture, false).map(Command::Crop);
        }
        None
    }

    fn properties(&self, bounds: Rect, scale: i32, tile: &Tile) -> Properties {
        let offset = self
            .properties_offset
            .min((content_height(tile) - bounds.height / scale).max(0));
        Properties {
            width: bounds.width,
            scale,
            offset,
        }
    }

    pub(super) fn draw(
        &self,
        pixels: &mut [u32],
        layout: Layout,
        document: &Document,
        draft: Option<&Draft>,
        theme: &Theme,
    ) {
        let stride = layout.header.width as usize;
        let scale = layout.scale;
        self.draw_list(
            &mut Canvas::new(pixels, stride, layout.hierarchy),
            document,
            scale,
            theme,
        );
        let Some(tile) = document.scene.terrain.palette.get(self.selected) else {
            return;
        };
        self.draw_stage(
            &mut Canvas::new(pixels, stride, layout.viewport),
            document,
            tile,
            scale,
            theme,
            draft,
        );
        let properties = self.properties(layout.inspector, scale, tile);
        draw_properties(
            &mut Canvas::new(pixels, stride, layout.inspector),
            properties,
            tile,
            draft,
            theme,
        );
    }

    fn draw_list(&self, canvas: &mut Canvas<'_>, document: &Document, scale: i32, theme: &Theme) {
        let palette = &document.scene.terrain.palette;
        canvas.fill(theme.panel);
        canvas.text(
            14 * scale,
            17 * scale,
            "TILEMAP EDITOR",
            scale,
            theme.accent,
        );
        button(
            canvas,
            back_rect(canvas.width, scale),
            "Back to Map",
            scale,
            theme.ink,
            theme,
        );
        for (rect, label, command) in palette_buttons(canvas.width, scale) {
            let ink = if matches!(command, Command::Delete) && palette.len() < 2 {
                theme.muted
            } else {
                theme.ink
            };
            button(canvas, rect, label, scale, ink, theme);
        }
        let visible = rows(canvas.height, scale, TILE_LIST_TOP);
        let offset = self.list_offset.min(palette.len().saturating_sub(visible));
        for (row, tile) in palette.iter().skip(offset).take(visible).enumerate() {
            let rect = list_row(canvas.width, scale, TILE_LIST_TOP, row);
            let index = offset + row;
            let (fill, ink) = if index == self.selected {
                (theme.surface, theme.accent)
            } else {
                (theme.panel, theme.ink)
            };
            canvas.rect(rect.x, rect.y, rect.width, rect.height, fill);
            let mini = Rect::new(
                rect.x + 4 * scale,
                rect.y + 4 * scale,
                22 * scale,
                22 * scale,
            );
            checker(canvas, mini, 6 * scale, theme);
            terrain::draw_tile(canvas, mini, tile, document.tile_image(index));
            canvas.text(
                rect.x + 33 * scale,
                rect.y + 11 * scale,
                &tile.name,
                scale,
                ink,
            );
        }
        scrollbar(
            canvas,
            Rect::new(
                canvas.width - 5 * scale,
                TILE_LIST_TOP * scale,
                2 * scale,
                visible as i32 * ROW * scale,
            ),
            offset,
            visible,
            palette.len(),
            theme,
        );
    }

    fn draw_stage(
        &self,
        canvas: &mut Canvas<'_>,
        document: &Document,
        tile: &Tile,
        scale: i32,
        theme: &Theme,
        draft: Option<&Draft>,
    ) {
        canvas.fill(theme.viewport);
        canvas.rect(0, 0, 1, canvas.height, theme.border);
        if self.delete_pending {
            canvas.text(
                14 * scale,
                23 * scale,
                &format!("Delete {}?", tile.name),
                scale,
                theme.error,
            );
            canvas.text(
                14 * scale,
                45 * scale,
                "Clears painted cells.",
                scale,
                theme.ink,
            );
            for (rect, label, _) in delete_buttons(scale) {
                button(canvas, rect, label, scale, theme.ink, theme);
            }
            return;
        }
        if let Stage::Picker { files, offset } = &self.stage {
            let path_draft =
                draft.filter(|draft| draft.target == DraftTarget::TileField(Field::SpritePath));
            if let Some(path_draft) = path_draft {
                canvas.text(
                    14 * scale,
                    20 * scale,
                    "Project-relative PNG path",
                    scale,
                    theme.ink,
                );
                draw_field(
                    canvas,
                    Rect::new(
                        14 * scale,
                        39 * scale,
                        canvas.width - 28 * scale,
                        28 * scale,
                    ),
                    "",
                    Some(path_draft),
                    scale,
                    theme,
                );
                return;
            }
            for (rect, label, _) in picker_controls(scale) {
                button(canvas, rect, label, scale, theme.ink, theme);
            }
            canvas.text(
                14 * scale,
                49 * scale,
                "Choose a PNG from Assets",
                scale,
                theme.muted,
            );
            let visible = rows(canvas.height, scale, PICKER_LIST_TOP);
            let offset = (*offset).min(files.len().saturating_sub(visible));
            for (row, path) in files.iter().skip(offset).take(visible).enumerate() {
                let rect = list_row(canvas.width, scale, PICKER_LIST_TOP, row);
                canvas.rect(rect.x, rect.y, rect.width, rect.height, theme.surface);
                canvas.text(
                    rect.x + 8 * scale,
                    rect.y + 11 * scale,
                    path,
                    scale,
                    theme.ink,
                );
            }
            if files.is_empty() {
                canvas.text(
                    14 * scale,
                    80 * scale,
                    "No PNGs in assets/",
                    scale,
                    theme.muted,
                );
            }
            scrollbar(
                canvas,
                Rect::new(
                    canvas.width - 5 * scale,
                    PICKER_LIST_TOP * scale,
                    2 * scale,
                    visible as i32 * ROW * scale,
                ),
                offset,
                visible,
                files.len(),
                theme,
            );
            return;
        }
        for (rect, label, command) in stage_controls(scale) {
            let ink = match command {
                Command::Sheet if tile.sprite.is_none() => theme.muted,
                Command::Sheet if matches!(self.stage, Stage::Sheet { .. }) => theme.accent,
                Command::Preview if matches!(self.stage, Stage::Preview) => theme.accent,
                _ => theme.ink,
            };
            button(canvas, rect, label, scale, ink, theme);
        }
        if let Stage::Sheet { texture, .. } = &self.stage {
            let region = self
                .crop
                .map(crop_region)
                .or_else(|| tile.sprite.as_ref().and_then(|sprite| sprite.region));
            draw_sheet(canvas, texture, region, scale, theme);
        } else {
            draw_repeat(
                canvas,
                tile,
                document.tile_image(self.selected),
                scale,
                theme,
            );
        }
    }
}

fn back_rect(width: i32, scale: i32) -> Rect {
    Rect::new(14 * scale, 34 * scale, width - 28 * scale, 26 * scale)
}

fn palette_buttons(width: i32, scale: i32) -> [(Rect, &'static str, Command); 3] {
    columns(
        width,
        scale,
        69,
        [
            ("+ Tile", Command::Add),
            ("Copy", Command::Copy),
            ("Delete", Command::Delete),
        ],
    )
}

fn columns<const N: usize>(
    width: i32,
    scale: i32,
    y: i32,
    items: [(&'static str, Command); N],
) -> [(Rect, &'static str, Command); N] {
    let span = ((width - 28 * scale) / N as i32).max(0);
    std::array::from_fn(|index| {
        let (label, command) = items[index];
        (
            Rect::new(
                14 * scale + index as i32 * span,
                y * scale,
                (span - 4 * scale).max(0),
                23 * scale,
            ),
            label,
            command,
        )
    })
}

fn stage_controls(scale: i32) -> [(Rect, &'static str, Command); 2] {
    [
        (
            Rect::new(14 * scale, 13 * scale, 78 * scale, 25 * scale),
            "Preview",
            Command::Preview,
        ),
        (
            Rect::new(99 * scale, 13 * scale, 70 * scale, 25 * scale),
            "Sheet",
            Command::Sheet,
        ),
    ]
}

fn picker_controls(scale: i32) -> [(Rect, &'static str, Command); 3] {
    [
        (
            Rect::new(14 * scale, 13 * scale, 48 * scale, 25 * scale),
            "Back",
            Command::Preview,
        ),
        (
            Rect::new(68 * scale, 13 * scale, 48 * scale, 25 * scale),
            "Path",
            Command::Edit(Field::SpritePath),
        ),
        (
            Rect::new(122 * scale, 13 * scale, 66 * scale, 25 * scale),
            "Refresh",
            Command::Browse,
        ),
    ]
}

fn delete_buttons(scale: i32) -> [(Rect, &'static str, Command); 2] {
    [
        (
            Rect::new(14 * scale, 70 * scale, 75 * scale, 25 * scale),
            "Delete",
            Command::ConfirmDelete,
        ),
        (
            Rect::new(96 * scale, 70 * scale, 75 * scale, 25 * scale),
            "Cancel",
            Command::CancelDelete,
        ),
    ]
}

fn rows(height: i32, scale: i32, start: i32) -> usize {
    ((height / scale - start) / ROW).max(0) as usize
}

fn list_row(width: i32, scale: i32, start: i32, row: usize) -> Rect {
    Rect::new(
        12 * scale,
        (start + row as i32 * ROW) * scale,
        width - 24 * scale,
        29 * scale,
    )
}

fn hit_list(
    local: [f64; 2],
    width: i32,
    scale: i32,
    start: i32,
    visible: usize,
    offset: usize,
    count: usize,
) -> Option<usize> {
    (0..visible).find_map(|row| {
        let index = offset + row;
        (index < count && list_row(width, scale, start, row).local(local).is_some())
            .then_some(index)
    })
}
