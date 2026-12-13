// why: the platform pow differs in the last bit between machines, so the curve is a fixed table.
pub const SRGB_TO_LINEAR: [u16; 256] = [
    0, 20, 40, 60, 80, 99, 119, 139, 159, 179, 199, 219, 241, 264, 288, 313, 340, 367, 396, 427, 458, 491, 526, 562,
    599, 637, 677, 718, 761, 805, 851, 898, 947, 997, 1048, 1101, 1156, 1212, 1270, 1330, 1391, 1453, 1517, 1583, 1651,
    1720, 1790, 1863, 1937, 2013, 2090, 2170, 2250, 2333, 2418, 2504, 2592, 2681, 2773, 2866, 2961, 3058, 3157, 3258,
    3360, 3464, 3570, 3678, 3788, 3900, 4014, 4129, 4247, 4366, 4488, 4611, 4736, 4864, 4993, 5124, 5257, 5392, 5530,
    5669, 5810, 5953, 6099, 6246, 6395, 6547, 6700, 6856, 7014, 7174, 7335, 7500, 7666, 7834, 8004, 8177, 8352, 8528,
    8708, 8889, 9072, 9258, 9445, 9635, 9828, 10022, 10219, 10417, 10619, 10822, 11028, 11235, 11446, 11658, 11873,
    12090, 12309, 12530, 12754, 12980, 13209, 13440, 13673, 13909, 14146, 14387, 14629, 14874, 15122, 15371, 15623,
    15878, 16135, 16394, 16656, 16920, 17187, 17456, 17727, 18001, 18277, 18556, 18837, 19121, 19407, 19696, 19987,
    20281, 20577, 20876, 21177, 21481, 21787, 22096, 22407, 22721, 23038, 23357, 23678, 24002, 24329, 24658, 24990,
    25325, 25662, 26001, 26344, 26688, 27036, 27386, 27739, 28094, 28452, 28813, 29176, 29542, 29911, 30282, 30656,
    31033, 31412, 31794, 32179, 32567, 32957, 33350, 33745, 34143, 34544, 34948, 35355, 35764, 36176, 36591, 37008,
    37429, 37852, 38278, 38706, 39138, 39572, 40009, 40449, 40891, 41337, 41785, 42236, 42690, 43147, 43606, 44069,
    44534, 45002, 45473, 45947, 46423, 46903, 47385, 47871, 48359, 48850, 49344, 49841, 50341, 50844, 51349, 51858,
    52369, 52884, 53401, 53921, 54445, 54971, 55500, 56032, 56567, 57105, 57646, 58190, 58737, 59287, 59840, 60396,
    60955, 61517, 62082, 62650, 63221, 63795, 64372, 64952, 65535,
];

pub static LINEAR_TO_SRGB: [u8; 65536] = linear_to_srgb();

const fn linear_to_srgb() -> [u8; 65536] {
    let mut table = [0u8; 65536];
    let mut level = 0usize;
    let mut value = 0usize;
    while value < table.len() {
        while level < 255 && value >= (SRGB_TO_LINEAR[level] as usize + SRGB_TO_LINEAR[level + 1] as usize).div_ceil(2)
        {
            level += 1;
        }
        table[value] = level as u8;
        value += 1;
    }
    table
}

pub fn accumulate(pixels: &[u8], weight: u32, sums: &mut [u32], opaque: bool) {
    let pixels = pixels.as_chunks::<4>().0;
    let sums = sums.as_chunks_mut::<4>().0;
    if opaque {
        accumulate_opaque(pixels, weight, sums);
    } else {
        accumulate_general(pixels, weight, sums);
    }
}

fn accumulate_opaque(pixels: &[[u8; 4]], weight: u32, sums: &mut [[u32; 4]]) {
    for (pixel, sum) in pixels.iter().zip(sums.iter_mut()) {
        for channel in 0..3 {
            sum[channel] += weight * u32::from(SRGB_TO_LINEAR[usize::from(pixel[channel])]);
        }
        sum[3] += weight * u32::from(u8::MAX);
    }
}

fn accumulate_general(pixels: &[[u8; 4]], weight: u32, sums: &mut [[u32; 4]]) {
    for (pixel, sum) in pixels.iter().zip(sums.iter_mut()) {
        let alpha = u32::from(pixel[3]);
        for channel in 0..3 {
            let linear = u32::from(SRGB_TO_LINEAR[usize::from(pixel[channel])]);
            sum[channel] += weight * ((linear * alpha + 127) / 255);
        }
        sum[3] += weight * alpha;
    }
}

pub fn resolve(sums: &[u32], total: u32, out: &mut [u8]) {
    if total == 0 {
        out.fill(0);
        return;
    }
    let half = total / 2;
    for (sum, pixel) in sums.as_chunks::<4>().0.iter().zip(out.as_chunks_mut::<4>().0.iter_mut()) {
        let alpha = (sum[3] + half) / total;
        if alpha == 0 {
            *pixel = [0, 0, 0, 0];
            continue;
        }
        let mut straight = [0u8; 4];
        for channel in 0..3 {
            let premultiplied = (sum[channel] + half) / total;
            let linear = ((premultiplied * 255 + alpha / 2) / alpha).min(65535);
            straight[channel] = LINEAR_TO_SRGB[linear as usize];
        }
        straight[3] = alpha as u8;
        *pixel = straight;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blend_with_no_total_weight_is_transparent() {
        let mut out = [7u8; 8];
        resolve(&[3, 3, 3, 3, 0, 0, 0, 0], 0, &mut out);
        assert_eq!(out, [0; 8]);
    }

    #[test]
    fn a_blend_of_one_level_returns_that_level() {
        for level in 0..=255u8 {
            let mut sums = vec![0u32; 4];
            accumulate(&[level, level, level, 255], 3, &mut sums, true);
            let mut out = [0u8; 4];
            resolve(&sums, 3, &mut out);
            assert_eq!(out, [level, level, level, 255], "level {level}");
        }
    }

    #[test]
    fn a_blend_of_black_and_white_averages_in_linear_light() {
        // why: half of linear light is about 188 in sRGB; averaging the 8-bit levels would give 128.
        let mut sums = vec![0u32; 4];
        accumulate(&[0, 0, 0, 255], 1, &mut sums, true);
        accumulate(&[255, 255, 255, 255], 1, &mut sums, true);
        let mut out = [0u8; 4];
        resolve(&sums, 2, &mut out);
        assert!((187..=188).contains(&out[0]), "{out:?}");
        assert_eq!(out[3], 255);
    }

    #[test]
    fn a_clear_sub_frame_only_lowers_the_alpha() {
        let mut sums = vec![0u32; 4];
        accumulate(&[255, 0, 0, 255], 1, &mut sums, true);
        accumulate(&[0, 0, 0, 0], 1, &mut sums, false);
        let mut out = [0u8; 4];
        resolve(&sums, 2, &mut out);
        assert!(out[0] >= 253 && out[1] == 0 && out[2] == 0, "{out:?}");
        assert_eq!(out[3], 128);
    }

    #[test]
    fn the_srgb_tables_invert_each_other_on_every_level() {
        for level in 0..=255usize {
            assert_eq!(usize::from(LINEAR_TO_SRGB[usize::from(SRGB_TO_LINEAR[level])]), level);
        }
    }

    fn noise(seed: u32) -> impl FnMut() -> u8 {
        let mut state = seed;
        move || {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 24) as u8
        }
    }

    #[test]
    fn accumulate_gives_the_general_sums_for_mixed_and_for_opaque_pixels() {
        let mut next = noise(99);
        let mut mixed = Vec::new();
        for index in 0..256 {
            let alpha = if index % 3 == 0 { 255 } else { next() };
            mixed.extend_from_slice(&[next(), next(), next(), alpha]);
        }
        let mut opaque = Vec::new();
        for _ in 0..256 {
            opaque.extend_from_slice(&[next(), next(), next(), 255]);
        }
        for (pixels, is_opaque) in [(&mixed, false), (&opaque, true)] {
            let mut fast = vec![0u32; pixels.len()];
            let mut general = vec![0u32; pixels.len()];
            accumulate(pixels, 3, &mut fast, is_opaque);
            let (pixel_chunks, sum_chunks) = (pixels.as_chunks::<4>().0, general.as_chunks_mut::<4>().0);
            accumulate_general(pixel_chunks, 3, sum_chunks);
            assert_eq!(fast, general);
        }
    }
}
