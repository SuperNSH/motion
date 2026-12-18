use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::refraction::{Refraction, refractive_output};
use crate::render::reflector_strength;
use crate::scene::{AlphaMode, Blending, Fog, Material, Texture, TextureFilter, TextureWrap};
use crate::shade::{Lighting, Surface};

pub(crate) const TILE: u32 = 32;

#[derive(Clone, Copy, Debug)]
pub(crate) struct WVertex {
    pub world: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub color: Vec4,
}

pub(crate) struct ReflectorTarget {
    pub(crate) color: Vec3,
    pub(crate) reflectivity: f32,
    pub(crate) fresnel: f32,
    pub(crate) roughness: f32,
    pub(crate) snapshot: Refraction,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WTri {
    pub vertices: [WVertex; 3],
    pub material: u32,
    pub casts_shadow: bool,
    pub sort_key: Option<f32>,
    pub reflector: Option<usize>,
}

#[derive(Clone, Copy)]
struct Clipped {
    clip: Vec4,
    vertex: WVertex,
}

impl Clipped {
    fn lerp(self, other: Self, t: f32) -> Self {
        let (a, b) = (self.vertex, other.vertex);
        Self {
            clip: self.clip.lerp(other.clip, t),
            vertex: WVertex {
                world: a.world.lerp(b.world, t),
                normal: a.normal.lerp(b.normal, t),
                uv: a.uv.lerp(b.uv, t),
                color: a.color.lerp(b.color, t),
            },
        }
    }
}

pub(crate) struct ScreenTri {
    pixels: [Vec2; 3],
    depth: [f32; 3],
    inv_w: [f32; 3],
    vertices: [WVertex; 3],
    pub(crate) material: u32,
    pub(crate) back: bool,
    pub(crate) transparent: bool,
    pub(crate) refractive: bool,
    pub(crate) reflector: Option<usize>,
    inv_area: f32,
    heights: [f32; 3],
    pub(crate) bounds: [u32; 4],
    key: f32,
}

impl ScreenTri {
    fn barycentric(&self, point: Vec2) -> [f32; 3] {
        let [p0, p1, p2] = self.pixels;
        let w0 = cross2(p2 - p1, point - p1) * self.inv_area;
        let w1 = cross2(p0 - p2, point - p2) * self.inv_area;
        [w0, w1, 1.0 - w0 - w1]
    }

    fn weights(&self, point: Vec2) -> Option<[f32; 3]> {
        let weights = self.barycentric(point);
        weights.iter().all(|&weight| weight >= 0.0).then_some(weights)
    }
}

fn cross2(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

fn clip_polygon(polygon: &[Clipped], inside: impl Fn(Vec4) -> f32) -> Vec<Clipped> {
    let mut out = Vec::with_capacity(polygon.len() + 1);
    for index in 0..polygon.len() {
        let a = polygon[index];
        let b = polygon[(index + 1) % polygon.len()];
        let (da, db) = (inside(a.clip), inside(b.clip));
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            out.push(a.lerp(b, da / (da - db)));
        }
    }
    out
}

pub(crate) fn project(
    triangles: &[WTri],
    materials: &[Material],
    view_projection: Mat4,
    eye: Vec3,
    size: (u32, u32),
) -> Vec<ScreenTri> {
    project_with_winding(triangles, materials, view_projection, eye, size, false)
}

pub(crate) fn project_with_winding(
    triangles: &[WTri],
    materials: &[Material],
    view_projection: Mat4,
    eye: Vec3,
    size: (u32, u32),
    flip_winding: bool,
) -> Vec<ScreenTri> {
    let (width, height) = (size.0 as f32, size.1 as f32);
    let mut out = Vec::new();
    for tri in triangles {
        let material = &materials[tri.material as usize];
        let polygon: Vec<Clipped> = tri
            .vertices
            .iter()
            .map(|vertex| Clipped { clip: view_projection * vertex.world.extend(1.0), vertex: *vertex })
            .collect();
        let polygon = clip_polygon(&polygon, |clip| clip.z);
        let polygon = clip_polygon(&polygon, |clip| clip.w - clip.z);
        if polygon.len() < 3 {
            continue;
        }
        let key = tri.sort_key.unwrap_or_else(|| {
            let centroid = tri.vertices.iter().map(|vertex| vertex.world).sum::<Vec3>() / 3.0;
            centroid.distance_squared(eye)
        });
        for index in 1..polygon.len() - 1 {
            let corners = [polygon[0], polygon[index], polygon[index + 1]];
            let inv_w = corners.map(|corner| 1.0 / corner.clip.w);
            let ndc = corners.map(|corner| corner.clip.truncate());
            let pixels = [0, 1, 2].map(|k| {
                Vec2::new((ndc[k].x * inv_w[k] * 0.5 + 0.5) * width, (0.5 - ndc[k].y * inv_w[k] * 0.5) * height)
            });
            let depth = [0, 1, 2].map(|k| ndc[k].z * inv_w[k]);
            let area = cross2(pixels[1] - pixels[0], pixels[2] - pixels[0]);
            let back = if flip_winding { area < 0.0 } else { area > 0.0 };
            if area.abs() < 1e-9 || (back && !material.double_sided) {
                continue;
            }
            let min_x = pixels.iter().fold(f32::MAX, |acc, p| acc.min(p.x)).floor().max(0.0);
            let min_y = pixels.iter().fold(f32::MAX, |acc, p| acc.min(p.y)).floor().max(0.0);
            let max_x = pixels.iter().fold(f32::MIN, |acc, p| acc.max(p.x)).ceil().min(width);
            let max_y = pixels.iter().fold(f32::MIN, |acc, p| acc.max(p.y)).ceil().min(height);
            if max_x <= min_x || max_y <= min_y {
                continue;
            }
            let heights = [
                area.abs() / (pixels[2] - pixels[1]).length(),
                area.abs() / (pixels[0] - pixels[2]).length(),
                area.abs() / (pixels[1] - pixels[0]).length(),
            ];
            out.push(ScreenTri {
                pixels,
                depth,
                inv_w,
                vertices: corners.map(|corner| corner.vertex),
                material: tri.material,
                back,
                transparent: material.is_transparent()
                    || (material.alpha_mode == AlphaMode::Auto
                        && corners.iter().any(|corner| corner.vertex.color.w < 1.0)),
                refractive: material.transmission > 0.0,
                reflector: tri.reflector,
                inv_area: 1.0 / area,
                heights,
                bounds: [min_x as u32, min_y as u32, max_x as u32, max_y as u32],
                key,
            });
        }
    }
    out
}

pub(crate) fn order(triangles: &mut [ScreenTri]) {
    triangles.sort_by(|a, b| {
        a.transparent.cmp(&b.transparent).then_with(|| {
            if a.transparent {
                b.refractive.cmp(&a.refractive).then_with(|| b.key.total_cmp(&a.key))
            } else {
                a.reflector.is_some().cmp(&b.reflector.is_some()).then_with(|| a.key.total_cmp(&b.key))
            }
        })
    });
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct TileSamples {
    pub(crate) depth: Vec<f32>,
    pub(crate) color: Vec<[f32; 4]>,
}

pub(crate) struct Drawing<'a> {
    pub triangles: &'a [ScreenTri],
    pub materials: &'a [Material],
    pub lighting: &'a Lighting,
    pub eye: Vec3,
    pub samples: u32,
    pub fog: Option<Fog>,
    pub refraction: Option<&'a Refraction>,
    pub reflect_clip: Option<Vec4>,
    pub reflectors: &'a [ReflectorTarget],
}

#[derive(Clone, Copy, Default)]
struct Hit {
    slot: usize,
    depth: f32,
}

const MAX_SAMPLES: usize = 16;

pub(crate) fn draw_tile(
    drawing: &Drawing,
    tile: Tile,
    bin: &[u32],
    depth: &mut [f32],
    color: &mut [[f32; 4]],
    resume: Option<&TileSamples>,
) {
    let samples = drawing.samples;
    let stride = (tile.width * samples) as usize;
    let count = stride * (tile.height * samples) as usize;
    match resume {
        Some(saved) => {
            depth[..count].clone_from_slice(&saved.depth);
            color[..count].clone_from_slice(&saved.color);
        }
        None => {
            depth[..count].fill(f32::INFINITY);
            color[..count].fill([0.0; 4]);
        }
    }
    let first_x = tile.x * samples;
    let first_y = tile.y * samples;
    let mut hits = [Hit::default(); MAX_SAMPLES];
    for &index in bin {
        let tri = &drawing.triangles[index as usize];
        let material = &drawing.materials[tri.material as usize];
        let x0 = tri.bounds[0].max(tile.x);
        let x1 = tri.bounds[2].min(tile.x + tile.width);
        let y0 = tri.bounds[1].max(tile.y);
        let y1 = tri.bounds[3].min(tile.y + tile.height);
        for py in y0..y1 {
            for px in x0..x1 {
                let mut hit_count = 0;
                let mut centre = Vec2::ZERO;
                for sy in 0..samples {
                    for sx in 0..samples {
                        let (ux, uy) = (px * samples + sx, py * samples + sy);
                        let point = Vec2::new((ux as f32 + 0.5) / samples as f32, (uy as f32 + 0.5) / samples as f32);
                        let Some(weights) = tri.weights(point) else {
                            continue;
                        };
                        if material.wireframe && weights.iter().zip(tri.heights).all(|(w, height)| w * height >= 1.0) {
                            continue;
                        }
                        let slot = (uy - first_y) as usize * stride + (ux - first_x) as usize;
                        let z = weights.iter().zip(tri.depth).map(|(w, d)| w * d).sum::<f32>();
                        if material.depth_test && z >= depth[slot] {
                            continue;
                        }
                        hits[hit_count] = Hit { slot, depth: z };
                        hit_count += 1;
                        centre += point;
                    }
                }
                if hit_count == 0 {
                    continue;
                }
                let weights = tri.barycentric(centre / hit_count as f32);
                let Some(shaded) = shade_pixel(drawing, tri, material, weights) else {
                    continue;
                };
                let [red, green, blue, alpha] = shaded;
                let additive = material.blending == Blending::Additive;
                let behind = 1.0 - alpha;
                for hit in &hits[..hit_count] {
                    let below = color[hit.slot];
                    color[hit.slot] = if additive {
                        [red + below[0], green + below[1], blue + below[2], alpha + below[3] * behind]
                    } else {
                        [
                            red + below[0] * behind,
                            green + below[1] * behind,
                            blue + below[2] * behind,
                            alpha + below[3] * behind,
                        ]
                    };
                    if !tri.transparent {
                        depth[hit.slot] = hit.depth;
                    }
                }
            }
        }
    }
}

fn shade_pixel(drawing: &Drawing, tri: &ScreenTri, material: &Material, weights: [f32; 3]) -> Option<[f32; 4]> {
    let perspective = [0, 1, 2].map(|k| weights[k] * tri.inv_w[k]);
    let total: f32 = perspective.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let lambda = perspective.map(|value| value / total);
    let mut world = Vec3::ZERO;
    let mut normal = Vec3::ZERO;
    let mut uv = Vec2::ZERO;
    let mut vertex_color = Vec4::ZERO;
    for (vertex, weight) in tri.vertices.iter().zip(lambda) {
        world += vertex.world * weight;
        normal += vertex.normal * weight;
        uv += vertex.uv * weight;
        vertex_color += vertex.color * weight;
    }
    if let Some(plane) = material.clip_plane
        && plane.truncate().dot(world) + plane.w < 0.0
    {
        return None;
    }
    if let Some(plane) = drawing.reflect_clip
        && plane.truncate().dot(world) + plane.w < 0.0
    {
        return None;
    }
    if let Some(index) = tri.reflector {
        let target = &drawing.reflectors[index];
        let normal = normal.try_normalize().unwrap_or(Vec3::Y);
        let view = (drawing.eye - world).normalize_or(Vec3::Z);
        let strength = reflector_strength(target.reflectivity, target.fresnel, normal.dot(view).clamp(0.0, 1.0));
        if strength <= 0.0 {
            return None;
        }
        let uv = target.snapshot.project_uv(world);
        let sample = target.snapshot.sample(uv, target.roughness * target.snapshot.max_level());
        let alpha = sample.w * strength;
        if alpha <= 0.0 {
            return None;
        }
        let rgb = sample.truncate() * target.color * strength;
        return Some([rgb.x, rgb.y, rgb.z, alpha]);
    }
    let mut albedo = material.color.truncate() * vertex_color.truncate();
    let mut alpha = material.color.w * vertex_color.w;
    if material.point_disc {
        let d = (uv - Vec2::splat(0.5)).length();
        let t = ((0.5 - d) / (0.5 - 0.32)).clamp(0.0, 1.0);
        alpha *= t * t * (3.0 - 2.0 * t);
    }
    if let Some(texture) = &material.texture {
        let texel = sample_texture(texture, uv);
        albedo *= texel.truncate();
        alpha *= texel.w;
    }
    alpha = match material.alpha_mode {
        AlphaMode::Auto | AlphaMode::Blend => alpha,
        AlphaMode::Opaque => 1.0,
        AlphaMode::Mask { cutoff } => {
            if alpha < cutoff {
                return None;
            }
            1.0
        }
    };
    if alpha <= 0.0 {
        return None;
    }
    let mut normal = normal.try_normalize().unwrap_or(Vec3::Y);
    if tri.back && material.double_sided {
        normal = -normal;
    }
    if let Some(opacity) = material.shadow_catcher {
        let darkness = opacity * (1.0 - drawing.lighting.shadow_visibility(world, normal));
        return (darkness > 0.0).then_some([0.0, 0.0, 0.0, darkness]);
    }
    if material.unlit {
        let premultiplied = albedo * alpha;
        return Some([premultiplied.x, premultiplied.y, premultiplied.z, alpha]);
    }
    let mut transmitted = None;
    let mut shaded = if material.wireframe {
        albedo
    } else {
        if let Some(normal_map) = &material.normal_map {
            let sample = sample_texture(normal_map, uv).truncate();
            normal = perturb_normal(tri, normal, sample);
        }
        let mut metalness = material.metalness;
        let mut roughness = material.roughness;
        if let Some(roughness_map) = &material.roughness_map {
            let sample = sample_texture(roughness_map, uv);
            roughness *= sample.y;
            if material.metalness_from_roughness {
                metalness *= sample.z;
            }
        }
        let mut emissive = material.emissive;
        if let Some(emissive_map) = &material.emissive_map {
            emissive *= sample_texture(emissive_map, uv).truncate();
        }
        let ao = material.ao_map.as_ref().map_or(1.0, |ao_map| sample_texture(ao_map, uv).x);
        if material.transmission > 0.0 {
            let refraction: &Refraction =
                drawing.refraction.expect("transmissive triangles only draw in the pass that has an opaque snapshot");
            transmitted = Some(refraction.transmitted(material, world, normal, drawing.eye, roughness));
        }
        let surface = Surface {
            position: world,
            normal,
            albedo,
            metalness,
            roughness,
            clearcoat: material.clearcoat,
            clearcoat_roughness: material.clearcoat_roughness,
            sheen: material.sheen,
            sheen_color: material.sheen_color,
            sheen_roughness: material.sheen_roughness,
            toon_steps: material.toon_steps,
            anisotropy: material.anisotropy,
            anisotropy_rotation: material.anisotropy_rotation,
            iridescence: material.iridescence,
            iridescence_ior: material.iridescence_ior,
            iridescence_thickness: material.iridescence_thickness,
            emissive,
            ao,
            receive_shadow: material.receive_shadow,
            transmission: material.transmission,
        };
        drawing.lighting.shade(&surface, drawing.eye)
    };
    if let Some(behind) = transmitted {
        let mut straight = shaded + material.transmission * behind.truncate() * albedo;
        if let Some(fog) = drawing.fog {
            straight = straight.lerp(fog.color(), fog.amount(world.distance(drawing.eye)));
        }
        return Some(refractive_output(straight, material.transmission, behind.w, alpha));
    }
    if let Some(fog) = drawing.fog {
        shaded = shaded.lerp(fog.color(), fog.amount_at(drawing.eye, world));
    }
    let premultiplied = shaded * alpha;
    Some([premultiplied.x, premultiplied.y, premultiplied.z, alpha])
}

fn perturb_normal(tri: &ScreenTri, normal: Vec3, map_sample: Vec3) -> Vec3 {
    let ts = map_sample * 2.0 - Vec3::ONE;
    let dp1 = tri.vertices[1].world - tri.vertices[0].world;
    let dp2 = tri.vertices[2].world - tri.vertices[0].world;
    let duv1 = tri.vertices[1].uv - tri.vertices[0].uv;
    let duv2 = tri.vertices[2].uv - tri.vertices[0].uv;
    let det = duv1.x * duv2.y - duv1.y * duv2.x;
    if det.abs() < 1e-12 {
        return normal;
    }
    let inv_det = 1.0 / det;
    let raw_t = (dp1 * duv2.y - dp2 * duv1.y) * inv_det;
    let raw_b = (dp2 * duv1.x - dp1 * duv2.x) * inv_det;
    let t = (raw_t - normal * normal.dot(raw_t)).try_normalize().unwrap_or(Vec3::X);
    let sign = if normal.cross(t).dot(raw_b) < 0.0 { -1.0 } else { 1.0 };
    let b = normal.cross(t) * sign;
    (t * ts.x + b * ts.y + normal * ts.z).try_normalize().unwrap_or(normal)
}

fn wrap_nearest(coord: f32, size: u32, mode: TextureWrap) -> usize {
    let u = match mode {
        TextureWrap::Repeat => coord.rem_euclid(1.0),
        TextureWrap::ClampToEdge => coord.clamp(0.0, 1.0),
        TextureWrap::MirroredRepeat => {
            let period = coord.rem_euclid(2.0);
            if period <= 1.0 { period } else { 2.0 - period }
        }
    };
    ((u * size as f32).floor() as usize).min(size as usize - 1)
}

pub(crate) fn wrap_linear(coord: f32, size: u32, mode: TextureWrap) -> (usize, usize, f32) {
    let size_i = size as i64;
    let size_f = size as f32;
    match mode {
        TextureWrap::Repeat => {
            let pos = coord.rem_euclid(1.0) * size_f - 0.5;
            let base = pos.floor();
            let i0 = base as i64;
            (i0.rem_euclid(size_i) as usize, (i0 + 1).rem_euclid(size_i) as usize, pos - base)
        }
        TextureWrap::ClampToEdge => {
            let pos = coord.clamp(0.0, 1.0) * size_f - 0.5;
            let base = pos.floor();
            let i0 = base as i64;
            let max_i = size_i - 1;
            (i0.clamp(0, max_i) as usize, (i0 + 1).clamp(0, max_i) as usize, pos - base)
        }
        TextureWrap::MirroredRepeat => {
            let mirror = |index: i64| {
                let period = size_i * 2;
                let wrapped = index.rem_euclid(period);
                if wrapped < size_i { wrapped as usize } else { (period - 1 - wrapped) as usize }
            };
            let pos = coord.rem_euclid(2.0) * size_f - 0.5;
            let base = pos.floor();
            let i0 = base as i64;
            (mirror(i0), mirror(i0 + 1), pos - base)
        }
    }
}

fn transform_uv(texture: &Texture, uv: Vec2) -> (f32, f32) {
    let u = if uv.x.is_finite() { uv.x * texture.repeat.x } else { 0.0 };
    let v = if uv.y.is_finite() { uv.y * texture.repeat.y } else { 0.0 };
    if texture.rotation == 0.0 && texture.offset == Vec2::ZERO {
        return (u, v);
    }
    let (s, c) = texture.rotation.sin_cos();
    (u * c - v * s + texture.offset.x, u * s + v * c + texture.offset.y)
}

fn sample_texture(texture: &Texture, uv: Vec2) -> Vec4 {
    let (u, v) = transform_uv(texture, uv);
    let width = texture.width as usize;
    match texture.filter {
        TextureFilter::Nearest => {
            let x = wrap_nearest(u, texture.width, texture.wrap_u);
            let y = wrap_nearest(v, texture.height, texture.wrap_v);
            texture.texels[y * width + x]
        }
        TextureFilter::Linear => {
            let (x0, x1, fx) = wrap_linear(u, texture.width, texture.wrap_u);
            let (y0, y1, fy) = wrap_linear(v, texture.height, texture.wrap_v);
            let texel = |tx: usize, ty: usize| texture.texels[ty * width + tx];
            let top = texel(x0, y0).lerp(texel(x1, y0), fx);
            let bottom = texel(x0, y1).lerp(texel(x1, y1), fx);
            top.lerp(bottom, fy)
        }
    }
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::*;

    #[test]
    fn sampler_wrap_and_filter_modes_sample_expected_texels() {
        let base = Texture::from_srgb_rgba8(2, 1, &[255, 0, 0, 255, 0, 0, 255, 255]).expect("texture");

        let clamped =
            base.clone().with_sampler(TextureWrap::ClampToEdge, TextureWrap::ClampToEdge, TextureFilter::Linear);
        let at_right = sample_texture(&clamped, Vec2::new(1.0, 0.5));
        assert!(at_right.z > 0.9 && at_right.x < 0.01, "clamp at u=1 hits blue edge: {at_right:?}");
        let over_left = sample_texture(&clamped, Vec2::new(-0.5, 0.5));
        assert!(over_left.x > 0.9 && over_left.z < 0.01, "clamp below 0 hits red edge: {over_left:?}");

        let nearest = base.clone().with_sampler(TextureWrap::Repeat, TextureWrap::Repeat, TextureFilter::Nearest);
        let center_blend = sample_texture(&nearest, Vec2::new(0.49, 0.5));
        assert!(center_blend.x > 0.99 && center_blend.z < 0.01, "nearest does not interpolate: {center_blend:?}");

        let mirrored = base.with_sampler(TextureWrap::MirroredRepeat, TextureWrap::ClampToEdge, TextureFilter::Nearest);
        let reflected = sample_texture(&mirrored, Vec2::new(1.25, 0.5));
        assert!(reflected.z > 0.99 && reflected.x < 0.01, "mirrored tile past 1.0 stays blue first: {reflected:?}");
    }

    #[test]
    fn sampler_applies_repeat_rotation_and_offset_and_preserves_default_identity() {
        let quad = Texture::from_srgb_rgba8(2, 2, &[255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 0, 255])
            .expect("texture")
            .with_sampler(TextureWrap::Repeat, TextureWrap::Repeat, TextureFilter::Nearest);

        let shifted = quad.clone().with_offset(Vec2::new(0.5, 0.0));
        let shifted_sample = sample_texture(&shifted, Vec2::new(0.25, 0.25));
        assert!(shifted_sample.y > 0.99 && shifted_sample.x < 0.01, "offset shifts to green: {shifted_sample:?}");

        let rotated = quad.clone().with_rotation(std::f32::consts::FRAC_PI_2);
        let rot_sample = sample_texture(&rotated, Vec2::new(0.25, 0.25));
        assert!(
            rot_sample.y > 0.99 && rot_sample.x < 0.01,
            "90deg CCW UV rotation hits (-0.25, 0.25) = green: {rot_sample:?}"
        );
        let rot_sample_tr = sample_texture(&rotated, Vec2::new(0.75, 0.75));
        assert!(
            rot_sample_tr.z > 0.99 && rot_sample_tr.x < 0.01,
            "90deg CCW UV rotation hits (-0.75, 0.75) = blue: {rot_sample_tr:?}"
        );

        let combined = quad
            .clone()
            .with_repeat(Vec2::new(2.0, 2.0))
            .with_rotation(std::f32::consts::FRAC_PI_2)
            .with_offset(Vec2::new(0.75, 0.5));
        let comb_sample = sample_texture(&combined, Vec2::new(0.125, 0.0));
        assert!(
            comb_sample.x > 0.99 && comb_sample.y > 0.99 && comb_sample.z < 0.01,
            "scale->rotate->translate hits (0.75, 0.75) = yellow: {comb_sample:?}"
        );
        let default_sample = sample_texture(&quad, Vec2::new(0.37, 0.61));
        let zero_xform = quad.with_offset(Vec2::ZERO).with_rotation(0.0);
        assert_eq!(sample_texture(&zero_xform, Vec2::new(0.37, 0.61)), default_sample);
    }
}
