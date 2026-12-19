use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::raster::wrap_linear;
use crate::scene::{Material, TextureWrap};

const ATTENUATION_FLOOR: f32 = 1e-4;

pub(crate) struct Mip {
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) texels: Vec<Vec4>,
}

pub(crate) struct Refraction {
    base: Mip,
    mips: Vec<Mip>,
    view_projection: Mat4,
}

impl Refraction {
    pub(crate) fn mip_count(size: (u32, u32)) -> u32 {
        1 + size.0.max(size.1).ilog2()
    }

    pub(crate) fn new(base: Mip, view_projection: Mat4, threads: usize) -> Self {
        let mips = mip_chain(&base, threads);
        Self { base, mips, view_projection }
    }

    pub(crate) fn with_reflector_mips(base: Mip, view_projection: Mat4, build_mips: bool, threads: usize) -> Self {
        let mips = if build_mips { mip_chain_mode(&base, true, threads) } else { Vec::new() };
        Self { base, mips, view_projection }
    }

    pub(crate) fn project_uv(&self, position: Vec3) -> Vec2 {
        let clip = self.view_projection * position.extend(1.0);
        if clip.w <= 0.0 {
            return Vec2::ZERO;
        }
        Vec2::new(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5).clamp(Vec2::ZERO, Vec2::ONE)
    }

    pub(crate) fn max_level(&self) -> f32 {
        self.mips.len() as f32
    }

    pub(crate) fn transmitted(
        &self,
        material: &Material,
        position: Vec3,
        normal: Vec3,
        eye: Vec3,
        roughness: f32,
    ) -> Vec4 {
        let uv = self.lookup(position, normal, eye, material.ior, material.thickness);
        let behind = self.sample(uv, roughness * self.max_level());
        behind * attenuation(material).extend(1.0)
    }

    pub(crate) fn lookup(&self, position: Vec3, normal: Vec3, eye: Vec3, ior: f32, thickness: f32) -> Vec2 {
        let view = (eye - position).normalize_or(Vec3::Z);
        let facing = if normal.dot(view) < 0.0 { -normal } else { normal };
        let exit = self.view_projection * (position + (-view).refract(facing, 1.0 / ior) * thickness).extend(1.0);
        let clip = if exit.w > 0.0 { exit } else { self.view_projection * position.extend(1.0) };
        Vec2::new(clip.x / clip.w * 0.5 + 0.5, 0.5 - clip.y / clip.w * 0.5).clamp(Vec2::ZERO, Vec2::ONE)
    }

    pub(crate) fn sample(&self, uv: Vec2, level: f32) -> Vec4 {
        let level = level.clamp(0.0, self.max_level());
        let low = level.floor();
        let color = self.bilinear(low as usize, uv);
        if low >= self.max_level() {
            return color;
        }
        color.lerp(self.bilinear(low as usize + 1, uv), level - low)
    }

    fn bilinear(&self, index: usize, uv: Vec2) -> Vec4 {
        let mip = match index.checked_sub(1).and_then(|index| self.mips.get(index)) {
            Some(mip) => mip,
            None => &self.base,
        };
        let Mip { width, height, texels } = mip;
        let (x0, x1, fx) = wrap_linear(uv.x, *width, TextureWrap::ClampToEdge);
        let (y0, y1, fy) = wrap_linear(uv.y, *height, TextureWrap::ClampToEdge);
        let texel = |x: usize, y: usize| texels[y * *width as usize + x];
        texel(x0, y0).lerp(texel(x1, y0), fx).lerp(texel(x0, y1).lerp(texel(x1, y1), fx), fy)
    }
}

pub(crate) fn attenuation_ratio(distance: f32) -> f32 {
    if distance.is_infinite() { 0.0 } else { 1.0 / distance }
}

pub(crate) fn attenuation(material: &Material) -> Vec3 {
    let scale = material.thickness * attenuation_ratio(material.attenuation_distance);
    (material.attenuation_color.max(Vec3::splat(ATTENUATION_FLOOR)).ln() * scale).exp()
}

pub(crate) fn refractive_output(straight: Vec3, transmission: f32, behind_alpha: f32, alpha: f32) -> [f32; 4] {
    let coverage = 1.0 - transmission * (1.0 - behind_alpha);
    let glow = straight.max_element().clamp(0.0, 1.0) * (1.0 - coverage);
    [straight.x * alpha, straight.y * alpha, straight.z * alpha, alpha * (coverage + glow)]
}

pub(crate) fn mip_chain(base: &Mip, threads: usize) -> Vec<Mip> {
    mip_chain_mode(base, false, threads)
}

fn mip_chain_mode(base: &Mip, floor_halving: bool, threads: usize) -> Vec<Mip> {
    let mut mips: Vec<Mip> = Vec::new();
    let levels = Refraction::mip_count((base.width, base.height));
    for _ in 1..levels {
        let source = mips.last().unwrap_or(base);
        let next = downsample(source, floor_halving, threads);
        mips.push(next);
    }
    mips
}

fn downsample(source: &Mip, floor_halving: bool, threads: usize) -> Mip {
    // why: WebGPU mip dimensions halve with floor division max(1, size >> 1), so reflectors match GPU mips at odd sizes.
    let (width, height) = if floor_halving {
        ((source.width / 2).max(1), (source.height / 2).max(1))
    } else {
        (source.width.div_ceil(2), source.height.div_ceil(2))
    };
    let mut texels = vec![Vec4::ZERO; width as usize * height as usize];
    let rows = height.div_ceil((threads as u32).clamp(1, height));
    let bands = texels.chunks_mut(rows as usize * width as usize);
    std::thread::scope(|scope| {
        for (band, chunk) in bands.enumerate() {
            scope.spawn(move || {
                for (offset, cell) in chunk.iter_mut().enumerate() {
                    let x = offset % width as usize;
                    let y = band * rows as usize + offset / width as usize;
                    *cell = box_filter(&source.texels, source.width, source.height, x, y);
                }
            });
        }
    });
    Mip { width, height, texels }
}

fn box_filter(texels: &[Vec4], width: u32, height: u32, x: usize, y: usize) -> Vec4 {
    let fetch = |dx: usize, dy: usize| {
        let tx = (2 * x + dx).min(width as usize - 1);
        let ty = (2 * y + dy).min(height as usize - 1);
        texels[ty * width as usize + tx]
    };
    (fetch(0, 0) + fetch(1, 0) + fetch(0, 1) + fetch(1, 1)) * 0.25
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mip(width: u32, height: u32, texels: &[f32]) -> Mip {
        Mip { width, height, texels: texels.iter().map(|v| Vec4::splat(*v)).collect() }
    }

    #[test]
    fn mip_count_follows_the_longest_side() {
        assert_eq!(Refraction::mip_count((1, 1)), 1);
        assert_eq!(Refraction::mip_count((96, 64)), 7);
        assert_eq!(Refraction::mip_count((1920, 1080)), 11);
    }

    #[test]
    fn mips_box_filter_each_level_and_count_edge_texels_twice() {
        let base = mip(4, 4, &(0..16).map(|v| v as f32).collect::<Vec<_>>());
        let mips = mip_chain(&base, 1);
        assert_eq!(mips.len(), 2, "a 4x4 snapshot has a 2x2 and a 1x1 level below its base");
        assert_eq!((mips[0].width, mips[0].height), (2, 2));
        assert_eq!(mips[0].texels, [2.5, 4.5, 10.5, 12.5].map(Vec4::splat));
        assert_eq!(mips[1].texels, [7.5].map(Vec4::splat));
        assert_eq!(mip_chain(&base, 4)[1].texels, mips[1].texels, "the thread count does not change a mip");
        let refraction = Refraction::new(base, Mat4::IDENTITY, 2);
        assert_eq!(refraction.max_level(), 2.0);
        assert_eq!(refraction.sample(Vec2::new(0.5, 0.5), 0.0), Vec4::splat(7.5), "level 0 is the base, bilinear");
        assert_eq!(refraction.sample(Vec2::new(0.5, 0.5), 1.0), Vec4::splat(7.5));
        assert_eq!(refraction.sample(Vec2::new(0.125, 0.375), 0.5), Vec4::splat(4.25), "fractional levels blend");
        assert_eq!(refraction.sample(Vec2::new(9.0, -3.0), 0.0), Vec4::splat(3.0), "the sampler clamps to edge");
        let odd = mip_chain(&mip(3, 3, &[0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0]), 2);
        assert_eq!(odd.len(), 1, "a 3x3 snapshot stops at 2x2 like the GPU's mip limit");
        assert_eq!(odd[0].texels, [2.0, 3.5, 6.5, 8.0].map(Vec4::splat), "odd edges repeat their last texel");
    }

    #[test]
    fn lookup_bends_toward_the_normal_and_clamps_inside_the_frame() {
        let view_projection = Mat4::orthographic_rh(-1.0, 1.0, -1.0, 1.0, 0.0, 10.0);
        let refraction = Refraction::new(mip(1, 1, &[0.0]), view_projection, 1);
        let eye = Vec3::new(0.0, 0.0, 500.0);
        let straight = refraction.lookup(Vec3::ZERO, Vec3::Z, eye, 1.5, 0.4);
        assert_eq!(straight, Vec2::new(0.5, 0.5), "normal incidence does not bend");
        let tilted = Vec3::new(0.6, 0.0, 0.8).normalize();
        assert_eq!(refraction.lookup(Vec3::ZERO, tilted, eye, 1.0, 0.4), Vec2::new(0.5, 0.5), "ior 1 does not bend");
        let bent = refraction.lookup(Vec3::ZERO, tilted, eye, 1.5, 0.4);
        assert!(bent.x < 0.5 && bent.x > 0.2, "ior 1.5 bends the ray toward the normal: {bent:?}");
        let far = refraction.lookup(Vec3::new(0.9, 0.0, 0.0), tilted, eye, 2.5, 5.0);
        assert_eq!(far, Vec2::new(0.0, 0.5), "the exit projection clamps to the frame");
    }

    #[test]
    fn attenuation_follows_beer_lambert_and_ignores_an_infinite_distance() {
        let mut material =
            Material { attenuation_color: Vec3::new(0.25, 0.5, 1.0), thickness: 2.0, ..Material::default() };
        assert_eq!(attenuation(&material), Vec3::ONE, "no attenuation distance means clear glass");
        material.attenuation_distance = 4.0;
        assert!(
            (attenuation(&material) - Vec3::new(0.5, 0.5f32.sqrt(), 1.0)).length() < 1e-6,
            "c^(thickness/distance)"
        );
        material.thickness = 0.0;
        assert_eq!(attenuation(&material), Vec3::ONE, "no volume to go through");
        material.attenuation_color = Vec3::ZERO;
        material.thickness = 1.0;
        assert!(attenuation(&material).min_element() >= ATTENUATION_FLOOR, "a zero colour never goes black");
    }

    #[test]
    fn refractive_output_keeps_the_backdrop_alpha_and_glows_over_a_void() {
        assert_eq!(refractive_output(Vec3::new(0.4, 0.5, 0.6), 1.0, 1.0, 1.0), [0.4, 0.5, 0.6, 1.0]);
        let over_void = refractive_output(Vec3::new(0.4, 0.5, 0.6), 1.0, 0.0, 1.0);
        assert!((over_void[3] - 0.6).abs() < 1e-6, "a clear glass over nothing keeps its highlight's alpha");
        assert_eq!(refractive_output(Vec3::ZERO, 0.5, 0.0, 1.0)[3], 0.5, "half transmission over a void covers half");
        assert_eq!(refractive_output(Vec3::ZERO, 1.0, 1.0, 0.25)[3], 0.25, "the surface alpha scales the coverage");
    }
}
