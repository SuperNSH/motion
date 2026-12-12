#[cfg(target_os = "macos")]
use std::sync::OnceLock;
use std::{
    fmt,
    sync::{Arc, Mutex, MutexGuard},
};

use crate::{FrameSize, MediaError};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameLayout {
    Rgba,
    Nv12,
    Yuv420p,
}

impl FrameLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Rgba => "rgba",
            Self::Nv12 => "nv12",
            Self::Yuv420p => "yuv420p",
        }
    }

    pub fn is_4_2_0(self) -> bool {
        matches!(self, Self::Nv12 | Self::Yuv420p)
    }

    fn byte_len(self, size: FrameSize) -> usize {
        match self {
            Self::Rgba => size.rgba_len(),
            Self::Nv12 | Self::Yuv420p => size.pixel_count() * 3 / 2,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BufferPool {
    idle: Arc<Mutex<Vec<Vec<u8>>>>,
}

const POOL_IDLE_BUFFERS: usize = 16;

impl BufferPool {
    pub fn take(&self, len: usize) -> Vec<u8> {
        let mut idle = self.lock();
        let fits = idle
            .iter()
            .position(|buffer| buffer.len() == len)
            .or_else(|| idle.iter().position(|buffer| buffer.capacity() >= len));
        let Some(index) = fits else {
            drop(idle);
            return vec![0; len];
        };
        let mut buffer = idle.swap_remove(index);
        drop(idle);
        buffer.resize(len, 0);
        buffer
    }

    pub fn give(&self, buffer: Vec<u8>) {
        let mut idle = self.lock();
        if idle.len() < POOL_IDLE_BUFFERS {
            idle.push(buffer);
        }
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Vec<u8>>> {
        self.idle.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

struct Pixels {
    data: Vec<u8>,
    pool: Option<BufferPool>,
}

impl Drop for Pixels {
    fn drop(&mut self) {
        if let Some(pool) = self.pool.take()
            && self.data.capacity() > 0
        {
            pool.give(std::mem::take(&mut self.data));
        }
    }
}

enum FrameBacking {
    Bytes(Pixels),
    #[cfg(target_os = "macos")]
    ApplePixelBuffer {
        buffer: crate::apple::ApplePixelBuffer,
        rgba: OnceLock<Vec<u8>>,
    },
}

#[derive(Clone)]
pub struct Frame {
    size: FrameSize,
    layout: FrameLayout,
    pixels: Arc<FrameBacking>,
}

impl Frame {
    pub fn new(size: FrameSize, data: Vec<u8>) -> Result<Self, MediaError> {
        Self::wrap(size, FrameLayout::Rgba, data, None)
    }

    pub fn nv12(size: FrameSize, data: Vec<u8>) -> Result<Self, MediaError> {
        Self::wrap(size, FrameLayout::Nv12, data, None)
    }

    pub fn pooled(size: FrameSize, layout: FrameLayout, data: Vec<u8>, pool: &BufferPool) -> Result<Self, MediaError> {
        Self::wrap(size, layout, data, Some(pool.clone()))
    }

    pub fn filled(size: FrameSize, rgba: [u8; 4]) -> Self {
        let mut data = vec![0; size.rgba_len()];
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.copy_from_slice(&rgba);
        }
        Self { size, layout: FrameLayout::Rgba, pixels: Arc::new(FrameBacking::Bytes(Pixels { data, pool: None })) }
    }

    #[cfg(target_os = "macos")]
    pub fn from_apple_pixel_buffer(buffer: crate::apple::ApplePixelBuffer) -> Self {
        let size = buffer.size();
        Self {
            size,
            layout: FrameLayout::Rgba,
            pixels: Arc::new(FrameBacking::ApplePixelBuffer { buffer, rgba: OnceLock::new() }),
        }
    }

    #[cfg(target_os = "macos")]
    pub fn apple_pixel_buffer(&self) -> Option<&crate::apple::ApplePixelBuffer> {
        match &*self.pixels {
            FrameBacking::ApplePixelBuffer { buffer, .. } => Some(buffer),
            FrameBacking::Bytes(_) => None,
        }
    }

    fn wrap(size: FrameSize, layout: FrameLayout, data: Vec<u8>, pool: Option<BufferPool>) -> Result<Self, MediaError> {
        if layout.is_4_2_0() && !(size.width.is_multiple_of(2) && size.height.is_multiple_of(2)) {
            return Err(MediaError::invalid_frame(format!(
                "{} needs an even width and height, got {size}",
                layout.as_str()
            )));
        }
        let expected = layout.byte_len(size);
        if data.len() != expected {
            return Err(MediaError::invalid_frame(format!(
                "frame is {} bytes, expected {expected} for {size}",
                data.len()
            )));
        }
        Ok(Self { size, layout, pixels: Arc::new(FrameBacking::Bytes(Pixels { data, pool })) })
    }

    pub fn size(&self) -> FrameSize {
        self.size
    }

    pub fn layout(&self) -> FrameLayout {
        self.layout
    }

    pub fn data(&self) -> &[u8] {
        match &*self.pixels {
            FrameBacking::Bytes(pixels) => &pixels.data,
            #[cfg(target_os = "macos")]
            FrameBacking::ApplePixelBuffer { buffer, rgba } => {
                rgba.get_or_init(|| buffer.straight_rgba().unwrap_or_else(|_| vec![0; self.size.rgba_len()]))
            }
        }
    }

    pub fn byte_len(&self) -> usize {
        self.layout.byte_len(self.size)
    }

    pub fn into_data(self) -> Vec<u8> {
        match Arc::try_unwrap(self.pixels) {
            Ok(FrameBacking::Bytes(mut pixels)) => std::mem::take(&mut pixels.data),
            #[cfg(target_os = "macos")]
            Ok(backing) => Self { size: self.size, layout: self.layout, pixels: Arc::new(backing) }.data().to_vec(),
            Err(shared) => Self { size: self.size, layout: self.layout, pixels: shared }.data().to_vec(),
        }
    }
}

impl PartialEq for Frame {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size && self.layout == other.layout && self.data() == other.data()
    }
}

impl Eq for Frame {}

impl fmt::Debug for Frame {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Frame")
            .field("size", &self.size)
            .field("layout", &self.layout)
            .field("bytes", &self.byte_len())
            .finish()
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

    #[test]
    fn nv12_frames_are_three_halves_of_a_byte_a_pixel_and_need_even_sizes() {
        let frame = Frame::nv12(FrameSize::new(4, 2), vec![0; 12]).unwrap();
        assert_eq!(frame.layout(), FrameLayout::Nv12);
        assert_eq!(Frame::nv12(FrameSize::new(3, 2), vec![0; 9]).unwrap_err().code(), crate::code::INVALID_FRAME);
    }

    #[test]
    fn clones_share_one_buffer() {
        let frame = Frame::filled(FrameSize::new(2, 2), [9, 9, 9, 255]);
        let copy = frame.clone();
        assert!(Arc::ptr_eq(&frame.pixels, &copy.pixels));
        assert_eq!(copy, frame);
    }

    #[test]
    fn a_dropped_frame_returns_its_buffer_to_the_pool_once_the_last_clone_is_gone() {
        let pool = BufferPool::default();
        let size = FrameSize::new(2, 2);
        let frame = Frame::pooled(size, FrameLayout::Rgba, pool.take(16), &pool).unwrap();
        let address = frame.data().as_ptr();
        let copy = frame.clone();
        drop(frame);
        let fresh = pool.take(16);
        assert_ne!(fresh.as_ptr(), address, "a live clone keeps the buffer");
        drop(fresh);
        drop(copy);
        let reused = pool.take(16);
        assert_eq!(reused.as_ptr(), address, "the last drop gives the buffer back");
    }

    #[test]
    fn the_pool_hands_out_a_buffer_of_the_asked_length_before_one_it_must_grow() {
        let pool = BufferPool::default();
        let (large, small) = (pool.take(24), pool.take(16));
        let (large_address, small_address) = (large.as_ptr(), small.as_ptr());
        pool.give(large);
        pool.give(small);
        let again = pool.take(24);
        assert_eq!(again.as_ptr(), large_address, "the buffer already 24 bytes long is reused");
        let small_again = pool.take(16);
        assert_eq!(small_again.as_ptr(), small_address);
    }

    #[test]
    fn yuv420p_frames_are_three_halves_of_a_byte_a_pixel_and_need_even_sizes() {
        let size = FrameSize::new(4, 2);
        let frame = Frame::pooled(size, FrameLayout::Yuv420p, vec![0; 12], &BufferPool::default()).unwrap();
        assert_eq!((frame.layout(), frame.byte_len()), (FrameLayout::Yuv420p, 12));
        let odd = Frame::pooled(FrameSize::new(3, 2), FrameLayout::Yuv420p, vec![0; 9], &BufferPool::default());
        assert_eq!(odd.unwrap_err().code(), crate::code::INVALID_FRAME);
    }

    #[test]
    fn into_data_copies_only_a_shared_buffer() {
        let frame = Frame::filled(FrameSize::new(1, 1), [1, 2, 3, 4]);
        let copy = frame.clone();
        assert_eq!(frame.into_data(), vec![1, 2, 3, 4]);
        assert_eq!(copy.into_data(), vec![1, 2, 3, 4]);
    }
}
