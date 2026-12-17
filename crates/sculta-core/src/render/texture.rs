//! Decoded `baseColorTexture` images and sampling with the glTF sampler settings.

use crate::mesh::Texture;

pub(super) struct Image {
    w: usize,
    h: usize,
    rgba: Vec<[u8; 4]>,
    nearest: bool,
    wrap: [u16; 2],
}

/// Images above this pixel count are not decoded, so a hostile file cannot exhaust memory.
const MAX_PIXELS: usize = 8192 * 8192;

impl Image {
    /// `None` when the bytes cannot be decoded; the face then shows its material colour.
    pub(super) fn decode(t: &Texture) -> Option<Self> {
        let (w, h, rgba) = if t.mime == "image/png" { png(&t.data)? } else { jpeg(&t.data)? };
        let [mag, _, wrap_s, wrap_t] = t.sampler;
        (w > 0 && h > 0 && rgba.len() == w * h).then_some(Self {
            w,
            h,
            rgba,
            nearest: mag == 9728,
            wrap: [wrap_s, wrap_t],
        })
    }

    fn index(i: i64, n: usize, mode: u16) -> usize {
        let n = n as i64;
        (match mode {
            33071 => i.clamp(0, n - 1),
            33648 => {
                let m = i.rem_euclid(2 * n);
                if m < n { m } else { 2 * n - 1 - m }
            }
            _ => i.rem_euclid(n),
        }) as usize
    }

    fn texel(&self, x: i64, y: i64) -> [u8; 4] {
        self.rgba[Self::index(y, self.h, self.wrap[1]) * self.w + Self::index(x, self.w, self.wrap[0])]
    }

    /// Colour in `0..=255` at Sculta's V-up texture coordinate.
    pub(super) fn sample(&self, u: f32, v: f32) -> [f32; 4] {
        let x = u * self.w as f32;
        let y = (1.0 - v) * self.h as f32;
        if self.nearest {
            return self.texel(x.floor() as i64, y.floor() as i64).map(f32::from);
        }
        let (x, y) = (x - 0.5, y - 0.5);
        let (ix, iy) = (x.floor(), y.floor());
        let (fx, fy) = (x - ix, y - iy);
        let (ix, iy) = (ix as i64, iy as i64);
        let c = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| self.texel(ix + dx, iy + dy));
        std::array::from_fn(|k| {
            let top = f32::from(c[0][k]) * (1.0 - fx) + f32::from(c[1][k]) * fx;
            let bottom = f32::from(c[2][k]) * (1.0 - fx) + f32::from(c[3][k]) * fx;
            top * (1.0 - fy) + bottom * fy
        })
    }
}

type Decoded = (usize, usize, Vec<[u8; 4]>);

fn png(data: &[u8]) -> Option<Decoded> {
    let mut decoder = ::png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(::png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let (w, h) = (reader.info().width as usize, reader.info().height as usize);
    if w.checked_mul(h)? > MAX_PIXELS {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    let buf = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        ::png::ColorType::Rgba => buf.chunks_exact(4).map(|p| [p[0], p[1], p[2], p[3]]).collect(),
        ::png::ColorType::Rgb => buf.chunks_exact(3).map(|p| [p[0], p[1], p[2], 255]).collect(),
        ::png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        ::png::ColorType::Grayscale => buf.iter().map(|&g| [g, g, g, 255]).collect(),
        ::png::ColorType::Indexed => return None,
    };
    Some((w, h, rgba))
}

fn jpeg(data: &[u8]) -> Option<Decoded> {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(data), options);
    decoder.decode_headers().ok()?;
    let (w, h) = decoder.dimensions()?;
    if w.checked_mul(h)? > MAX_PIXELS {
        return None;
    }
    let pixels = decoder.decode().ok()?;
    Some((w, h, pixels.chunks_exact(3).map(|p| [p[0], p[1], p[2], 255]).collect()))
}
