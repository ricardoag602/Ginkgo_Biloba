use engine_2d::CameraProjection;
use engine_scene::{CellBounds, Terrain, Tile};

use crate::tile_image::TileImage;

use super::ui::{Canvas, Rect, Theme, button};

const FIRST_SWATCH: i32 = 79;
const ROW_HEIGHT: i32 = 30;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Brush {
    Paint(u16),
    Erase,
}

impl Brush {
    pub fn tile(self) -> Option<u16> {
        match self {
            Self::Paint(tile) => Some(tile),
            Self::Erase => None,
        }
    }
}

pub struct Tool {
    pub active: bool,
    pub brush: Brush,
    offset: usize,
}

impl Default for Tool {
    fn default() -> Self {
        Self {
            active: false,
            brush: Brush::Paint(0),
            offset: 0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette<'a> {
    pub tool: &'a Tool,
    pub cursor: Option<[i32; 2]>,
}

impl Tool {
    pub fn hit(&mut self, panel: Rect, scale: i32, point: [f64; 2], count: usize) {
        let Some(local) = panel.local(point) else {
            return;
        };
        if erase_rect(panel.width, scale).local(local).is_some() {
            self.brush = Brush::Erase;
            return;
        }
        let offset = self.offset.min(scroll_limit(panel.height, scale, count));
        for row in 0..visible_rows(panel.height, scale) {
            if swatch_rect(panel.width, scale, row).local(local).is_some() {
                let index = row + offset;
                if index < count {
                    self.brush = Brush::Paint(index as u16);
                }
                return;
            }
        }
    }

    pub fn edit_tiles_at(panel: Rect, scale: i32, point: [f64; 2]) -> bool {
        panel
            .local(point)
            .is_some_and(|local| edit_rect(panel.width, scale).local(local).is_some())
    }

    pub fn scroll(&mut self, amount: isize, height: i32, scale: i32, count: usize) {
        let limit = scroll_limit(height, scale, count);
        self.offset = self
            .offset
            .min(limit)
            .saturating_add_signed(amount)
            .min(limit);
    }

    pub fn reset_palette(&mut self, count: usize) {
        if self
            .brush
            .tile()
            .is_some_and(|tile| usize::from(tile) >= count)
        {
            self.brush = Brush::Paint(0);
        }
    }
}

pub(super) fn draw_palette(
    canvas: &mut Canvas<'_>,
    document: &crate::document::Document,
    tool: &Tool,
    scale: i32,
    theme: &Theme,
) {
    let terrain = &document.scene.terrain;
    canvas.fill(theme.panel);
    canvas.rect(0, 0, 1, canvas.height, theme.border);
    canvas.text(14 * scale, 16 * scale, "TERRAIN", scale, theme.accent);
    canvas.text(
        14 * scale,
        35 * scale,
        "Choose a tile to paint",
        scale,
        theme.muted,
    );
    let ink = if tool.brush == Brush::Erase {
        theme.accent
    } else {
        theme.ink
    };
    button(
        canvas,
        erase_rect(canvas.width, scale),
        "Eraser",
        scale,
        ink,
        theme,
    );
    button(
        canvas,
        edit_rect(canvas.width, scale),
        "Edit Tiles",
        scale,
        theme.accent,
        theme,
    );
    let offset = tool
        .offset
        .min(scroll_limit(canvas.height, scale, terrain.palette.len()));
    for (row, tile) in terrain
        .palette
        .iter()
        .skip(offset)
        .take(visible_rows(canvas.height, scale))
        .enumerate()
    {
        let area = swatch_rect(canvas.width, scale, row);
        let selected = tool.brush == Brush::Paint((offset + row) as u16);
        let border = if selected { theme.accent } else { theme.border };
        canvas.rect(area.x, area.y, area.width, area.height, theme.surface);
        canvas.outline(area.x, area.y, area.width, area.height, border);
        canvas.rect(
            area.x + 5 * scale,
            area.y + 4 * scale,
            17 * scale,
            17 * scale,
            theme.chrome,
        );
        draw_tile(
            canvas,
            Rect::new(
                area.x + 5 * scale,
                area.y + 4 * scale,
                17 * scale,
                17 * scale,
            ),
            tile,
            document.tile_image(offset + row),
        );
        let swatch_end = 29;
        let kind_width = if tile.solid { 52 } else { 0 };
        let capacity = ((area.width / scale - swatch_end - kind_width - 6) / 8).max(0) as usize;
        let name: String = tile.name.chars().take(capacity).collect();
        canvas.text(
            area.x + swatch_end * scale,
            area.y + 9 * scale,
            &name,
            scale,
            theme.ink,
        );
        if tile.solid {
            canvas.text(
                area.x + area.width - kind_width * scale,
                area.y + 9 * scale,
                "Solid",
                scale,
                theme.muted,
            );
        }
    }
}

fn erase_rect(width: i32, scale: i32) -> Rect {
    Rect::new(14 * scale, 50 * scale, (width - 34 * scale) / 2, 24 * scale)
}

fn edit_rect(width: i32, scale: i32) -> Rect {
    let mut rect = erase_rect(width, scale);
    rect.x = width - rect.width - 14 * scale;
    rect
}

fn swatch_rect(width: i32, scale: i32, row: usize) -> Rect {
    Rect::new(
        14 * scale,
        (FIRST_SWATCH + row as i32 * ROW_HEIGHT) * scale,
        width - 28 * scale,
        25 * scale,
    )
}

fn visible_rows(height: i32, scale: i32) -> usize {
    ((height / scale - FIRST_SWATCH) / ROW_HEIGHT).max(0) as usize
}

fn scroll_limit(height: i32, scale: i32, count: usize) -> usize {
    count.saturating_sub(visible_rows(height, scale))
}

pub(super) fn color([red, green, blue]: [u8; 3]) -> u32 {
    u32::from(red) << 16 | u32::from(green) << 8 | u32::from(blue)
}

pub(super) fn draw_tile(
    canvas: &mut Canvas<'_>,
    area: Rect,
    tile: &Tile,
    image: Option<&TileImage>,
) {
    if !tile.transparent {
        canvas.rect(area.x, area.y, area.width, area.height, color(tile.color));
    }
    if let Some(image) = image {
        let start = [f64::from(area.x), f64::from(area.y)];
        let end = [
            start[0] + f64::from(area.width),
            start[1] + f64::from(area.height),
        ];
        draw_axis_aligned_image(canvas, area, start, end, image);
    }
}

pub(super) fn draw_map(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    terrain: &Terrain,
    images: &[Option<TileImage>],
) {
    if terrain.cells.is_empty() {
        return;
    }
    let [width, height] = [f64::from(canvas.width), f64::from(canvas.height)];
    let [min, max] = bounds(
        [[0.0, 0.0], [width, 0.0], [width, height], [0.0, height]]
            .map(|corner| projection.screen_to_world(corner)),
    );
    let Some(area) = CellBounds::covering(min, max) else {
        return;
    };

    let to_screen = projection.world_to_screen_transform();
    let x_axis = to_screen.transform_vector([1.0, 0.0]);
    let y_axis = to_screen.transform_vector([0.0, 1.0]);
    let aligned = x_axis[1] == 0.0 && y_axis[0] == 0.0;
    for (cell, &index) in terrain.cells.in_bounds(area) {
        let index = usize::from(index);
        let Some(tile) = terrain.palette.get(index) else {
            continue;
        };
        let fill = (!tile.transparent).then(|| color(tile.color));
        let image = images.get(index).and_then(Option::as_ref);
        if fill.is_none() && image.is_none() {
            continue;
        }
        let [x, y] = cell.map(f64::from);
        if aligned {
            let a = to_screen.transform_point([x, y]);
            let b = to_screen.transform_point([x + 1.0, y + 1.0]);
            let [left, right] = clipped_span(a[0].min(b[0]), a[0].max(b[0]), width);
            let [top, bottom] = clipped_span(a[1].min(b[1]), a[1].max(b[1]), height);
            let area = Rect::new(left, top, right - left, bottom - top);
            if let Some(fill) = fill {
                canvas.rect(area.x, area.y, area.width, area.height, fill);
            }
            if let Some(image) = image {
                draw_axis_aligned_image(canvas, area, a, b, image);
            }
        } else {
            let [min, max] = bounds(corners(cell).map(|point| to_screen.transform_point(point)));
            let [left, right] = clipped_span(min[0], max[0], width);
            let [top, bottom] = clipped_span(min[1], max[1], height);
            for row in top..bottom {
                for column in left..right {
                    let [wx, wy] =
                        projection.screen_to_world([f64::from(column) + 0.5, f64::from(row) + 0.5]);
                    if (x..x + 1.0).contains(&wx) && (y..y + 1.0).contains(&wy) {
                        if let Some(fill) = fill {
                            canvas.pixel(column, row, fill);
                        }
                        if let Some(texel) = image.and_then(|image| image.sample([wx - x, wy - y]))
                        {
                            canvas.blend_pixel(column, row, texel);
                        }
                    }
                }
            }
        }
    }
}

fn draw_axis_aligned_image(
    canvas: &mut Canvas<'_>,
    area: Rect,
    start: [f64; 2],
    end: [f64; 2],
    image: &TileImage,
) {
    let dx = (end[0] - start[0]).recip();
    let dy = (end[1] - start[1]).recip();
    let right = area.x.saturating_add(area.width).min(canvas.width);
    let bottom = area.y.saturating_add(area.height).min(canvas.height);
    for y in area.y.max(0)..bottom {
        let v = (f64::from(y) + 0.5 - start[1]) * dy;
        for x in area.x.max(0)..right {
            let u = (f64::from(x) + 0.5 - start[0]) * dx;
            if let Some(texel) = image.sample([u, v]) {
                canvas.blend_pixel(x, y, texel);
            }
        }
    }
}

fn clipped_span(min: f64, max: f64, limit: f64) -> [i32; 2] {
    [min, max].map(|edge| (edge - 0.5).ceil().clamp(0.0, limit) as i32)
}

fn bounds(points: [[f64; 2]; 4]) -> [[f64; 2]; 2] {
    let mut min = points[0];
    let mut max = points[0];
    for point in &points[1..] {
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    [min, max]
}

fn corners(cell: [i32; 2]) -> [[f64; 2]; 4] {
    let [x, y] = cell.map(f64::from);
    [[x, y], [x + 1.0, y], [x + 1.0, y + 1.0], [x, y + 1.0]]
}

pub(super) fn draw_cursor(
    canvas: &mut Canvas<'_>,
    projection: CameraProjection,
    cell: [i32; 2],
    scale: i32,
    theme: &Theme,
) {
    let corners = corners(cell).map(|point| projection.world_to_screen(point));
    for (a, b) in corners.into_iter().zip(corners.into_iter().cycle().skip(1)) {
        canvas.line(a, b, scale, theme.accent);
    }
}

#[cfg(test)]
mod tests {
    use engine_2d::Affine2;

    use super::*;

    #[test]
    fn paints_the_same_world_cell_through_aligned_and_rotated_cameras() {
        let mut terrain = Terrain::default();
        terrain.set([25, 25], Some(0));
        terrain.set([-1, 0], Some(3));
        let size = [64, 48];
        let [width, height] = size;
        let [r, g, b] = terrain.palette[3].color.map(u32::from);
        let water = r << 16 | g << 8 | b;
        for rotation in [0.0, std::f64::consts::FRAC_PI_4] {
            let pose = Affine2::from_trs([0.0; 2], rotation, [1.0; 2]);
            let projection = CameraProjection::new(pose, size, 10.0).unwrap();
            let mut pixels = vec![0; (width * height) as usize];
            let mut canvas = Canvas::new(
                &mut pixels,
                width as usize,
                Rect::new(0, 0, width as i32, height as i32),
            );
            draw_map(&mut canvas, projection, &terrain, &[]);
            let [x, y] = projection
                .world_to_screen([-0.5, 0.5])
                .map(|coordinate| coordinate as usize);
            assert_eq!(pixels[y * width as usize + x], water);
            assert!(pixels.into_iter().all(|pixel| pixel == water || pixel == 0));
        }
    }

    #[test]
    fn a_sprite_blends_over_the_base_or_the_viewport_when_the_base_is_off() {
        use std::io::Cursor;
        use std::rc::Rc;

        use engine_2d::Texture2D;
        use engine_scene::TileSprite;

        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 1, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&[128, 0, 0, 128])
                .unwrap();
        }
        let texture = Rc::new(Texture2D::decode_png(Cursor::new(png)).unwrap());
        let sprite = TileSprite::new("assets/tile.png".into());
        let images = [TileImage::new(&sprite, texture)];
        let mut terrain = Terrain::default();
        terrain.set([0, 0], Some(0));
        terrain.palette[0].color = [0, 64, 0];
        let pose = Affine2::from_trs([0.5; 2], 0.0, [1.0; 2]);
        let projection = CameraProjection::new(pose, [8, 8], 8.0).unwrap();
        for (transparent, expected) in [(false, 0x40_20_00), (true, 0x40_00_20)] {
            terrain.palette[0].transparent = transparent;
            let mut pixels = [0x00_00_40; 64];
            let mut canvas = Canvas::new(&mut pixels, 8, Rect::new(0, 0, 8, 8));
            draw_map(&mut canvas, projection, &terrain, &images);
            assert!(pixels.into_iter().all(|pixel| pixel == expected));
        }
    }
}
