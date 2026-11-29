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
}

pub struct UiSettings {
    pub theme: Theme,
    pub hierarchy_width: i32,
    pub inspector_width: i32,
    pub header_height: i32,
    pub footer_height: i32,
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
            },
            hierarchy_width: 218,
            inspector_width: 250,
            header_height: 58,
            footer_height: 45,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Layout {
    pub header: Rect,
    pub hierarchy: Rect,
    pub viewport: Rect,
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
            inspector: Rect::new(width - right, top, right, body),
            footer: Rect::new(0, height - bottom, width, bottom),
            scale,
        }
    }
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

    pub fn outline(&mut self, x: i32, y: i32, width: i32, height: i32, color: u32) {
        self.rect(x, y, width, 1, color);
        self.rect(x, y + height - 1, width, 1, color);
        self.rect(x, y, 1, height, color);
        self.rect(x + width - 1, y, 1, height, color);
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
