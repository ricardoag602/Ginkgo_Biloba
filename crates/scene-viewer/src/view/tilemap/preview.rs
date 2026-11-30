use engine_2d::Texture2D;
use engine_scene::{SpriteRegion, Tile};

use crate::tile_image::TileImage;

use super::super::terrain;
use super::super::ui::{Canvas, Rect, Theme};

pub(super) fn crop_region([first, last]: [[u32; 2]; 2]) -> SpriteRegion {
    SpriteRegion {
        x: first[0].min(last[0]),
        y: first[1].min(last[1]),
        width: first[0].abs_diff(last[0]) + 1,
        height: first[1].abs_diff(last[1]) + 1,
    }
}

fn sheet_rect(width: i32, height: i32, scale: i32, texture: &Texture2D) -> Rect {
    let [w, h] = texture.size();
    let top = 72 * scale;
    let factor = (f64::from(width - 28 * scale) / w as f64)
        .min(f64::from(height - top - 14 * scale) / h as f64)
        .max(0.0);
    let w = (w as f64 * factor).round() as i32;
    let h = (h as f64 * factor).round() as i32;
    Rect::new((width - w) / 2, top, w, h)
}

pub(super) fn sheet_pixel(
    bounds: Rect,
    scale: i32,
    point: [f64; 2],
    texture: &Texture2D,
    clamp: bool,
) -> Option<[u32; 2]> {
    let mut area = sheet_rect(bounds.width, bounds.height, scale, texture);
    if area.width == 0 || area.height == 0 {
        return None;
    }
    area.x += bounds.x;
    area.y += bounds.y;
    let local = if clamp {
        [point[0] - f64::from(area.x), point[1] - f64::from(area.y)]
    } else {
        area.local(point)?
    };
    let [w, h] = texture.size();
    Some([
        (local[0] / f64::from(area.width) * w as f64).clamp(0.0, (w - 1) as f64) as u32,
        (local[1] / f64::from(area.height) * h as f64).clamp(0.0, (h - 1) as f64) as u32,
    ])
}

pub(super) fn checker(canvas: &mut Canvas<'_>, rect: Rect, cell: i32, theme: &Theme) {
    canvas.rect(rect.x, rect.y, rect.width, rect.height, theme.surface);
    for (row, y) in (0..rect.height).step_by(cell as usize).enumerate() {
        for (column, x) in (0..rect.width).step_by(cell as usize).enumerate() {
            if (row + column) % 2 == 0 {
                canvas.rect(
                    rect.x + x,
                    rect.y + y,
                    cell.min(rect.width - x),
                    cell.min(rect.height - y),
                    theme.chrome,
                );
            }
        }
    }
}

pub(super) fn draw_sheet(
    canvas: &mut Canvas<'_>,
    texture: &Texture2D,
    region: Option<SpriteRegion>,
    scale: i32,
    theme: &Theme,
) {
    let area = sheet_rect(canvas.width, canvas.height, scale, texture);
    let [w, h] = texture.size();
    canvas.text(
        14 * scale,
        51 * scale,
        &format!("{w} x {h} pixels   |   Drag a region"),
        scale,
        theme.muted,
    );
    checker(canvas, area, 7 * scale, theme);
    for y in 0..area.height {
        for x in 0..area.width {
            let uv = [
                (f64::from(x) + 0.5) / f64::from(area.width),
                (f64::from(y) + 0.5) / f64::from(area.height),
            ];
            if let Some(texel) = texture.sample(uv) {
                canvas.blend_pixel(area.x + x, area.y + y, texel);
            }
        }
    }
    if let Some(region) = region.filter(|region| region.fits([w, h])) {
        let [sx, sy] = [
            f64::from(area.width) / w as f64,
            f64::from(area.height) / h as f64,
        ];
        let x = (f64::from(region.x) * sx).round() as i32;
        let y = (f64::from(region.y) * sy).round() as i32;
        let width = (f64::from(region.width) * sx).round().max(1.0) as i32;
        let height = (f64::from(region.height) * sy).round().max(1.0) as i32;
        canvas.outline(area.x + x, area.y + y, width, height, theme.accent);
    }
}

pub(super) fn draw_repeat(
    canvas: &mut Canvas<'_>,
    tile: &Tile,
    image: Option<&TileImage>,
    scale: i32,
    theme: &Theme,
) {
    let top = 79 * scale;
    let cell = ((canvas.width - 28 * scale) / 3)
        .min((canvas.height - top - 14 * scale) / 3)
        .min(124 * scale);
    if cell < 1 {
        return;
    }
    let left = (canvas.width - cell * 3) / 2;
    canvas.text(left, 57 * scale, "REPEAT PREVIEW", scale, theme.muted);
    checker(
        canvas,
        Rect::new(left, top, cell * 3, cell * 3),
        8 * scale,
        theme,
    );
    for y in 0..3 {
        for x in 0..3 {
            terrain::draw_tile(
                canvas,
                Rect::new(left + x * cell, top + y * cell, cell, cell),
                tile,
                image,
            );
        }
    }
    canvas.outline(left + cell, top + cell, cell, cell, theme.accent);
}
