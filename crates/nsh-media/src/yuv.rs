use crate::MediaError;

#[cfg(any(target_os = "linux", target_os = "windows", test))]
use crate::Frame;

#[cfg(any(target_os = "linux", target_os = "windows", test))]
const LUMA_PADDING: u8 = 16;
#[cfg(any(target_os = "linux", target_os = "windows", test))]
const CHROMA_PADDING: u8 = 128;

pub fn nv12_from_premultiplied(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    convert::<false, false>(rgba, width, height, out)
}

pub fn nv12_from_straight(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    convert::<true, false>(rgba, width, height, out)
}

pub fn yuv420p_from_premultiplied(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    convert::<false, true>(rgba, width, height, out)
}

pub fn yuv420p_from_straight(rgba: &[u8], width: usize, height: usize, out: &mut [u8]) -> Result<(), MediaError> {
    convert::<true, true>(rgba, width, height, out)
}

enum ChromaRow<'a> {
    Interleaved(&'a mut [u8]),
    Planar(&'a mut [u8], &'a mut [u8]),
}

impl ChromaRow<'_> {
    #[inline(always)]
    fn put(&mut self, column: usize, [blue, red]: [u8; 2]) {
        match self {
            Self::Interleaved(row) => {
                row[2 * column] = blue;
                row[2 * column + 1] = red;
            }
            Self::Planar(blues, reds) => {
                blues[column] = blue;
                reds[column] = red;
            }
        }
    }

    fn from(&mut self, column: usize) -> ChromaRow<'_> {
        match self {
            Self::Interleaved(row) => ChromaRow::Interleaved(&mut row[2 * column..]),
            Self::Planar(blues, reds) => ChromaRow::Planar(&mut blues[column..], &mut reds[column..]),
        }
    }
}

fn chroma_row<const PLANAR: bool>(chroma: &mut [u8], width: usize, pair: usize) -> ChromaRow<'_> {
    if PLANAR {
        let (blues, reds) = chroma.split_at_mut(chroma.len() / 2);
        let half = width / 2;
        ChromaRow::Planar(&mut blues[pair * half..(pair + 1) * half], &mut reds[pair * half..(pair + 1) * half])
    } else {
        ChromaRow::Interleaved(&mut chroma[pair * width..(pair + 1) * width])
    }
}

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

fn convert<const OVER_BLACK: bool, const PLANAR: bool>(
    rgba: &[u8],
    width: usize,
    height: usize,
    out: &mut [u8],
) -> Result<(), MediaError> {
    if !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(MediaError::invalid_config(format!("4:2:0 needs an even width and height, got {width}x{height}")));
    }
    let row = width * 4;
    let luma_len = width * height;
    if rgba.len() != row * height || out.len() != luma_len * 3 / 2 {
        return Err(MediaError::invalid_frame(format!(
            "a {width}x{height} 4:2:0 conversion reads {} RGBA bytes and writes {} bytes, got {} and {}",
            row * height,
            luma_len * 3 / 2,
            rgba.len(),
            out.len()
        )));
    }
    #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
    {
        // SAFETY: `cfg(target_feature = "neon")` guarantees NEON support on this target.
        unsafe { simd_neon::convert::<OVER_BLACK, PLANAR>(rgba, width, height, out) };
    }

    #[cfg(target_arch = "x86_64")]
    if std::arch::is_x86_feature_detected!("avx2") {
        // SAFETY: `is_x86_feature_detected!("avx2")` guarantees AVX2 support on this CPU.
        unsafe { simd_avx2::convert::<OVER_BLACK, PLANAR>(rgba, width, height, out) };
    } else {
        convert_scalar::<OVER_BLACK, PLANAR>(rgba, width, height, out);
    }

    #[cfg(not(any(all(target_arch = "aarch64", target_feature = "neon"), target_arch = "x86_64")))]
    convert_scalar::<OVER_BLACK, PLANAR>(rgba, width, height, out);

    Ok(())
}

#[cfg(any(test, not(all(target_arch = "aarch64", target_feature = "neon"))))]
fn convert_scalar<const OVER_BLACK: bool, const PLANAR: bool>(
    rgba: &[u8],
    width: usize,
    height: usize,
    out: &mut [u8],
) {
    let row = width * 4;
    let (luma, chroma) = out.split_at_mut(width * height);
    for pair in 0..height / 2 {
        let top = rgba[2 * pair * row..(2 * pair + 1) * row].as_chunks::<4>().0;
        let bottom = rgba[(2 * pair + 1) * row..(2 * pair + 2) * row].as_chunks::<4>().0;
        let (luma_top, luma_bottom) = luma[2 * pair * width..(2 * pair + 2) * width].split_at_mut(width);
        let chroma = chroma_row::<PLANAR>(chroma, width, pair);
        convert_pair_scalar::<OVER_BLACK>(top, bottom, luma_top, luma_bottom, chroma);
    }
}

#[inline(always)]
fn convert_pair_scalar<const OVER_BLACK: bool>(
    top: &[[u8; 4]],
    bottom: &[[u8; 4]],
    luma_top: &mut [u8],
    luma_bottom: &mut [u8],
    mut chroma: ChromaRow<'_>,
) {
    for ((dst_top, dst_bottom), (src_top, src_bottom)) in
        luma_top.iter_mut().zip(luma_bottom.iter_mut()).zip(top.iter().zip(bottom))
    {
        *dst_top = luma_of::<OVER_BLACK>(*src_top);
        *dst_bottom = luma_of::<OVER_BLACK>(*src_bottom);
    }
    for column in 0..top.len() / 2 {
        let x = 2 * column;
        chroma.put(column, chroma_of::<OVER_BLACK>([top[x], top[x + 1], bottom[x], bottom[x + 1]]));
    }
}

#[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
mod simd_neon {
    use std::arch::aarch64::*;

    use super::{ChromaRow, chroma_row, convert_pair_scalar};

    struct Eval16 {
        y: uint8x16_t,
        cb_lo: int16x8_t,
        cr_lo: int16x8_t,
        cb_hi: int16x8_t,
        cr_hi: int16x8_t,
    }

    #[target_feature(enable = "neon")]
    pub(super) unsafe fn convert<const OVER_BLACK: bool, const PLANAR: bool>(
        rgba: &[u8],
        width: usize,
        height: usize,
        out: &mut [u8],
    ) {
        let row = width * 4;
        let (luma, chroma) = out.split_at_mut(width * height);
        for pair in 0..height / 2 {
            let top = rgba[2 * pair * row..(2 * pair + 1) * row].as_chunks::<4>().0;
            let bottom = rgba[(2 * pair + 1) * row..(2 * pair + 2) * row].as_chunks::<4>().0;
            let (luma_top, luma_bottom) = luma[2 * pair * width..(2 * pair + 2) * width].split_at_mut(width);
            let mut chroma = chroma_row::<PLANAR>(chroma, width, pair);
            let mut x = 0usize;
            while x + 16 <= width {
                // SAFETY: `x + 16 <= width` keeps all 64 RGBA bytes per row within `top`.
                let top_px = unsafe { vld4q_u8(top.as_ptr().add(x).cast()) };
                // SAFETY: `x + 16 <= width` keeps all 64 RGBA bytes per row within `bottom`.
                let bot_px = unsafe { vld4q_u8(bottom.as_ptr().add(x).cast()) };
                let t = eval_16::<OVER_BLACK>(top_px);
                let b = eval_16::<OVER_BLACK>(bot_px);
                let chroma_sum_bias = vdupq_n_s16(4 * 128 + 2);
                let sum_cb =
                    vaddq_s16(vpaddq_s16(vaddq_s16(t.cb_lo, b.cb_lo), vaddq_s16(t.cb_hi, b.cb_hi)), chroma_sum_bias);
                let sum_cr =
                    vaddq_s16(vpaddq_s16(vaddq_s16(t.cr_lo, b.cr_lo), vaddq_s16(t.cr_hi, b.cr_hi)), chroma_sum_bias);
                let out_cb = vshrn_n_u16::<2>(vreinterpretq_u16_s16(sum_cb));
                let out_cr = vshrn_n_u16::<2>(vreinterpretq_u16_s16(sum_cr));
                // SAFETY: `x + 16 <= width` with even `x` guarantees 16 luma bytes per row and 8 chroma pairs.
                unsafe {
                    vst1q_u8(luma_top.as_mut_ptr().add(x), t.y);
                    vst1q_u8(luma_bottom.as_mut_ptr().add(x), b.y);
                    match &mut chroma {
                        ChromaRow::Interleaved(row) => {
                            vst2_u8(row.as_mut_ptr().add(x), uint8x8x2_t(out_cb, out_cr));
                        }
                        ChromaRow::Planar(blues, reds) => {
                            vst1_u8(blues.as_mut_ptr().add(x / 2), out_cb);
                            vst1_u8(reds.as_mut_ptr().add(x / 2), out_cr);
                        }
                    }
                }
                x += 16;
            }
            if x < width {
                convert_pair_scalar::<OVER_BLACK>(
                    &top[x..],
                    &bottom[x..],
                    &mut luma_top[x..],
                    &mut luma_bottom[x..],
                    chroma.from(x / 2),
                );
            }
        }
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn premul_8<const OVER_BLACK: bool>(c: uint8x8_t, a: uint8x8_t) -> int16x8_t {
        let c16 = if OVER_BLACK {
            let t = vmlal_u8(vdupq_n_u16(128), c, a);
            vshrq_n_u16::<8>(vsraq_n_u16::<8>(t, t))
        } else {
            vmovl_u8(c)
        };
        vreinterpretq_s16_u16(c16)
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn luma_8(r: int16x8_t, g: int16x8_t, b: int16x8_t) -> uint8x8_t {
        let bias = vdupq_n_s32(512);
        let mut lo = vmlal_n_s16(bias, vget_low_s16(r), 187);
        lo = vmlal_n_s16(lo, vget_low_s16(g), 629);
        lo = vmlal_n_s16(lo, vget_low_s16(b), 63);
        let mut hi = vmlal_n_s16(bias, vget_high_s16(r), 187);
        hi = vmlal_n_s16(hi, vget_high_s16(g), 629);
        hi = vmlal_n_s16(hi, vget_high_s16(b), 63);
        let y16 = vcombine_s16(vmovn_s32(vshrq_n_s32::<10>(lo)), vmovn_s32(vshrq_n_s32::<10>(hi)));
        vadd_u8(vqmovun_s16(y16), vdup_n_u8(16))
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn chroma_8(r: int16x8_t, g: int16x8_t, b: int16x8_t) -> (int16x8_t, int16x8_t) {
        let bias = vdupq_n_s32(512);
        let mut cb_lo = vmlal_n_s16(bias, vget_low_s16(r), -103);
        cb_lo = vmlal_n_s16(cb_lo, vget_low_s16(g), -347);
        cb_lo = vmlal_n_s16(cb_lo, vget_low_s16(b), 450);
        let mut cb_hi = vmlal_n_s16(bias, vget_high_s16(r), -103);
        cb_hi = vmlal_n_s16(cb_hi, vget_high_s16(g), -347);
        cb_hi = vmlal_n_s16(cb_hi, vget_high_s16(b), 450);

        let mut cr_lo = vmlal_n_s16(bias, vget_low_s16(r), 450);
        cr_lo = vmlal_n_s16(cr_lo, vget_low_s16(g), -409);
        cr_lo = vmlal_n_s16(cr_lo, vget_low_s16(b), -41);
        let mut cr_hi = vmlal_n_s16(bias, vget_high_s16(r), 450);
        cr_hi = vmlal_n_s16(cr_hi, vget_high_s16(g), -409);
        cr_hi = vmlal_n_s16(cr_hi, vget_high_s16(b), -41);

        let cb = vcombine_s16(vmovn_s32(vshrq_n_s32::<10>(cb_lo)), vmovn_s32(vshrq_n_s32::<10>(cb_hi)));
        let cr = vcombine_s16(vmovn_s32(vshrq_n_s32::<10>(cr_lo)), vmovn_s32(vshrq_n_s32::<10>(cr_hi)));
        (cb, cr)
    }

    #[target_feature(enable = "neon")]
    #[inline]
    fn eval_16<const OVER_BLACK: bool>(px: uint8x16x4_t) -> Eval16 {
        let a_lo = vget_low_u8(px.3);
        let a_hi = vget_high_u8(px.3);
        let r_lo = premul_8::<OVER_BLACK>(vget_low_u8(px.0), a_lo);
        let g_lo = premul_8::<OVER_BLACK>(vget_low_u8(px.1), a_lo);
        let b_lo = premul_8::<OVER_BLACK>(vget_low_u8(px.2), a_lo);
        let r_hi = premul_8::<OVER_BLACK>(vget_high_u8(px.0), a_hi);
        let g_hi = premul_8::<OVER_BLACK>(vget_high_u8(px.1), a_hi);
        let b_hi = premul_8::<OVER_BLACK>(vget_high_u8(px.2), a_hi);
        let y = vcombine_u8(luma_8(r_lo, g_lo, b_lo), luma_8(r_hi, g_hi, b_hi));
        let (cb_lo, cr_lo) = chroma_8(r_lo, g_lo, b_lo);
        let (cb_hi, cr_hi) = chroma_8(r_hi, g_hi, b_hi);
        Eval16 { y, cb_lo, cr_lo, cb_hi, cr_hi }
    }
}

#[cfg(target_arch = "x86_64")]
mod simd_avx2 {
    use std::arch::x86_64::*;

    use super::{ChromaRow, chroma_row, convert_pair_scalar};

    struct Eval8 {
        y: __m256i,
        cb: __m256i,
        cr: __m256i,
    }

    #[target_feature(enable = "avx2")]
    pub(super) unsafe fn convert<const OVER_BLACK: bool, const PLANAR: bool>(
        rgba: &[u8],
        width: usize,
        height: usize,
        out: &mut [u8],
    ) {
        let k_y = coeff_vec(187, 629, 63);
        let k_cb = coeff_vec(-103, -347, 450);
        let k_cr = coeff_vec(450, -409, -41);
        let bias512 = _mm256_set1_epi32(512);
        let bias16 = _mm256_set1_epi32(16);
        let chroma_sum_bias = _mm256_set1_epi32(4 * 128 + 2);
        let row = width * 4;
        let (luma, chroma) = out.split_at_mut(width * height);
        for pair in 0..height / 2 {
            let top = rgba[2 * pair * row..(2 * pair + 1) * row].as_chunks::<4>().0;
            let bottom = rgba[(2 * pair + 1) * row..(2 * pair + 2) * row].as_chunks::<4>().0;
            let (luma_top, luma_bottom) = luma[2 * pair * width..(2 * pair + 2) * width].split_at_mut(width);
            let mut chroma = chroma_row::<PLANAR>(chroma, width, pair);
            let mut x = 0usize;
            while x + 8 <= width {
                // SAFETY: `x + 8 <= width` keeps all 32 RGBA bytes per row within `top`.
                let top_px = unsafe { _mm256_loadu_si256(top.as_ptr().add(x).cast()) };
                // SAFETY: `x + 8 <= width` keeps all 32 RGBA bytes per row within `bottom`.
                let bot_px = unsafe { _mm256_loadu_si256(bottom.as_ptr().add(x).cast()) };
                let t = eval_8::<OVER_BLACK>(top_px, k_y, k_cb, k_cr, bias512);
                let b = eval_8::<OVER_BLACK>(bot_px, k_y, k_cb, k_cr, bias512);
                let y_top = pack_8_u8(_mm256_add_epi32(t.y, bias16));
                let y_bot = pack_8_u8(_mm256_add_epi32(b.y, bias16));
                let cb_v = _mm256_add_epi32(t.cb, b.cb);
                let cr_v = _mm256_add_epi32(t.cr, b.cr);
                let c_sums = _mm256_srai_epi32::<2>(_mm256_add_epi32(_mm256_hadd_epi32(cb_v, cr_v), chroma_sum_bias));
                let chroma_bytes = pack_8_u8(_mm256_shuffle_epi32::<0xD8>(c_sums));
                // SAFETY: `x + 8 <= width` with even `x` guarantees 8 luma bytes per row and 4 chroma pairs.
                unsafe {
                    _mm_storel_epi64(luma_top.as_mut_ptr().add(x).cast(), y_top);
                    _mm_storel_epi64(luma_bottom.as_mut_ptr().add(x).cast(), y_bot);
                }
                match &mut chroma {
                    ChromaRow::Interleaved(row) => {
                        // SAFETY: `x + 8 <= width` keeps 8 interleaved chroma bytes within the row.
                        unsafe { _mm_storel_epi64(row.as_mut_ptr().add(x).cast(), chroma_bytes) };
                    }
                    ChromaRow::Planar(..) => {
                        let mut pairs = [0u8; 8];
                        // SAFETY: `pairs` holds the 8 bytes stored.
                        unsafe { _mm_storel_epi64(pairs.as_mut_ptr().cast(), chroma_bytes) };
                        for (column, pair) in pairs.as_chunks::<2>().0.iter().enumerate() {
                            chroma.put(x / 2 + column, *pair);
                        }
                    }
                }
                x += 8;
            }
            if x < width {
                convert_pair_scalar::<OVER_BLACK>(
                    &top[x..],
                    &bottom[x..],
                    &mut luma_top[x..],
                    &mut luma_bottom[x..],
                    chroma.from(x / 2),
                );
            }
        }
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn coeff_vec(r: i16, g: i16, b: i16) -> __m256i {
        _mm256_setr_epi16(r, g, b, 0, r, g, b, 0, r, g, b, 0, r, g, b, 0)
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn premul_16<const OVER_BLACK: bool>(px16: __m256i) -> __m256i {
        if !OVER_BLACK {
            return px16;
        }
        let a = _mm256_shufflehi_epi16::<0xFF>(_mm256_shufflelo_epi16::<0xFF>(px16));
        let t = _mm256_add_epi16(_mm256_mullo_epi16(px16, a), _mm256_set1_epi16(128));
        _mm256_srli_epi16::<8>(_mm256_add_epi16(t, _mm256_srli_epi16::<8>(t)))
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn dot_10(lo: __m256i, hi: __m256i, k: __m256i, bias512: __m256i) -> __m256i {
        let sum = _mm256_hadd_epi32(_mm256_madd_epi16(lo, k), _mm256_madd_epi16(hi, k));
        _mm256_srai_epi32::<10>(_mm256_add_epi32(sum, bias512))
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn eval_8<const OVER_BLACK: bool>(
        px32: __m256i,
        k_y: __m256i,
        k_cb: __m256i,
        k_cr: __m256i,
        bias512: __m256i,
    ) -> Eval8 {
        let zero = _mm256_setzero_si256();
        let lo = premul_16::<OVER_BLACK>(_mm256_unpacklo_epi8(px32, zero));
        let hi = premul_16::<OVER_BLACK>(_mm256_unpackhi_epi8(px32, zero));
        Eval8 { y: dot_10(lo, hi, k_y, bias512), cb: dot_10(lo, hi, k_cb, bias512), cr: dot_10(lo, hi, k_cr, bias512) }
    }

    #[target_feature(enable = "avx2")]
    #[inline]
    fn pack_8_u8(v: __m256i) -> __m128i {
        let v16 = _mm256_permute4x64_epi64::<0xD8>(_mm256_packs_epi32(v, v));
        _mm_packus_epi16(_mm256_castsi256_si128(v16), _mm_setzero_si128())
    }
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

fn luma(r: i32, g: i32, b: i32) -> i32 {
    16 + ((187 * r + 629 * g + 63 * b + 512) >> 10)
}

fn chroma_blue(r: i32, g: i32, b: i32) -> i32 {
    128 + ((-103 * r - 347 * g + 450 * b + 512) >> 10)
}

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
                    (255usize.wrapping_sub(x * 10)) as u8,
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
        assert_eq!(luma(255, 0, 0), 63);
        assert_eq!(chroma_red(255, 0, 0), 240);
        assert_eq!(chroma_blue(255, 0, 0), 102);
        assert_eq!(luma(0, 255, 0), 173);
        assert_eq!(chroma_blue(0, 255, 0), 42);
        assert_eq!(chroma_red(0, 255, 0), 26);
    }

    #[test]
    fn transparent_pixels_are_black_and_half_alpha_is_half_grey() {
        let size = FrameSize::new(2, 2);
        assert_eq!(nv12(&frame(size, [255, 255, 255, 0]), 2).unwrap(), [16, 16, 16, 16, 128, 128]);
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
        assert_eq!(&out[4..], &[128, 128]);
    }

    #[test]
    fn padded_rows_keep_the_pixels_in_place() {
        // why: GStreamer's rawvideoparse reads NV12 rows padded to a stride, here 98 pixels to 100 bytes.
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
        for (width, height) in [(3, 2), (2, 3), (3, 3), (17, 18), (18, 17)] {
            let mut out = vec![0; width * height * 3 / 2];
            assert_eq!(
                nv12_from_premultiplied(&vec![0; width * height * 4], width, height, &mut out).unwrap_err().code(),
                crate::code::INVALID_CONFIG
            );
            assert_eq!(
                nv12_from_straight(&vec![0; width * height * 4], width, height, &mut out).unwrap_err().code(),
                crate::code::INVALID_CONFIG
            );
        }
        let mut out = vec![0; 4 * 2 * 3 / 2];
        assert_eq!(
            nv12_from_premultiplied(&[0; 4 * 2 * 4 - 1], 4, 2, &mut out).unwrap_err().code(),
            crate::code::INVALID_FRAME
        );
    }

    #[test]
    fn simd_matches_scalar_across_widths_heights_and_color_ramps() {
        let mut ramp = Vec::with_capacity(256 * 4);
        for v in 0..256u32 {
            ramp.extend_from_slice(&[v as u8, (255 - v) as u8, v.wrapping_mul(73) as u8, v.wrapping_mul(137) as u8]);
        }
        let sizes = [(2, 2), (6, 4), (8, 2), (10, 4), (14, 6), (16, 2), (18, 10), (30, 6), (34, 8), (66, 12)];
        let extremes = [0u8, 1, 2, 127, 128, 129, 254, 255];
        for (i, &(width, height)) in sizes.iter().enumerate() {
            let mut inputs = vec![lcg_bytes(width * height * 4, 100 + i as u32), gradient(width, height)];
            let edge: Vec<u8> = (0..width * height * 4).map(|k| extremes[(k * 5 + i) % extremes.len()]).collect();
            inputs.push(edge);
            if width * height == 256 {
                inputs.push(ramp.clone());
            }
            for data in &inputs {
                let len = width * height * 3 / 2;
                let (mut simd_pre, mut scalar_pre) = (vec![0; len], vec![0; len]);
                nv12_from_premultiplied(data, width, height, &mut simd_pre).unwrap();
                convert_scalar::<false, false>(data, width, height, &mut scalar_pre);
                assert_eq!(simd_pre, scalar_pre, "premultiplied {width}x{height}");
                assert_eq!(simd_pre, scalar_reference(data, width, height, false));

                let (mut simd_str, mut scalar_str) = (vec![0; len], vec![0; len]);
                nv12_from_straight(data, width, height, &mut simd_str).unwrap();
                convert_scalar::<true, false>(data, width, height, &mut scalar_str);
                assert_eq!(simd_str, scalar_str, "straight {width}x{height}");
                assert_eq!(simd_str, scalar_reference(data, width, height, true));

                #[cfg(all(target_arch = "aarch64", target_feature = "neon"))]
                {
                    let (mut neon_pre, mut neon_str) = (vec![0; len], vec![0; len]);
                    // SAFETY: guarded by `cfg(target_feature = "neon")`.
                    unsafe {
                        simd_neon::convert::<false, false>(data, width, height, &mut neon_pre);
                        simd_neon::convert::<true, false>(data, width, height, &mut neon_str);
                    }
                    assert_eq!(neon_pre, scalar_pre);
                    assert_eq!(neon_str, scalar_str);
                }
                #[cfg(target_arch = "x86_64")]
                if std::arch::is_x86_feature_detected!("avx2") {
                    let (mut avx_pre, mut avx_str) = (vec![0; len], vec![0; len]);
                    // SAFETY: guarded by `is_x86_feature_detected!("avx2")`.
                    unsafe {
                        simd_avx2::convert::<false, false>(data, width, height, &mut avx_pre);
                        simd_avx2::convert::<true, false>(data, width, height, &mut avx_str);
                    }
                    assert_eq!(avx_pre, scalar_pre);
                    assert_eq!(avx_str, scalar_str);
                }
            }
        }
        for (width, height) in [(32, 8), (64, 4)] {
            let len = width * height * 3 / 2;
            let (mut simd_pre, mut scalar_pre) = (vec![0; len], vec![0; len]);
            let (mut simd_str, mut scalar_str) = (vec![0; len], vec![0; len]);
            nv12_from_premultiplied(&ramp, width, height, &mut simd_pre).unwrap();
            convert_scalar::<false, false>(&ramp, width, height, &mut scalar_pre);
            nv12_from_straight(&ramp, width, height, &mut simd_str).unwrap();
            convert_scalar::<true, false>(&ramp, width, height, &mut scalar_str);
            assert_eq!(simd_pre, scalar_pre);
            assert_eq!(simd_str, scalar_str);
        }
    }

    fn split_nv12(nv12: &[u8], width: usize, height: usize) -> Vec<u8> {
        let (luma, chroma) = nv12.split_at(width * height);
        let blues = chroma.iter().step_by(2).copied();
        let reds = chroma.iter().skip(1).step_by(2).copied();
        luma.iter().copied().chain(blues).chain(reds).collect()
    }

    #[test]
    fn planar_yuv420p_is_nv12_with_its_chroma_split_into_planes() {
        let sizes = [(2, 2), (6, 4), (16, 2), (18, 10), (34, 8), (66, 12)];
        for (i, &(width, height)) in sizes.iter().enumerate() {
            let len = width * height * 3 / 2;
            for data in [lcg_bytes(width * height * 4, 300 + i as u32), gradient(width, height)] {
                for straight in [false, true] {
                    let (mut nv12, mut planar, mut scalar) = (vec![0; len], vec![0; len], vec![0; len]);
                    if straight {
                        nv12_from_straight(&data, width, height, &mut nv12).unwrap();
                        yuv420p_from_straight(&data, width, height, &mut planar).unwrap();
                        convert_scalar::<true, true>(&data, width, height, &mut scalar);
                    } else {
                        nv12_from_premultiplied(&data, width, height, &mut nv12).unwrap();
                        yuv420p_from_premultiplied(&data, width, height, &mut planar).unwrap();
                        convert_scalar::<false, true>(&data, width, height, &mut scalar);
                    }
                    assert_eq!(planar, split_nv12(&nv12, width, height), "{width}x{height} straight {straight}");
                    assert_eq!(planar, scalar, "{width}x{height} straight {straight}");
                }
            }
        }
    }
}
