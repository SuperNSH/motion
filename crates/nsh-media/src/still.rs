use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

use crate::{Frame, FrameSize, MediaError};

/// Writes a lossless PNG with an 8-bit RGBA color type.
pub fn write_png(path: impl AsRef<Path>, frame: &Frame) -> Result<(), MediaError> {
    png_file(path.as_ref(), frame, png::Compression::default())
}

/// The PNG bytes `write_png` would write.
pub fn encode_png(frame: &Frame) -> Result<Vec<u8>, MediaError> {
    let mut bytes = Vec::new();
    png_into(&mut bytes, frame, png::Compression::default())?;
    Ok(bytes)
}

fn png_file(path: &Path, frame: &Frame, compression: png::Compression) -> Result<(), MediaError> {
    let file = File::create(path).map_err(|error| MediaError::io(format!("create {}", path.display()), error))?;
    png_into(file, frame, compression)
}

fn png_into(writer: impl Write, frame: &Frame, compression: png::Compression) -> Result<(), MediaError> {
    let size = frame.size();
    let mut encoder = png::Encoder::new(writer, size.width, size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(compression);
    let mut writer = encoder.write_header().map_err(MediaError::Png)?;
    writer.write_image_data(frame.data()).map_err(MediaError::Png)?;
    writer.finish().map_err(MediaError::Png)
}

/// Writes a JPEG. Alpha is dropped; `quality` is the usual 1-100 scale.
pub fn write_jpeg(path: impl AsRef<Path>, frame: &Frame, quality: u8) -> Result<(), MediaError> {
    let path = path.as_ref();
    jpeg_dimensions(frame)?;
    let file = File::create(path).map_err(|error| MediaError::io(format!("create {}", path.display()), error))?;
    jpeg_into(file, frame, quality)
}

/// The JPEG bytes `write_jpeg` would write.
pub fn encode_jpeg(frame: &Frame, quality: u8) -> Result<Vec<u8>, MediaError> {
    let mut bytes = Vec::new();
    jpeg_into(&mut bytes, frame, quality)?;
    Ok(bytes)
}

fn jpeg_into(writer: impl jpeg_encoder::JfifWrite, frame: &Frame, quality: u8) -> Result<(), MediaError> {
    let (width, height) = jpeg_dimensions(frame)?;
    jpeg_encoder::Encoder::new(writer, quality)
        .encode(frame.data(), width, height, jpeg_encoder::ColorType::Rgba)
        .map_err(MediaError::Jpeg)
}

/// The frame's size as JPEG's 16-bit dimensions, or an error when a side does not fit.
fn jpeg_dimensions(frame: &Frame) -> Result<(u16, u16), MediaError> {
    let size = frame.size();
    let width = u16::try_from(size.width)
        .map_err(|_| MediaError::invalid_frame(format!("JPEG width {} exceeds 65535", size.width)))?;
    let height = u16::try_from(size.height)
        .map_err(|_| MediaError::invalid_frame(format!("JPEG height {} exceeds 65535", size.height)))?;
    Ok((width, height))
}

/// Composites straight RGBA over opaque black into an opaque frame. The frame already holds its background (the
/// painter clears to it), so only black is added underneath. Outputs without alpha store the result.
pub fn flatten_over_black(frame: &Frame) -> Result<Frame, MediaError> {
    let mut data = frame.data().to_vec();
    for pixel in data.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * alpha + 127) / 255) as u8;
        }
        pixel[3] = 255;
    }
    Frame::new(frame.size(), data)
}

pub fn crop(frame: &Frame, x: u32, y: u32, width: u32, height: u32) -> Result<Frame, MediaError> {
    let size = frame.size();
    let inside = width > 0
        && height > 0
        && x.checked_add(width).is_some_and(|right| right <= size.width)
        && y.checked_add(height).is_some_and(|bottom| bottom <= size.height);
    if !inside {
        return Err(MediaError::invalid_frame(format!(
            "crop {x},{y},{width},{height} does not fit in the {size} frame"
        )));
    }
    let row_bytes = width as usize * 4;
    let mut data = Vec::with_capacity(row_bytes * height as usize);
    for row in y..y + height {
        let start = (row as usize * size.width as usize + x as usize) * 4;
        data.extend_from_slice(&frame.data()[start..start + row_bytes]);
    }
    Frame::new(FrameSize::new(width, height), data)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StillFormat {
    Png,
    Jpeg { quality: u8 },
    WebP { quality: u8 },
}

impl StillFormat {
    fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png"],
            Self::Jpeg { .. } => &["jpg", "jpeg"],
            Self::WebP { .. } => &["webp"],
        }
    }

    fn default_extension(self) -> &'static str {
        self.extensions()[0]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FramePattern {
    prefix: String,
    width: usize,
    suffix: String,
}

impl FramePattern {
    fn parse(pattern: &str) -> Option<Self> {
        let start = pattern.find('%')?;
        let rest = &pattern[start + 1..];
        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
        let suffix = rest[digits..].strip_prefix('d')?;
        if suffix.contains('%') {
            return None;
        }
        let width = if digits == 0 { 0 } else { rest[..digits].parse().ok()? };
        if width > 12 {
            return None;
        }
        Some(Self { prefix: pattern[..start].to_owned(), width, suffix: suffix.to_owned() })
    }

    fn name(&self, index: u64) -> String {
        format!("{}{index:0>width$}{}", self.prefix, self.suffix, width = self.width)
    }
}

/// An image sequence directory: `frame-00000.png` (or `.jpg`), zero-padded to five digits.
#[derive(Clone, Debug)]
pub struct ImageSequence {
    dir: PathBuf,
    format: StillFormat,
    pattern: Option<FramePattern>,
}

impl ImageSequence {
    pub fn png(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), format: StillFormat::Png, pattern: None }
    }

    pub fn jpeg(dir: impl Into<PathBuf>, quality: u8) -> Self {
        Self { dir: dir.into(), format: StillFormat::Jpeg { quality }, pattern: None }
    }

    pub fn webp(dir: impl Into<PathBuf>, quality: u8) -> Self {
        Self { dir: dir.into(), format: StillFormat::WebP { quality }, pattern: None }
    }

    pub fn with_pattern(mut self, pattern: &str) -> Result<Self, MediaError> {
        let parsed = FramePattern::parse(pattern).ok_or_else(|| {
            MediaError::invalid_config(format!(
                "frame pattern {pattern:?} needs one placeholder such as frame-%05d.{}",
                self.format.default_extension()
            ))
        })?;
        if pattern.contains(['/', '\\']) {
            return Err(MediaError::invalid_config(format!(
                "frame pattern {pattern:?} must be a file name, not a path"
            )));
        }
        let extension = parsed.suffix.strip_prefix('.').unwrap_or_default();
        if !self.format.extensions().contains(&extension) {
            return Err(MediaError::invalid_config(format!(
                "frame pattern {pattern:?} must end in .{}",
                self.format.extensions().join(" or .")
            )));
        }
        self.pattern = Some(parsed);
        Ok(self)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file for `index`, without touching the filesystem.
    pub fn path_for(&self, index: u64) -> PathBuf {
        let name = match &self.pattern {
            Some(pattern) => pattern.name(index),
            None => format!("frame-{index:05}.{}", self.format.default_extension()),
        };
        self.dir.join(name)
    }

    /// Writes one frame, creating the directory when needed. Returns the written path.
    pub fn write(&self, index: u64, frame: &Frame) -> Result<PathBuf, MediaError> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|error| MediaError::io(format!("create {}", self.dir.display()), error))?;
        let path = self.path_for(index);
        match self.format {
            StillFormat::Png => png_file(&path, frame, png::Compression::Fast)?,
            StillFormat::Jpeg { quality } => write_jpeg(&path, frame, quality)?,
            StillFormat::WebP { quality } => {
                let bytes = crate::encode_webp(frame, quality)?;
                std::fs::write(&path, bytes)
                    .map_err(|error| MediaError::io(format!("write {}", path.display()), error))?;
            }
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameSize;

    #[test]
    fn path_uses_five_digit_pattern() {
        let sequence = ImageSequence::png("out/frames");
        assert_eq!(sequence.path_for(0), Path::new("out/frames/frame-00000.png"));
        assert_eq!(sequence.path_for(42), Path::new("out/frames/frame-00042.png"));
    }

    #[test]
    fn jpeg_path_uses_jpg() {
        let sequence = ImageSequence::jpeg("out", 90);
        assert_eq!(sequence.path_for(7), Path::new("out/frame-00007.jpg"));
    }

    #[test]
    fn flatten_over_black_composites_straight_alpha_over_black() {
        // The painter's translucent white arrives as [255, 255, 255, 128]: half of it over black.
        let size = FrameSize::new(3, 1);
        let frame = Frame::new(size, vec![255, 255, 255, 128, 255, 0, 0, 255, 0, 0, 0, 0]).unwrap();
        let flat = flatten_over_black(&frame).unwrap();
        assert_eq!(flat.data(), &[128, 128, 128, 255, 255, 0, 0, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn write_creates_directory_and_file() {
        let dir = tempfile::tempdir().unwrap();
        let sequence = ImageSequence::png(dir.path().join("frames"));
        let frame = Frame::filled(FrameSize::new(4, 4), [10, 20, 30, 255]);
        let path = sequence.write(3, &frame).unwrap();
        assert_eq!(path, dir.path().join("frames/frame-00003.png"));
        assert!(path.is_file());
    }

    #[test]
    fn a_frame_pattern_names_each_file() {
        let sequence = ImageSequence::png("out").with_pattern("shot-%04d.png").unwrap();
        assert_eq!(sequence.path_for(7), Path::new("out/shot-0007.png"));
        let plain = ImageSequence::jpeg("out", 90).with_pattern("x-%d.jpeg").unwrap();
        assert_eq!(plain.path_for(12), Path::new("out/x-12.jpeg"));
    }

    #[test]
    fn a_frame_pattern_needs_one_placeholder_a_file_name_and_the_format_extension() {
        assert!(ImageSequence::png("out").with_pattern("frame.png").is_err());
        assert!(ImageSequence::png("out").with_pattern("%d-%d.png").is_err());
        assert!(ImageSequence::png("out").with_pattern("sub/%d.png").is_err());
        assert!(ImageSequence::png("out").with_pattern("%d.jpg").is_err());
        assert!(ImageSequence::webp("out", 90).with_pattern("%d").is_err());
    }

    #[test]
    fn crop_keeps_the_region_row_by_row() {
        let data: Vec<u8> = (0..12u8).flat_map(|index| [index, index, index, 255]).collect();
        let frame = Frame::new(FrameSize::new(4, 3), data).unwrap();
        let cropped = crop(&frame, 1, 1, 2, 2).unwrap();
        assert_eq!((cropped.size().width, cropped.size().height), (2, 2));
        assert_eq!(cropped.data(), &[5, 5, 5, 255, 6, 6, 6, 255, 9, 9, 9, 255, 10, 10, 10, 255]);
    }

    #[test]
    fn crop_outside_the_frame_is_refused() {
        let frame = Frame::filled(FrameSize::new(4, 3), [0, 0, 0, 255]);
        assert!(crop(&frame, 3, 0, 2, 1).is_err());
        assert!(crop(&frame, 0, 0, 0, 1).is_err());
        assert!(crop(&frame, u32::MAX, 0, 2, 1).is_err());
    }
}
