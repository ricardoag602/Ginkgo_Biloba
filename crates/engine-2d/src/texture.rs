use std::io::{self, BufRead, Seek};

use png::{BitDepth, ColorType, Decoder, Transformations};

const MAX_SIDE: u32 = 4096;

pub struct Texture2D {
    width: usize,
    height: usize,
    pixels: Vec<[u8; 4]>,
}

impl Texture2D {
    pub fn size(&self) -> [usize; 2] {
        [self.width, self.height]
    }

    #[inline]
    pub fn texel(&self, [x, y]: [usize; 2]) -> Option<[u8; 4]> {
        (x < self.width && y < self.height).then(|| self.pixels[y * self.width + x])
    }

    /// Decodes a static PNG into straight-alpha RGBA8 texels.
    pub fn decode_png(input: impl BufRead + Seek) -> io::Result<Self> {
        let invalid =
            |message: &str| io::Error::new(io::ErrorKind::InvalidData, message.to_owned());
        let mut decoder = Decoder::new(input);
        decoder.set_transformations(Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(png_error)?;
        let [width, height] = [reader.info().width, reader.info().height];
        if [width, height]
            .into_iter()
            .any(|side| side == 0 || side > MAX_SIDE)
        {
            return Err(invalid(
                "PNG dimensions must be between 1 and 4096 pixels per side",
            ));
        }
        if reader.info().animation_control().is_some() {
            return Err(invalid("Use a static PNG texture"));
        }
        let bytes = reader
            .output_buffer_size()
            .ok_or_else(|| invalid("PNG output buffer is too large"))?;
        let mut raw = vec![0; bytes];
        let frame = reader.next_frame(&mut raw).map_err(png_error)?;
        reader.finish().map_err(png_error)?;
        let raw = &raw[..frame.buffer_size()];
        if frame.bit_depth != BitDepth::Eight {
            return Err(invalid("Expected 8-bit PNG channels after decoding"));
        }
        let pixels = match frame.color_type {
            ColorType::Grayscale => raw.iter().map(|&gray| [gray, gray, gray, 255]).collect(),
            ColorType::GrayscaleAlpha => raw
                .chunks_exact(2)
                .map(|p| [p[0], p[0], p[0], p[1]])
                .collect(),
            ColorType::Rgb => raw
                .chunks_exact(3)
                .map(|p| [p[0], p[1], p[2], 255])
                .collect(),
            ColorType::Rgba => raw
                .chunks_exact(4)
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect(),
            ColorType::Indexed => {
                return Err(invalid(
                    "Expected the PNG palette to expand during decoding",
                ));
            }
        };
        Ok(Self {
            width: width as usize,
            height: height as usize,
            pixels,
        })
    }

    /// Samples the nearest texel. UVs are top-left based and range from 0 inclusive to 1 exclusive.
    pub fn sample(&self, [u, v]: [f64; 2]) -> Option<[u8; 4]> {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return None;
        }
        let x = (u * self.width as f64) as usize;
        let y = (v * self.height as f64) as usize;
        Some(self.pixels[y.min(self.height - 1) * self.width + x.min(self.width - 1)])
    }
}

fn png_error(error: png::DecodingError) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn decodes_a_paletted_png_with_transparency() {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(ColorType::Indexed);
        encoder.set_palette(vec![200, 100, 0, 25, 80, 0]);
        encoder.set_trns(vec![255, 0]);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[0, 1]).unwrap();
        writer.finish().unwrap();

        let texture = Texture2D::decode_png(Cursor::new(bytes)).unwrap();
        assert_eq!(texture.sample([0.25, 0.5]), Some([200, 100, 0, 255]));
        assert_eq!(texture.sample([0.75, 0.5]), Some([25, 80, 0, 0]));
        assert_eq!(texture.sample([1.0, 0.5]), None);
        assert!(Texture2D::decode_png(Cursor::new(b"not a PNG")).is_err());
    }
}
