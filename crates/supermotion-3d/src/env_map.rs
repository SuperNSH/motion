use std::f32::consts::{PI, TAU};

use glam::Vec3;

use crate::error::{Error, Result};
use crate::raster::wrap_linear;
use crate::scene::{TextureWrap, decode_encoded, srgb_u8_to_linear_lut};
use crate::shade::basis;

pub const MAX_SIDE: u32 = 8192;
pub const MAX_TEXELS: usize = 33_554_432;
const F16_MAX: f32 = 65504.0;

#[derive(Debug)]
pub struct EnvMap {
    pub width: u32,
    pub height: u32,
    pub texels: Vec<Vec3>,
    pub sh: [Vec3; 9],
    pub(crate) mips: Vec<Mip>,
}

#[derive(Debug)]
pub(crate) struct Mip {
    width: u32,
    height: u32,
    texels: Vec<Vec3>,
}

impl EnvMap {
    pub fn from_radiance(bytes: &[u8]) -> Result<Self> {
        let (width, height, pixels) = radiance_header(bytes)?;
        let mut reader = Reader { bytes: pixels, position: 0 };
        let mut texels = Vec::with_capacity(width as usize * height as usize);
        let mut row = vec![[0u8; 4]; width as usize];
        for _ in 0..height {
            if width >= 8 && reader.peek() == [2, 2, (width >> 8) as u8, (width & 0xff) as u8] {
                reader.take(4)?;
                rle_scanline(&mut reader, &mut row)?;
            } else {
                let bytes = reader.take(row.len() * 4)?;
                row.copy_from_slice(bytes.as_chunks::<4>().0);
            }
            for pixel in &row {
                texels.push(rgbe_to_linear(*pixel));
            }
        }
        Self::from_texels(width, height, texels)
    }

    pub fn from_encoded(bytes: &[u8]) -> Result<Self> {
        let (width, height, rgba) = decode_encoded(bytes, "an environment map")?;
        check_size(width, height)?;
        let lut = srgb_u8_to_linear_lut();
        let texels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| Vec3::new(lut[usize::from(texel[0])], lut[usize::from(texel[1])], lut[usize::from(texel[2])]))
            .collect();
        Self::from_texels(width, height, texels)
    }

    pub fn load(bytes: &[u8]) -> Result<Self> {
        if bytes.starts_with(b"#?") { Self::from_radiance(bytes) } else { Self::from_encoded(bytes) }
    }

    pub fn from_texels(width: u32, height: u32, mut texels: Vec<Vec3>) -> Result<Self> {
        check_size(width, height)?;
        if texels.len() != width as usize * height as usize {
            return Err(Error::new(format!(
                "an environment map of {width}x{height} needs {} texels, not {}",
                width as usize * height as usize,
                texels.len()
            )));
        }
        if texels.iter().any(|texel| !texel.is_finite()) {
            return Err(Error::new("an environment map has a non-finite texel"));
        }
        let ceiling = Vec3::splat(F16_MAX);
        if texels.iter().any(|texel| texel.max_element() > F16_MAX) {
            texels.iter_mut().for_each(|texel| *texel = texel.min(ceiling));
        }
        let sh = project(width, height, &texels);
        let mips = mip_chain(width, height, &texels);
        Ok(Self { width, height, texels, sh, mips })
    }

    pub(crate) fn max_level(&self) -> f32 {
        self.mips.len() as f32
    }

    pub(crate) fn levels(&self) -> impl Iterator<Item = (u32, u32, &[Vec3])> {
        std::iter::once((self.width, self.height, self.texels.as_slice()))
            .chain(self.mips.iter().map(|mip| (mip.width, mip.height, mip.texels.as_slice())))
    }

    pub(crate) fn sample(&self, direction: Vec3, level: f32) -> Vec3 {
        let u = direction.z.atan2(direction.x) / TAU + 0.5;
        let v = direction.y.clamp(-1.0, 1.0).acos() / PI;
        self.sample_uv(u, v, level)
    }

    // why: the GPU blends mips floor(level) and floor(level) + 1 by frac(level); the CPU must do the same.
    pub(crate) fn sample_uv(&self, u: f32, v: f32, level: f32) -> Vec3 {
        let level = level.clamp(0.0, self.max_level());
        let low = level.floor();
        let color = self.bilinear(low as usize, u, v);
        if low >= self.max_level() {
            return color;
        }
        color.lerp(self.bilinear(low as usize + 1, u, v), level - low)
    }

    fn level(&self, index: usize) -> (&[Vec3], u32, u32) {
        match index.checked_sub(1).and_then(|mip| self.mips.get(mip)) {
            Some(mip) => (&mip.texels, mip.width, mip.height),
            None => (&self.texels, self.width, self.height),
        }
    }

    fn bilinear(&self, index: usize, u: f32, v: f32) -> Vec3 {
        let (texels, width, height) = self.level(index);
        let (x0, x1, fx) = wrap_linear(u, width, TextureWrap::Repeat);
        let (y0, y1, fy) = wrap_linear(v, height, TextureWrap::ClampToEdge);
        let texel = |x: usize, y: usize| texels[y * width as usize + x];
        texel(x0, y0).lerp(texel(x1, y0), fx).lerp(texel(x0, y1).lerp(texel(x1, y1), fx), fy)
    }
}

fn check_size(width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(Error::new(format!("an environment map of {width}x{height} has an empty side")));
    }
    if width > MAX_SIDE || height > MAX_SIDE || width as usize * height as usize > MAX_TEXELS {
        return Err(Error::new(format!(
            "an environment map of {width}x{height} is over the limit of {MAX_TEXELS} texels (8192x4096) with at most {MAX_SIDE} on a side"
        )));
    }
    Ok(())
}

fn direction(u: f32, v: f32) -> Vec3 {
    let theta = v * PI;
    let phi = (u - 0.5) * TAU;
    Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin())
}

fn project(width: u32, height: u32, texels: &[Vec3]) -> [Vec3; 9] {
    let mut coefficients = [Vec3::ZERO; 9];
    let delta = (PI / height as f32) * (TAU / width as f32);
    for row in 0..height {
        let v = (row as f32 + 0.5) / height as f32;
        let row_weight = (v * PI).sin() * delta;
        for column in 0..width {
            let radiance = texels[(row * width + column) as usize] * row_weight;
            let u = (column as f32 + 0.5) / width as f32;
            for (coefficient, value) in coefficients.iter_mut().zip(basis(direction(u, v))) {
                *coefficient += radiance * value;
            }
        }
    }
    coefficients
}

fn mip_chain(width: u32, height: u32, texels: &[Vec3]) -> Vec<Mip> {
    let mut mips: Vec<Mip> = Vec::new();
    while mips.last().is_some_and(|mip| mip.width > 1 || mip.height > 1)
        || (mips.is_empty() && (width > 1 || height > 1))
    {
        let (source_width, source_height, source) = match mips.last() {
            Some(mip) => (mip.width, mip.height, mip.texels.as_slice()),
            None => (width, height, texels),
        };
        mips.push(downsample(source_width, source_height, source));
    }
    mips
}

// why: rows near the poles cover less solid angle, so each box filter weighs its rows by sin(theta).
fn downsample(width: u32, height: u32, texels: &[Vec3]) -> Mip {
    let (next_width, next_height) = (width.div_ceil(2), height.div_ceil(2));
    let mut next = vec![Vec3::ZERO; next_width as usize * next_height as usize];
    for y in 0..next_height {
        let (y0, y1) = ((2 * y).min(height - 1), (2 * y + 1).min(height - 1));
        let weight = |row: u32| (PI * (row as f32 + 0.5) / height as f32).sin();
        let mix = weight(y1) / (weight(y0) + weight(y1));
        for x in 0..next_width {
            let (x0, x1) = ((2 * x) % width, (2 * x + 1) % width);
            let at = |column: u32, row: u32| texels[(row * width + column) as usize];
            let top = at(x0, y0).lerp(at(x1, y0), 0.5);
            next[(y * next_width + x) as usize] = top.lerp(at(x0, y1).lerp(at(x1, y1), 0.5), mix);
        }
    }
    Mip { width: next_width, height: next_height, texels: next }
}

struct Reader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8]> {
        let end = self.position.saturating_add(count);
        let slice = self
            .bytes
            .get(self.position..end)
            .ok_or_else(|| Error::new("a Radiance environment map ends before its last scanline"))?;
        self.position = end;
        Ok(slice)
    }

    fn peek(&self) -> [u8; 4] {
        let mut head = [0u8; 4];
        for (slot, byte) in head.iter_mut().zip(self.bytes.get(self.position..).unwrap_or_default()) {
            *slot = *byte;
        }
        head
    }

    fn byte(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    fn line(&mut self) -> Result<&'a [u8]> {
        let rest = &self.bytes[self.position..];
        let end =
            rest.iter().position(|&byte| byte == b'\n').ok_or_else(|| no_radiance("its header has no final line"))?;
        Ok(self.take(end + 1)?[..end].trim_ascii_end())
    }
}

fn no_radiance(why: &str) -> Error {
    Error::new(format!("an environment map is not a Radiance HDR file: {why}"))
}

fn radiance_header(bytes: &[u8]) -> Result<(u32, u32, &[u8])> {
    let mut reader = Reader { bytes, position: 0 };
    if !matches!(reader.line()?, b"#?RADIANCE" | b"#?RGBE") {
        return Err(no_radiance("its first line is not #?RADIANCE"));
    }
    let mut format = None;
    let (width, height) = loop {
        let line = reader.line()?;
        if let Some(value) = line.strip_prefix(b"FORMAT=") {
            format = Some(value);
        } else if let Some(resolution) = line.strip_prefix(b"-Y ") {
            let resolution =
                std::str::from_utf8(resolution).map_err(|_| no_radiance("its resolution line is not a number"))?;
            let mut tokens = resolution.split_ascii_whitespace();
            let (height_text, axis, width_text) = (tokens.next(), tokens.next(), tokens.next());
            if axis != Some("+X") || tokens.next().is_some() {
                return Err(no_radiance("only -Y HEIGHT +X WIDTH resolution lines are supported"));
            }
            break (parse_side(width_text)?, parse_side(height_text)?);
        }
    };
    if format != Some(b"32-bit_rle_rgbe") {
        return Err(no_radiance("its FORMAT is not 32-bit_rle_rgbe"));
    }
    check_size(width, height)?;
    Ok((width, height, &bytes[reader.position..]))
}

fn parse_side(text: Option<&str>) -> Result<u32> {
    text.ok_or_else(|| no_radiance("its resolution line is incomplete"))?
        .parse()
        .map_err(|_| no_radiance("its resolution line is not a whole number of pixels"))
}

fn rle_scanline(reader: &mut Reader, row: &mut [[u8; 4]]) -> Result<()> {
    for channel in 0..4 {
        let mut x = 0;
        while x < row.len() {
            let count = usize::from(reader.byte()?);
            if count == 0 {
                return Err(Error::new("a Radiance environment map has an empty run in a scanline"));
            }
            let end = x + if count > 128 { count - 128 } else { count };
            if end > row.len() {
                return Err(Error::new("a Radiance environment map has a run past the width of a scanline"));
            }
            if count > 128 {
                let value = reader.byte()?;
                row[x..end].iter_mut().for_each(|pixel| pixel[channel] = value);
            } else {
                for (pixel, value) in row[x..end].iter_mut().zip(reader.take(count)?) {
                    pixel[channel] = *value;
                }
            }
            x = end;
        }
    }
    Ok(())
}

fn rgbe_to_linear(pixel: [u8; 4]) -> Vec3 {
    if pixel[3] == 0 {
        return Vec3::ZERO;
    }
    let scale = 2.0f32.powi(i32::from(pixel[3]) - 136);
    Vec3::new(f32::from(pixel[0]), f32::from(pixel[1]), f32::from(pixel[2])) * scale
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shade::irradiance;

    fn rgbe_file(width: u32, height: u32, pixels: &[[u8; 4]], rle: bool) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\nEXPOSURE=1.0\n\n");
        out.extend_from_slice(format!("-Y {height} +X {width}\n").as_bytes());
        if !rle {
            out.extend_from_slice(pixels.as_flattened());
            return out;
        }
        for row in pixels.chunks(width as usize) {
            out.extend_from_slice(&[2, 2, (width >> 8) as u8, (width & 0xff) as u8]);
            for channel in 0..4 {
                let mut x = 0;
                while x < row.len() {
                    let run = row[x..].iter().take_while(|pixel| pixel[channel] == row[x][channel]).count();
                    if run >= 2 {
                        let run = run.min(127);
                        out.push(128 + run as u8);
                        out.push(row[x][channel]);
                        x += run;
                    } else {
                        out.push(1);
                        out.push(row[x][channel]);
                        x += 1;
                    }
                }
            }
        }
        out
    }

    fn rgb(count: usize) -> Vec<[u8; 4]> {
        (0..count)
            .map(|index| {
                let index = index as u8;
                if index.is_multiple_of(7) {
                    [0, 0, 0, 0]
                } else {
                    [index.wrapping_mul(5), index.wrapping_mul(11), index.wrapping_mul(3), 120 + index % 16]
                }
            })
            .collect()
    }

    fn linear(pixels: &[[u8; 4]]) -> Vec<Vec3> {
        pixels.iter().map(|pixel| rgbe_to_linear(*pixel)).collect()
    }

    #[test]
    fn rle_and_flat_radiance_scanlines_decode_to_the_same_linear_radiance() -> Result<()> {
        let pixels = rgb(16 * 8);
        let expected = linear(&pixels);
        assert_eq!(expected[0], Vec3::ZERO, "a zero exponent is black");
        assert_eq!(expected[1], Vec3::new(5.0, 11.0, 3.0) * 2.0f32.powi(121 - 136));
        for rle in [false, true] {
            let map = EnvMap::from_radiance(&rgbe_file(16, 8, &pixels, rle))?;
            assert_eq!((map.width, map.height), (16, 8));
            for (decoded, wanted) in map.texels.iter().zip(&expected) {
                assert_eq!(decoded.to_array(), wanted.to_array(), "rle {rle}: {decoded:?} vs {wanted:?}");
            }
        }
        let crlf = b"#?RGBE\r\nFORMAT=32-bit_rle_rgbe\r\n\r\n-Y 1 +X 1\r\n\x40\x80\xff\x81";
        assert_eq!(EnvMap::from_radiance(crlf)?.texels[0], Vec3::new(64.0, 128.0, 255.0) * 2.0f32.powi(129 - 136));
        Ok(())
    }

    #[test]
    fn malformed_radiance_files_name_their_cause_without_allocating() {
        let header = |resolution: &str| format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n{resolution}\n").into_bytes();
        let bad = |bytes: &[u8], cause: &str| {
            let message =
                EnvMap::from_radiance(bytes).err().map(|error| error.message().to_owned()).unwrap_or_default();
            assert!(message.contains(cause), "expected {cause:?} in {message:?}");
        };
        bad(b"PNG\n", "#?RADIANCE");
        bad(b"#?RADIANCE\n\n-Y 4 +X 4\n", "FORMAT");
        bad(b"#?RADIANCE\nFORMAT=32-bit_rle_xyze\n\n-Y 4 +X 4\n", "32-bit_rle_rgbe");
        bad(&header("-Y 4 -X 4"), "-Y HEIGHT +X WIDTH");
        bad(&header("-Y 4 +X 4 extra"), "-Y HEIGHT +X WIDTH");
        bad(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n+Y 4 +X 4\n", "no final line");
        bad(b"#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y 4 +X four\n", "whole number");
        bad(&header("-Y 0 +X 4"), "empty side");
        bad(&header("-Y 4096 +X 9000"), "over the limit");
        bad(&header("-Y 8192 +X 8192"), "over the limit");
        bad(&header("-Y 4 +X 4"), "ends before");
        bad(&rgbe_file(4, 4, &rgb(10), false), "ends before");
        bad(&rgbe_file(16, 2, &rgb(16), true), "ends before");
        let rle = rgbe_file(16, 1, &[[100, 50, 25, 128]; 16], true);
        let first_count =
            rle.windows(11).position(|window| window == b"-Y 1 +X 16\n").expect("the resolution") + 11 + 4;
        let mut past = rle.clone();
        past[first_count] = 200;
        bad(&past, "past the width");
        let mut empty = rle.clone();
        empty[first_count] = 0;
        bad(&empty, "empty run");
        assert_eq!(
            EnvMap::from_radiance(&rle).expect("the unbroken file decodes").texels[0],
            Vec3::new(100.0, 50.0, 25.0) / 256.0
        );
    }

    #[test]
    fn a_constant_map_projects_to_its_radiance_everywhere_and_a_sky_gradient_keeps_its_sign() -> Result<()> {
        let constant = Vec3::new(0.3, 1.7, 0.9);
        let map = EnvMap::from_texels(64, 32, vec![constant; 64 * 32])?;
        for normal in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_Y, Vec3::new(0.3, -0.5, 0.8).normalize()] {
            let error = (irradiance(&map.sh, normal) / PI - constant).length();
            assert!(error < 2e-3, "{normal:?}: {error}");
        }
        let gradient: Vec<Vec3> = (0..32)
            .flat_map(|row| {
                let y = ((row as f32 + 0.5) / 32.0 * PI).cos();
                std::iter::repeat_n(Vec3::splat(y), 64)
            })
            .collect();
        let map = EnvMap::from_texels(64, 32, gradient)?;
        let two_thirds_pi = 2.0 * PI / 3.0;
        for (normal, expected) in [(Vec3::Y, two_thirds_pi), (Vec3::NEG_Y, -two_thirds_pi), (Vec3::X, 0.0)] {
            let sampled = irradiance(&map.sh, normal).x;
            assert!((sampled - expected).abs() < 0.02 * two_thirds_pi, "{normal:?}: {sampled} vs {expected}");
        }
        Ok(())
    }

    fn map_with_a_bright_texel(width: u32, height: u32) -> EnvMap {
        let mut texels = vec![Vec3::splat(0.02); (width * height) as usize];
        texels[((height - 1) * width + 2) as usize] = Vec3::splat(8.0);
        EnvMap::from_texels(width, height, texels).expect("a map")
    }

    #[test]
    fn the_mip_chain_halves_to_one_texel_as_a_solid_angle_weighted_mean() {
        let map = map_with_a_bright_texel(16, 8);
        assert_eq!(
            map.mips.iter().map(|mip| (mip.width, mip.height)).collect::<Vec<_>>(),
            [(8, 4), (4, 2), (2, 1), (1, 1)]
        );
        assert_eq!(map.max_level(), 4.0);
        let row = |index: usize| (PI * (index as f32 + 0.5) / 8.0).sin();
        let total: f32 = (0..8).map(row).sum::<f32>() * 16.0;
        let mean = Vec3::splat(0.02 + (8.0 - 0.02) * row(7) / total);
        let top = map.mips[3].texels[0];
        assert!((top - mean).length() < 1e-5, "{top:?} vs {mean:?}");
        assert_eq!(map.sample(Vec3::X, 4.0), top);
        assert_eq!(map.sample_uv(0.3, 0.9, 99.0), top, "the level clamps to the top of the chain");
        let odd = map_with_a_bright_texel(5, 3);
        assert_eq!(odd.mips.last().map(|mip| (mip.width, mip.height)), Some((1, 1)), "odd sides halve with ceil");
    }

    #[test]
    fn sampling_hits_the_texel_centres_wraps_the_seam_and_clamps_the_poles() -> Result<()> {
        let (width, height) = (8u32, 4u32);
        let texels: Vec<Vec3> =
            (0..width * height).map(|index| Vec3::new(index as f32, (index % 3) as f32, 1.0)).collect();
        let map = EnvMap::from_texels(width, height, texels.clone())?;
        for row in 0..height {
            for column in 0..width {
                let u = (column as f32 + 0.5) / width as f32;
                let v = (row as f32 + 0.5) / height as f32;
                assert_eq!(map.sample_uv(u, v, 0.0), texels[(row * width + column) as usize], "texel {column},{row}");
                let sampled = map.sample(direction(u, v), 0.0);
                let expected = texels[(row * width + column) as usize];
                assert!((sampled - expected).length() < 1e-5, "direction {u},{v}: {sampled:?} vs {expected:?}");
            }
        }
        assert_eq!(map.sample_uv(0.0, 0.375, 0.0), map.sample_uv(1.0, 0.375, 0.0), "the seam wraps in u");
        assert_eq!(map.sample(Vec3::Y, 0.0), (texels[3] + texels[4]) * 0.5, "the zenith reads row 0");
        assert_eq!(map.sample(Vec3::NEG_Y, 0.0), (texels[27] + texels[28]) * 0.5, "the nadir reads the last row");
        let half = map.sample_uv(0.5, 0.5, 0.5);
        let expected = map.sample_uv(0.5, 0.5, 0.0).lerp(map.sample_uv(0.5, 0.5, 1.0), 0.5);
        assert_eq!(half, expected, "a fractional level blends floor and floor + 1");
        Ok(())
    }

    #[test]
    fn ldr_images_decode_to_linear_radiance_and_load_sniffs_the_format() -> Result<()> {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header().expect("header").write_image_data(&[255, 128, 0, 255, 0, 0, 255, 255]).expect("png");
        }
        let map = EnvMap::load(&png_bytes)?;
        assert_eq!((map.width, map.height), (2, 1));
        assert_eq!(
            map.texels,
            [Vec3::new(1.0, crate::scene::srgb_to_linear(128.0 / 255.0), 0.0), Vec3::new(0.0, 0.0, 1.0)]
        );
        assert_eq!(map.max_level(), 1.0);
        let radiance = rgbe_file(2, 2, &[[255, 0, 0, 129], [0, 255, 0, 129], [0, 0, 255, 129], [0, 0, 0, 0]], false);
        assert_eq!(
            EnvMap::load(&radiance)?.texels,
            [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ZERO].map(|axis| axis * (255.0 / 128.0))
        );
        let not_an_image = EnvMap::load(b"not an image").unwrap_err().message().to_owned();
        assert!(not_an_image.contains("an environment map is not a readable PNG, JPEG or WebP"), "{not_an_image}");
        Ok(())
    }

    #[test]
    fn from_texels_refuses_the_wrong_count_empty_and_oversized_maps() {
        assert!(
            EnvMap::from_texels(2, 2, vec![Vec3::ZERO; 3]).unwrap_err().message().contains("needs 4 texels, not 3")
        );
        assert!(EnvMap::from_texels(0, 2, vec![]).unwrap_err().message().contains("empty side"));
        assert!(EnvMap::from_texels(9000, 1, vec![]).unwrap_err().message().contains("over the limit"));
        assert!(EnvMap::from_texels(8192, 8192, vec![]).unwrap_err().message().contains("over the limit"));
        assert!(EnvMap::from_texels(1, 1, vec![Vec3::splat(f32::NAN)]).is_err());
        let huge = EnvMap::from_texels(1, 1, vec![Vec3::splat(1.0e20)]).expect("clamped to half float");
        assert_eq!(huge.texels[0], Vec3::splat(F16_MAX));
        assert_eq!(huge.max_level(), 0.0);
    }
}
