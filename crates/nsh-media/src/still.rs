use std::{
    fs::File,
    io::Write,
    path::{Path, PathBuf},
};

use crate::{Frame, MediaError};

/// Writes a lossless PNG with an 8-bit RGBA color type.
pub fn write_png(path: impl AsRef<Path>, frame: &Frame) -> Result<(), MediaError> {
    let path = path.as_ref();
    let file = File::create(path).map_err(|error| MediaError::io(format!("create {}", path.display()), error))?;
    png_into(file, frame)
}

/// The PNG bytes `write_png` would write.
pub fn encode_png(frame: &Frame) -> Result<Vec<u8>, MediaError> {
    let mut bytes = Vec::new();
    png_into(&mut bytes, frame)?;
    Ok(bytes)
}

fn png_into(writer: impl Write, frame: &Frame) -> Result<(), MediaError> {
    let size = frame.size();
    let mut encoder = png::Encoder::new(writer, size.width, size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum StillFormat {
    Png,
    Jpeg { quality: u8 },
}

/// An image sequence directory: `frame-00000.png` (or `.jpg`), zero-padded to five digits.
#[derive(Clone, Debug)]
pub struct ImageSequence {
    dir: PathBuf,
    format: StillFormat,
}

impl ImageSequence {
    pub fn png(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into(), format: StillFormat::Png }
    }

    pub fn jpeg(dir: impl Into<PathBuf>, quality: u8) -> Self {
        Self { dir: dir.into(), format: StillFormat::Jpeg { quality } }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The file for `index`, without touching the filesystem.
    pub fn path_for(&self, index: u64) -> PathBuf {
        let extension = match self.format {
            StillFormat::Png => "png",
            StillFormat::Jpeg { .. } => "jpg",
        };
        self.dir.join(format!("frame-{index:05}.{extension}"))
    }

    /// Writes one frame, creating the directory when needed. Returns the written path.
    pub fn write(&self, index: u64, frame: &Frame) -> Result<PathBuf, MediaError> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|error| MediaError::io(format!("create {}", self.dir.display()), error))?;
        let path = self.path_for(index);
        match self.format {
            StillFormat::Png => write_png(&path, frame)?,
            StillFormat::Jpeg { quality } => write_jpeg(&path, frame, quality)?,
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
}
