//! Straight RGBA to 8-bit BT.709 limited-range NV12 for the native encoders. Colour is composited over black first,
//! as the other outputs do. The conversion is integer arithmetic with coefficients scaled by 1024.

use crate::{Frame, MediaError};

const LUMA_PADDING: u8 = 16;
const CHROMA_PADDING: u8 = 128;

/// Y, Cb and Cr planes, each one byte per sample, rows packed with no padding.
struct Planes {
    y: Vec<u8>,
    cb: Vec<u8>,
    cr: Vec<u8>,
}

/// NV12 with rows of `stride` bytes: the Y plane, then the interleaved Cb and Cr plane. Bytes past each row's
/// pixels are padding, set to black. `stride` is at least the frame width.
pub(crate) fn nv12(frame: &Frame, stride: usize) -> Result<Vec<u8>, MediaError> {
    let size = frame.size();
    let (width, height) = (size.width as usize, size.height as usize);
    if stride < width {
        return Err(MediaError::invalid_config(format!(
            "NV12 stride {stride} is shorter than the {width} pixels of a row"
        )));
    }
    let planes = planes(frame)?;
    let mut out = Vec::with_capacity(stride * height * 3 / 2);
    for row in planes.y.chunks_exact(width) {
        out.extend_from_slice(row);
        out.resize(out.len() + stride - width, LUMA_PADDING);
    }
    let chroma_width = width / 2;
    for row in 0..height / 2 {
        for column in 0..chroma_width {
            let index = row * chroma_width + column;
            out.push(planes.cb[index]);
            out.push(planes.cr[index]);
        }
        out.resize(out.len() + stride - width, CHROMA_PADDING);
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
        assert_eq!(nv12(&frame(size, [255, 255, 255, 255]), 2).unwrap(), [235, 235, 235, 235, 128, 128]);
        assert_eq!(nv12(&frame(size, [0, 0, 0, 255]), 2).unwrap(), [16, 16, 16, 16, 128, 128]);
    }

    #[test]
    fn primaries_match_bt709() {
        // Pure red: Y 16 + 219 * 0.2126 = 62.6 and Cr 128 + 224 * 0.5 = 240; Cb about 102.
        assert_eq!(luma(255, 0, 0), 63);
        assert_eq!(chroma_red(255, 0, 0), 240);
        assert_eq!(chroma_blue(255, 0, 0), 102);
        // Pure green: Y 16 + 219 * 0.7152 = 172.6; Cb 41.7 and Cr 26.3.
        assert_eq!(luma(0, 255, 0), 173);
        assert_eq!(chroma_blue(0, 255, 0), 42);
        assert_eq!(chroma_red(0, 255, 0), 26);
    }

    #[test]
    fn transparent_pixels_are_black_and_half_alpha_is_half_grey() {
        let size = FrameSize::new(2, 2);
        assert_eq!(nv12(&frame(size, [255, 255, 255, 0]), 2).unwrap(), [16, 16, 16, 16, 128, 128]);
        // 255 * 128 / 255 = 128 over black, which is Y 126.
        assert_eq!(nv12(&frame(size, [255, 255, 255, 128]), 2).unwrap()[0], 126);
    }

    #[test]
    fn nv12_puts_the_chroma_pairs_after_luma() {
        let size = FrameSize::new(2, 2);
        let mut data = Vec::new();
        for colour in [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]] {
            data.extend_from_slice(&colour);
        }
        let out = nv12(&Frame::new(size, data).unwrap(), 2).unwrap();
        assert_eq!(out.len(), 6);
        assert_eq!(&out[..4], &[63, 173, 32, 235]);
        // Cb of the four pixels is 102, 42, 240, 128 and Cr is 240, 26, 118, 128: both means round to 128.
        assert_eq!(&out[4..], &[128, 128]);
    }

    #[test]
    fn padded_rows_keep_the_pixels_in_place() {
        // 98 pixels a row padded to 100 bytes, as GStreamer's rawvideoparse expects for NV12.
        let size = FrameSize::new(98, 62);
        let out = nv12(&frame(size, [255, 255, 255, 255]), 100).unwrap();
        assert_eq!(out.len(), 100 * 62 * 3 / 2);
        assert_eq!(out[0], 235);
        assert_eq!(&out[98..100], &[16, 16], "the first row's padding is black");
        assert_eq!(out[100 * 62], 128, "the chroma plane starts after the padded luma rows");
        assert_eq!(&out[100 * 62 + 98..100 * 62 + 100], &[128, 128], "chroma row padding is neutral");
    }

    #[test]
    fn rejects_odd_sizes_and_short_strides() {
        let error = nv12(&frame(FrameSize::new(3, 2), [0, 0, 0, 255]), 4).unwrap_err();
        assert_eq!(error.code(), crate::code::INVALID_CONFIG);
        assert!(nv12(&frame(FrameSize::new(2, 2), [0, 0, 0, 255]), 1).is_err());
    }
}
