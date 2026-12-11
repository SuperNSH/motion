//! Straight and premultiplied RGBA to 8-bit BT.709 limited-range NV12, for the painters' NV12 output and the native
//! encoders. Straight colour is composited over black first, as the other outputs are. The conversion is integer
//! arithmetic with coefficients scaled by 1024.

use crate::MediaError;

#[cfg(any(target_os = "linux", target_os = "windows", test))]
use crate::Frame;

#[cfg(any(target_os = "linux", target_os = "windows", test))]
const LUMA_PADDING: u8 = 16;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const CHROMA_PADDING: u8 = 128;

pub fn nv12_from_premultiplied(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    convert::<false>(rgba, width, height, out)
}

pub fn nv12_from_straight(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    convert::<true>(rgba, width, height, out)
}

/// NV12 with rows of `stride` bytes: the Y plane, then the interleaved Cb and Cr plane. Bytes past each row's pixels are padding, set to black. `stride` is at least the frame width.
#[cfg(any(target_os = "linux", target_os = "windows", test))]
pub(crate) fn nv12(frame: &Frame, stride: usize) -> Result<Vec<u8>, MediaError> {
    let size = frame.size();
    let (width, height) = (size.width as usize, size.height as usize);
    if stride < width {
        return Err(MediaError::invalid_config(format!(
            "NV12 stride {stride} is shorter than the {width} pixels of a row"
        )));
    }
    let mut packed = vec![0; width * height * 3 / 2];
    nv12_from_straight(frame.data(), width, height, &mut packed)?;
    let (luma, chroma) = packed.split_at(width * height);
    let mut out = Vec::with_capacity(stride * height * 3 / 2);
    for row in luma.chunks_exact(width) {
        out.extend_from_slice(row);
        out.resize(out.len() + stride - width, LUMA_PADDING);
    }
    for row in chroma.chunks_exact(width) {
        out.extend_from_slice(row);
        out.resize(out.len() + stride - width, CHROMA_PADDING);
    }
    Ok(out)
}

fn convert<const OVER_BLACK: bool>(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(MediaError::invalid_config(format!("4:2:0 needs an even width and height, got {width}x{height}")));
    }
    let row = width * 4;
    let luma_len = width * height;
    if rgba.len() != row * height || out.len() != luma_len * 3 / 2 {
        return Err(MediaError::invalid_frame(format!(
            "a {width}x{height} NV12 conversion reads {} RGBA bytes and writes {} bytes, got {} and {}",
            row * height,
            luma_len * 3 / 2,
            rgba.len(),
            out.len()
        )));
    }
    let (luma, chroma) = out.split_at_mut(luma_len);
    for pair in 0..height / 2 {
        let top = rgba[2 * pair * row..(2 * pair + 1) * row].as_chunks::<4>().0;
        let bottom = rgba[(2 * pair + 1) * row..(2 * pair + 2) * row].as_chunks::<4>().0;
        let (luma_top, luma_bottom) = luma[2 * pair * width..(2 * pair + 2) * width].split_at_mut(width);
        for ((dst_top, dst_bottom), (src_top, src_bottom)) in
            luma_top.iter_mut().zip(luma_bottom.iter_mut()).zip(top.iter().zip(bottom))
        {
            *dst_top = luma_of::<OVER_BLACK>(*src_top);
            *dst_bottom = luma_of::<OVER_BLACK>(*src_bottom);
        }
        let chroma_row = chroma[pair * width..(pair + 1) * width].as_chunks_mut::<2>().0;
        for (column, out_pair) in chroma_row.iter_mut().enumerate() {
            let x = 2 * column;
            *out_pair = chroma_of::<OVER_BLACK>([top[x], top[x + 1], bottom[x], bottom[x + 1]]);
        }
    }
    Ok(())
}

#[inline(always)]
fn rgb_of<const OVER_BLACK: bool>(pixel: [u8; 4]) -> [i32; 3] {
    let alpha = u32::from(pixel[3]);
    [0, 1, 2].map(|channel| {
        let value = u32::from(pixel[channel]);
        if OVER_BLACK { ((value * alpha + 127) / 255) as i32 } else { value as i32 }
    })
}

#[inline(always)]
fn luma_of<const OVER_BLACK: bool>(pixel: [u8; 4]) -> u8 {
    let [r, g, b] = rgb_of::<OVER_BLACK>(pixel);
    luma(r, g, b) as u8
}

#[inline(always)]
fn chroma_of<const OVER_BLACK: bool>(block: [[u8; 4]; 4]) -> [u8; 2] {
    let (mut sum_blue, mut sum_red) = (0, 0);
    for pixel in block {
        let [r, g, b] = rgb_of::<OVER_BLACK>(pixel);
        sum_blue += chroma_blue(r, g, b);
        sum_red += chroma_red(r, g, b);
    }
    [((sum_blue + 2) / 4) as u8, ((sum_red + 2) / 4) as u8]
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

    fn lcg_bytes(len: usize, seed: u32) -> Vec<u8> {
        let mut state = seed;
        (0..len)
            .map(|_| {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (state >> 24) as u8
            })
            .collect()
    }

    fn scalar_reference(rgba: &[u8], width: usize, height: usize, over_black: bool) -> Vec<u8> {
        let channels = |x: usize, y: usize| -> [i32; 3] {
            let pixel = &rgba[(y * width + x) * 4..][..4];
            let alpha = if over_black { i32::from(pixel[3]) } else { 255 };
            [0, 1, 2].map(|channel| (i32::from(pixel[channel]) * alpha + 127) / 255)
        };
        let mut out = vec![0u8; width * height * 3 / 2];
        for y in 0..height {
            for x in 0..width {
                let [r, g, b] = channels(x, y);
                out[y * width + x] = (16 + ((187 * r + 629 * g + 63 * b + 512) >> 10)) as u8;
            }
        }
        for block_y in 0..height / 2 {
            for block_x in 0..width / 2 {
                let (mut blue, mut red) = (0, 0);
                for (dy, dx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                    let [r, g, b] = channels(2 * block_x + dx, 2 * block_y + dy);
                    blue += 128 + ((-103 * r - 347 * g + 450 * b + 512) >> 10);
                    red += 128 + ((450 * r - 409 * g - 41 * b + 512) >> 10);
                }
                let at = width * height + block_y * width + 2 * block_x;
                out[at] = ((blue + 2) / 4) as u8;
                out[at + 1] = ((red + 2) / 4) as u8;
            }
        }
        out
    }

    fn gradient(width: usize, height: usize) -> Vec<u8> {
        (0..width * height)
            .flat_map(|index| {
                let (x, y) = (index % width, index / width);
                [
                    (x * 255 / (width - 1)) as u8,
                    (y * 255 / (height - 1)) as u8,
                    ((x + y) * 255 / (width + height - 2)) as u8,
                    (255 - x * 10) as u8,
                ]
            })
            .collect()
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

    #[test]
    fn the_converter_matches_the_scalar_reference_on_random_and_gradient_pixels() {
        let (width, height) = (18, 10);
        let random = lcg_bytes(width * height * 4, 7);
        let ramp = gradient(width, height);
        for data in [&random, &ramp] {
            let mut premultiplied = vec![0; width * height * 3 / 2];
            nv12_from_premultiplied(data, width, height, &mut premultiplied).unwrap();
            assert_eq!(premultiplied, scalar_reference(data, width, height, false));
            let mut straight = vec![0; width * height * 3 / 2];
            nv12_from_straight(data, width, height, &mut straight).unwrap();
            assert_eq!(straight, scalar_reference(data, width, height, true));
        }
    }

    #[test]
    fn straight_pixels_convert_as_their_premultiplied_values_do() {
        let (width, height) = (18, 10);
        let straight = gradient(width, height);
        let premultiplied: Vec<u8> = straight
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|pixel| {
                let alpha = u32::from(pixel[3]);
                [0, 1, 2, 3].map(|channel| {
                    if channel == 3 { pixel[3] } else { ((u32::from(pixel[channel]) * alpha + 127) / 255) as u8 }
                })
            })
            .collect();
        let mut from_straight = vec![0; width * height * 3 / 2];
        let mut from_premultiplied = vec![0; width * height * 3 / 2];
        nv12_from_straight(&straight, width, height, &mut from_straight).unwrap();
        nv12_from_premultiplied(&premultiplied, width, height, &mut from_premultiplied).unwrap();
        assert_eq!(from_straight, from_premultiplied);
    }

    #[test]
    fn opaque_pixels_are_the_same_either_way() {
        let (width, height) = (8, 6);
        let mut opaque = lcg_bytes(width * height * 4, 11);
        for pixel in opaque.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        let mut straight = vec![0; width * height * 3 / 2];
        let mut premultiplied = vec![0; width * height * 3 / 2];
        nv12_from_straight(&opaque, width, height, &mut straight).unwrap();
        nv12_from_premultiplied(&opaque, width, height, &mut premultiplied).unwrap();
        assert_eq!(straight, premultiplied);
    }

    #[test]
    fn the_converter_refuses_odd_sizes_and_mismatched_buffers() {
        let mut out = vec![0; 3 * 2 * 3 / 2];
        assert!(nv12_from_premultiplied(&[0; 3 * 2 * 4], 3, 2, &mut out).is_err());
        let mut out = vec![0; 4 * 2 * 3 / 2];
        assert_eq!(
            nv12_from_premultiplied(&[0; 4 * 2 * 4 - 1], 4, 2, &mut out).unwrap_err().code(),
            crate::code::INVALID_FRAME
        );
    }
}
