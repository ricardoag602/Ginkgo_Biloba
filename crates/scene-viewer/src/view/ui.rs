use font8x8::{BASIC_FONTS, UnicodeFonts};

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn size(self) -> [u32; 2] {
        [self.width.max(0) as u32, self.height.max(0) as u32]
    }

    pub fn local(self, [x, y]: [f64; 2]) -> Option<[f64; 2]> {
        let x = x - f64::from(self.x);
        let y = y - f64::from(self.y);
        (x >= 0.0 && x < f64::from(self.width) && y >= 0.0 && y < f64::from(self.height))
            .then_some([x, y])
    }
}

pub struct Theme {
    pub chrome: u32,
    pub panel: u32,
    pub surface: u32,
    pub viewport: u32,
    pub grid: u32,
    pub major_grid: u32,
    pub border: u32,
    pub ink: u32,
    pub muted: u32,
    pub accent: u32,
    pub error: u32,
    pub success: u32,
}

pub struct UiSettings {
    pub theme: Theme,
    pub hierarchy_width: i32,
    pub inspector_width: i32,
    pub header_height: i32,
    pub footer_height: i32,
    pub project_height: i32,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: Theme {
                chrome: 0x18_2422,
                panel: 0x15_201E,
                surface: 0x25_3531,
                viewport: 0x10_1A19,
                grid: 0x1B_2B28,
                major_grid: 0x29_3B36,
                border: 0x3B_5148,
                ink: 0xEC_F1E3,
                muted: 0xA3_B6AA,
                accent: 0xFA_D581,
                error: 0xF4_A390,
                success: 0x80_E5D1,
            },
            hierarchy_width: 218,
            inspector_width: 250,
            header_height: 58,
            footer_height: 45,
            project_height: 188,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub header: Rect,
    pub hierarchy: Rect,
    pub viewport: Rect,
    pub project: Rect,
    pub inspector: Rect,
    pub footer: Rect,
    pub scale: i32,
}

impl Layout {
    pub fn new([width, height]: [u32; 2], display_scale: f64, settings: &UiSettings) -> Self {
        let (width, height) = (width as i32, height as i32);
        let scale = display_scale.round().clamp(1.0, 3.0) as i32;
        let top = (settings.header_height * scale).clamp(0, height / 3);
        let bottom = (settings.footer_height * scale).clamp(0, height / 3);
        let left = (settings.hierarchy_width * scale).clamp(0, width / 3);
        let right = (settings.inspector_width * scale).clamp(0, width / 3);
        let body = height - top - bottom;
        Self {
            header: Rect::new(0, 0, width, top),
            hierarchy: Rect::new(0, top, left, body),
            viewport: Rect::new(left, top, width - left - right, body),
            project: Rect::new(left, top + body, width - left - right, 0),
            inspector: Rect::new(width - right, top, right, body),
            footer: Rect::new(0, height - bottom, width, bottom),
            scale,
        }
    }

    pub fn with_project(mut self, open: bool, settings: &UiSettings) -> Self {
        let height = if open {
            (settings.project_height * self.scale).clamp(0, self.viewport.height / 2)
        } else {
            (31 * self.scale).min(self.viewport.height)
        };
        self.viewport.height -= height;
        self.project.y -= height;
        self.project.height = height;
        self
    }
}

pub(super) fn button(
    canvas: &mut Canvas<'_>,
    bounds: Rect,
    label: &str,
    scale: i32,
    ink: u32,
    theme: &Theme,
) {
    canvas.rect(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        theme.surface,
    );
    canvas.outline(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        theme.border,
    );
    let x = bounds.x + (bounds.width - label.len() as i32 * 8 * scale).max(0) / 2;
    canvas.text(
        x,
        bounds.y + (bounds.height - 8 * scale) / 2,
        label,
        scale,
        ink,
    );
}

pub(super) fn scrollbar(
    canvas: &mut Canvas<'_>,
    track: Rect,
    offset: usize,
    visible: usize,
    total: usize,
    theme: &Theme,
) {
    if visible == 0 || visible >= total || track.height <= 0 {
        return;
    }
    let height = track.height as usize;
    let thumb = (height * visible / total).clamp(1, height);
    let position = (height - thumb) * offset.min(total - visible) / (total - visible);
    canvas.rect(track.x, track.y, track.width, track.height, theme.border);
    canvas.rect(
        track.x,
        track.y + position as i32,
        track.width,
        thumb as i32,
        theme.muted,
    );
}

pub struct Canvas<'a> {
    pixels: &'a mut [u32],
    stride: usize,
    bounds: Rect,
    pub width: i32,
    pub height: i32,
}

impl<'a> Canvas<'a> {
    pub fn new(pixels: &'a mut [u32], stride: usize, bounds: Rect) -> Self {
        Self {
            pixels,
            stride,
            width: bounds.width,
            height: bounds.height,
            bounds,
        }
    }

    pub fn rect(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        let left = x.clamp(0, self.width);
        let right = x.saturating_add(width).clamp(0, self.width);
        let top = y.clamp(0, self.height);
        let bottom = y.saturating_add(height).clamp(0, self.height);
        if left >= right {
            return;
        }
        for row in top..bottom {
            let offset = (self.bounds.y + row) as usize * self.stride + self.bounds.x as usize;
            self.pixels[offset + left as usize..offset + right as usize].fill(color);
        }
    }

    pub fn fill(&mut self, color: u32) {
        self.rect(0, 0, self.width, self.height, color);
    }

    pub fn pixel(&mut self, x: i32, y: i32, color: u32) {
        let index = (self.bounds.y + y) as usize * self.stride + (self.bounds.x + x) as usize;
        self.pixels[index] = color;
    }

    pub fn blend_pixel(&mut self, x: i32, y: i32, [red, green, blue, alpha]: [u8; 4]) {
        if alpha == 0 {
            return;
        }
        let index = (self.bounds.y + y) as usize * self.stride + (self.bounds.x + x) as usize;
        let [red, green, blue] = [red, green, blue].map(u32::from);
        if alpha == 255 {
            self.pixels[index] = (red << 16) | (green << 8) | blue;
            return;
        }
        let alpha = u32::from(alpha);
        let dest = self.pixels[index];
        let mix = |component: u32, shift: u32| {
            let background = (dest >> shift) & 255;
            ((component * alpha + background * (255 - alpha) + 127) / 255) << shift
        };
        self.pixels[index] = mix(red, 16) | mix(green, 8) | mix(blue, 0);
    }

    pub fn outline(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.rect(x, y, width, 1, color);
        self.rect(x, y + height - 1, width, 1, color);
        self.rect(x, y, 1, height, color);
        self.rect(x + width - 1, y, 1, height, color);
    }

    pub fn line(&mut self, mut start: [f64; 2], mut end: [f64; 2], thickness: i32, color: u32) {
        if !start.into_iter().chain(end).all(f64::is_finite) {
            return;
        }
        let major = usize::from((end[1] - start[1]).abs() > (end[0] - start[0]).abs());
        let minor = 1 - major;
        if start[major] > end[major] {
            std::mem::swap(&mut start, &mut end);
        }
        let limit = [self.width, self.height][major];
        let first = (start[major].round() as i32).max(0);
        let last = (end[major].round() as i32).min(limit - 1);
        let length = end[major] - start[major];
        for coordinate in first..=last {
            let t = if length > 0.0 {
                ((f64::from(coordinate) - start[major]) / length).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let mut point = [0; 2];
            point[major] = coordinate;
            point[minor] = ((1.0 - t) * start[minor] + t * end[minor]).round() as i32;
            self.rect(point[0], point[1], thickness, thickness, color);
        }
    }

    pub fn text(&mut self, x: i32, y: i32, label: &str, size: i32, color: u32) {
        let capacity = ((self.width - x) / (8 * size)).max(0) as usize;
        for (column, character) in label.chars().take(capacity).enumerate() {
            let glyph = BASIC_FONTS
                .get(character)
                .or_else(|| BASIC_FONTS.get('?'))
                .unwrap();
            for (row, pattern) in glyph.into_iter().enumerate() {
                for bit in 0..8 {
                    if pattern & (1 << bit) != 0 {
                        self.rect(
                            x + (column as i32 * 8 + bit) * size,
                            y + row as i32 * size,
                            size,
                            size,
                            color,
                        );
                    }
                }
            }
        }
    }
}
