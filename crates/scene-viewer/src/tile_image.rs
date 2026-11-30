use std::rc::Rc;

use engine_2d::Texture2D;
use engine_scene::{SpriteRegion, TileSprite};

pub struct TileImage {
    texture: Rc<Texture2D>,
    region: SpriteRegion,
    tint: Option<[u8; 3]>,
    flip_x: bool,
    flip_y: bool,
    turns: u8,
}

impl TileImage {
    pub fn new(sprite: &TileSprite, texture: Rc<Texture2D>) -> Option<Self> {
        let [width, height] = texture.size();
        let region = sprite.region.unwrap_or(SpriteRegion {
            x: 0,
            y: 0,
            width: width as u32,
            height: height as u32,
        });
        region.fits([width, height]).then_some(Self {
            texture,
            region,
            tint: (sprite.tint != [255; 3]).then_some(sprite.tint),
            flip_x: sprite.flip_x,
            flip_y: sprite.flip_y,
            turns: sprite.quarter_turns,
        })
    }

    /// Nearest-neighbor sampling of the region. UVs are in the destination tile's space.
    #[inline]
    pub fn sample(&self, [x, y]: [f64; 2]) -> Option<[u8; 4]> {
        let [x, y] = match self.turns {
            1 => [y, 1.0 - x],
            2 => [1.0 - x, 1.0 - y],
            3 => [1.0 - y, x],
            _ => [x, y],
        };
        let x = if self.flip_x { 1.0 - x } else { x };
        let y = if self.flip_y { 1.0 - y } else { y };
        let column = (x * f64::from(self.region.width)) as u32;
        let row = (y * f64::from(self.region.height)) as u32;
        let mut texel = self.texture.texel([
            (self.region.x + column.min(self.region.width - 1)) as usize,
            (self.region.y + row.min(self.region.height - 1)) as usize,
        ])?;
        if let Some(tint) = self.tint.filter(|_| texel[3] != 0) {
            for (channel, multiplier) in texel[..3].iter_mut().zip(tint) {
                *channel = ((u32::from(*channel) * u32::from(multiplier) + 127) / 255) as u8;
            }
        }
        Some(texel)
    }
}
