use std::fmt;

use crate::{FrameSize, MediaError};

/// An 8-bit RGBA frame with straight (unpremultiplied) alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    size: FrameSize,
    data: Vec<u8>,
}

impl Frame {
    /// Wraps an existing buffer. Its length must be exactly `width * height * 4`.
    pub fn new(size: FrameSize, data: Vec<u8>) -> Result<Self, MediaError> {
        let expected = size.rgba_len();
        if data.len() != expected {
            return Err(MediaError::invalid_frame(format!(
                "frame is {} bytes, expected {expected} for {size}",
                data.len()
            )));
        }
        Ok(Self { size, data })
    }

    /// A frame filled with one straight RGBA pixel value.
    pub fn filled(size: FrameSize, rgba: [u8; 4]) -> Self {
        let mut data = vec![0; size.rgba_len()];
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&rgba);
        }
        Self { size, data }
    }

    pub fn size(&self) -> FrameSize {
        self.size
    }

    pub fn data(&self) -> &[u8] {
        &self.data
    }

    pub fn into_data(self) -> Vec<u8> {
        self.data
    }
}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame").field("size", &self.size).field("bytes", &self.data.len()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_wrong_buffer_length() {
        let error = Frame::new(FrameSize::new(2, 2), vec![0; 15]).unwrap_err();
        assert_eq!(error.code(), crate::code::INVALID_FRAME);
    }

    #[test]
    fn filled_frame_has_every_pixel() {
        let frame = Frame::filled(FrameSize::new(2, 1), [1, 2, 3, 4]);
        assert_eq!(frame.data(), &[1, 2, 3, 4, 1, 2, 3, 4]);
    }
}
