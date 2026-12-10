//! Straight RGBA to 8-bit 4:2:0 YCbCr for the native encoders: BT.709, limited range.
//! Colour is composited over black first, as the other outputs do. The conversion is integer
//! arithmetic with coefficients scaled by 1024, so it gives the same bytes on every platform.

use crate::{Frame, MediaError};

/// Y, Cb and Cr planes; chroma is subsampled by two in each direction.
struct Planes {
    y: Vec<u8>,
    cb: Vec<u8>,
    cr: Vec<u8>,
}

/// NV12: the Y plane, then Cb and Cr interleaved in one plane at half size.
pub(crate) fn nv12(frame: &Frame) -> Result<Vec<u8>, MediaError> {
    let planes = planes(frame)?;
    let mut out = planes.y;
    out.reserve(planes.cb.len() * 2);
    for (cb, cr) in planes.cb.into_iter().zip(planes.cr) {
        out.push(cb);
        out.push(cr);
    }
    Ok(out)
}

fn planes(frame: &Frame) -> Result<Planes, MediaError> {
    let size = frame.size();
    if !size.width.is_multiple_of(2) || !size.height.is_multiple_of(2) {
        return Err(MediaError::invalid_config(format!("4:2:0 needs an even width and height, got {size}")));
    }
    let (width, height) = (size.width as usize, size.height as usize);
    let (chroma_width, chroma_height) = (width / 2, height / 2);
    let rgba = frame.data();
    let mut y = Vec::with_capacity(width * height);
    for pixel in rgba.as_chunks::<4>().0 {
        let [r, g, b] = composite(pixel);
        y.push(luma(i32::from(r), i32::from(g), i32::from(b)) as u8);
    }
    let mut cb = Vec::with_capacity(chroma_width * chroma_height);
    let mut cr = Vec::with_capacity(chroma_width * chroma_height);
    for row in 0..chroma_height {
        for column in 0..chroma_width {
            // The chroma of a 2x2 block is the mean of its four pixels' chroma, rounded.
            let (mut sum_cb, mut sum_cr) = (0, 0);
            for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let index = (2 * row + dy) * width + 2 * column + dx;
                let [r, g, b] = composite(&rgba[index * 4..index * 4 + 4]);
                let (r, g, b) = (i32::from(r), i32::from(g), i32::from(b));
                sum_cb += chroma_blue(r, g, b);
                sum_cr += chroma_red(r, g, b);
            }
            cb.push(((sum_cb + 2) / 4) as u8);
            cr.push(((sum_cr + 2) / 4) as u8);
        }
    }
    Ok(Planes { y, cb, cr })
}

/// Channels over black: `channel * alpha / 255`, rounded to nearest.
fn composite(pixel: &[u8]) -> [u8; 3] {
    let alpha = u32::from(pixel[3]);
    [0, 1, 2].map(|channel| ((u32::from(pixel[channel]) * alpha + 127) / 255) as u8)
}

/// Limited-range luma: 16 for black, 235 for white.
fn luma(r: i32, g: i32, b: i32) -> i32 {
    16 + ((187 * r + 629 * g + 63 * b + 512) >> 10)
}

/// Limited-range Cb: 128 for every grey.
fn chroma_blue(r: i32, g: i32, b: i32) -> i32 {
    128 + ((-103 * r - 347 * g + 450 * b + 512) >> 10)
}

/// Limited-range Cr: 128 for every grey.
fn chroma_red(r: i32, g: i32, b: i32) -> i32 {
    128 + ((450 * r - 409 * g - 41 * b + 512) >> 10)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::FrameSize;

    fn frame(size: FrameSize, rgba: [u8; 4]) -> Frame {
        Frame::filled(size, rgba)
    }

    #[test]
    fn white_and_black_hit_the_limited_range_ends() {
        let size = FrameSize::new(2, 2);
        assert_eq!(nv12(&frame(size, [255, 255, 255, 255])).unwrap(), [235, 235, 235, 235, 128, 128]);
        assert_eq!(nv12(&frame(size, [0, 0, 0, 255])).unwrap(), [16, 16, 16, 16, 128, 128]);
    }

    #[test]
    fn primaries_match_bt709() {
        // Pure red: Y 16 + 219 * 0.2126 = 62.6 and Cr 128 + 224 * 0.5 = 240; Cb about 102.
        assert_eq!(luma(255, 0, 0), 63);
        assert_eq!(chroma_red(255, 0, 0), 240);
        assert_eq!(chroma_blue(255, 0, 0), 102);
        // Pure green: Y 16 + 219 * 0.7152 = 172.6; Cb 41.7 and Cr 26.3 (as 128 - 86 and 128 - 102).
        assert_eq!(luma(0, 255, 0), 173);
        assert_eq!(chroma_blue(0, 255, 0), 42);
        assert_eq!(chroma_red(0, 255, 0), 26);
    }

    #[test]
    fn transparent_pixels_are_black_and_half_alpha_is_half_grey() {
        let size = FrameSize::new(2, 2);
        assert_eq!(nv12(&frame(size, [255, 255, 255, 0])).unwrap(), [16, 16, 16, 16, 128, 128]);
        // 255 * 128 / 255 = 128 over black, which is Y 126.
        assert_eq!(nv12(&frame(size, [255, 255, 255, 128])).unwrap()[0], 126);
    }

    #[test]
    fn nv12_puts_the_chroma_pairs_after_luma() {
        let size = FrameSize::new(2, 2);
        let mut data = Vec::new();
        for colour in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]] {
            data.extend_from_slice(&colour);
        }
        let out = nv12(&Frame::new(size, data).unwrap()).unwrap();
        assert_eq!(out.len(), 6);
        assert_eq!(&out[..4], &[63, 173, 32, 235]);
        // The chroma of the 2x2 block is the mean of the four pixels' chroma, rounded: Cb 128 and Cr 128.
        assert_eq!(&out[4..], &[128, 128]);
    }

    #[test]
    fn rejects_odd_sizes() {
        let error = nv12(&frame(FrameSize::new(3, 2), [0, 0, 0, 255])).unwrap_err();
        assert_eq!(error.code(), crate::code::INVALID_CONFIG);
        assert!(nv12(&frame(FrameSize::new(2, 3), [0, 0, 0, 255])).is_err());
    }
}
