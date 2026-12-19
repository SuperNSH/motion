use glam::{Mat4, Vec3, Vec4};

use crate::error::{Error, Result};
use crate::scene::{Light, LightKind};

pub(crate) const DEFAULT_SIZE: usize = 2048;
pub(crate) const LOCAL_SIZE: usize = 1024;
pub(crate) const MAX_LAYERS: usize = 24;
const MIN_SIZE: usize = 64;
const MAX_SIZE: usize = 4096;
const BIAS: f32 = 0.002;
const MIN_NEAR_FRACTION: f32 = 0.01;
const FAR_MARGIN: f32 = 1.05;
const MIN_FOV: f32 = 1.0_f32.to_radians();
const MAX_FOV: f32 = 178.0_f32.to_radians();
const CUBE_FACES: [Vec3; 6] = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
const PCSS_MAX_RADIUS: f32 = 24.0;
const PCSS_MIN_RADIUS: f32 = 2.0;
const PCSS_RADIUS_FRACTION: f32 = 0.03125;
const PCSS_BLOCKER_TAPS: [(f32, f32); 16] = [
    (0.176_776_7, 0.0),
    (-0.225_772_2, 0.206_825_8),
    (0.034_558_1, -0.393_771_2),
    (0.284_571_2, 0.371_172_8),
    (-0.522_223_2, -0.092_373_9),
    (0.494_695_4, -0.314_684_7),
    (-0.165_465_9, 0.615_525),
    (-0.315_561_5, -0.607_594_4),
    (0.684_642_2, 0.250_030_2),
    (-0.712_256_1, 0.294_009),
    (0.343_354_5, -0.733_728_6),
    (0.253_730_2, 0.808_932),
    (-0.764_745_9, -0.443_185_9),
    (0.897_134, -0.197_232_4),
    (-0.547_506_9, 0.778_772_2),
    (-0.126_486_8, -0.976_089_7),
];
const PCSS_PCF_TAPS: [(f32, f32); 24] = [
    (0.144_337_6, 0.0),
    (-0.184_342_2, 0.168_872_6),
    (0.028_216_5, -0.321_512_8),
    (0.232_351_4, 0.303_061_3),
    (-0.426_393_4, -0.075_423_0),
    (0.403_917_1, -0.256_939),
    (-0.135_102_4, 0.502_574_1),
    (-0.257_654_9, -0.496_098_8),
    (0.559_008, 0.204_148_8),
    (-0.581_554_7, 0.240_057_3),
    (0.280_347_8, -0.599_086_9),
    (0.207_169_9, 0.660_490_2),
    (-0.624_412_4, -0.361_859_8),
    (0.732_506_8, -0.161_039_6),
    (-0.447_037_5, 0.635_864_9),
    (-0.103_276, -0.796_973_9),
    (0.634_013_5, 0.534_347_2),
    (-0.853_183_4, 0.035_281_8),
    (0.622_331_8, -0.619_303_2),
    (-0.041_636_4, 0.900_425_7),
    (-0.592_150_7, -0.709_594_4),
    (0.938_032_1, 0.126_210_9),
    (-0.794_792_7, 0.552_996),
    (0.217_183_1, -0.965_400_5),
];

pub(crate) fn pcss_max_radius(size: f32) -> f32 {
    (size * PCSS_RADIUS_FRACTION).clamp(PCSS_MIN_RADIUS, PCSS_MAX_RADIUS)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum DepthBias {
    Orthographic,
    Perspective { offset: f32, scale: f32 },
}

impl DepthBias {
    fn perspective(near: f32, far: f32, radius: f32) -> Self {
        Self::Perspective { offset: far / (far - near), scale: BIAS * 4.0 * radius * (far - near) / (far * near) }
    }

    fn value(self, z: f32) -> f32 {
        match self {
            Self::Orthographic => BIAS,
            Self::Perspective { offset, scale, .. } => scale * (offset - z) * (offset - z),
        }
    }
}

pub(crate) struct Plan {
    pub view_projections: Vec<Mat4>,
    pub size: usize,
    pub texel: f32,
    pub softness: f32,
    pub strength: f32,
    pub shadow_radius: f32,
    pub depth_bias: DepthBias,
    pub cube_center: Option<Vec3>,
    pub light_position: Option<Vec3>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Directional,
    Spot { cone_degrees: f32 },
    Point,
}

fn shape(light: &Light) -> Option<Shape> {
    if !light.cast_shadow {
        return None;
    }
    match light.kind {
        LightKind::Directional => Some(Shape::Directional),
        LightKind::Spot { cone_degrees } => Some(Shape::Spot { cone_degrees }),
        LightKind::Point => Some(Shape::Point),
        LightKind::Ambient | LightKind::Hemisphere { .. } | LightKind::RectArea { .. } => None,
    }
}

pub(crate) fn casts(light: &Light) -> bool {
    shape(light).is_some()
}

pub(crate) fn scene_bounds(points: impl IntoIterator<Item = Vec3>) -> (Vec3, f32) {
    let points: Vec<Vec3> = points.into_iter().collect();
    let (low, high) = points
        .iter()
        .fold((Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)), |(low, high), point| (low.min(*point), high.max(*point)));
    let center = (low + high) / 2.0;
    let radius = points.iter().map(|point| point.distance(center)).fold(0.0f32, f32::max).max(1e-3);
    (center, radius)
}

pub(crate) fn plan(lights: &[Light], center: Vec3, radius: f32) -> Result<Vec<Plan>> {
    let mut plans = Vec::new();
    let mut layers = 0;
    for (index, light) in lights.iter().enumerate() {
        let Some(shape) = shape(light) else {
            continue;
        };
        let kind = match shape {
            Shape::Directional => "directional",
            Shape::Spot { .. } => "spot",
            Shape::Point => "point",
        };
        layers += if shape == Shape::Point { CUBE_FACES.len() } else { 1 };
        if layers > MAX_LAYERS {
            return Err(Error::new(format!(
                "Scene3D: the lights need more than {MAX_LAYERS} shadow maps and light {index} ({kind}) is one too many; a point light takes six (one per cube face), a directional or spot light one. Set castShadow to false on some lights"
            )));
        }
        let (center, radius) =
            light.shadow_bounds.map_or((center, radius), |explicit| (light.target, explicit.max(1e-3)));
        let name = format!("Scene3D: light {index} ({kind}) casts a shadow but");
        let default_size = if shape == Shape::Directional { DEFAULT_SIZE } else { LOCAL_SIZE };
        let size = light.shadow_map_size.map_or(default_size, |size| size as usize).clamp(MIN_SIZE, MAX_SIZE);
        let (view_projections, texel, depth_bias, cube_center) = match shape {
            Shape::Directional => {
                let to_light = direction(light.position - light.target, &name)?;
                let eye = center + to_light * radius * 2.0;
                let view = Mat4::look_at_rh(eye, center, stable_up(to_light));
                let projection = Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, radius * 4.0);
                (vec![projection * view], 2.0 * radius / size as f32, DepthBias::Orthographic, None)
            }
            Shape::Spot { cone_degrees } => {
                let axis = direction(light.target - light.position, &name)?;
                let fov = (2.0 * cone_degrees.to_radians()).clamp(MIN_FOV, MAX_FOV);
                let (near, far) = depth_range(light.position, center, radius);
                let view = Mat4::look_at_rh(light.position, light.position + axis, stable_up(axis));
                (
                    vec![Mat4::perspective_rh(fov, 1.0, near, far) * view],
                    2.0 * (0.5 * fov).tan() / size as f32,
                    DepthBias::perspective(near, far, radius),
                    None,
                )
            }
            Shape::Point => {
                if !light.position.is_finite() {
                    return Err(Error::new(format!("{name} its position is not finite")));
                }
                let (near, far) = depth_range(light.position, center, radius);
                let views = CUBE_FACES.iter().map(|axis| {
                    Mat4::perspective_rh(std::f32::consts::FRAC_PI_2, 1.0, near, far)
                        * Mat4::look_at_rh(light.position, light.position + *axis, stable_up(*axis))
                });
                (views.collect(), 2.0 / size as f32, DepthBias::perspective(near, far, radius), Some(light.position))
            }
        };
        let light_position = (shape != Shape::Directional).then_some(light.position);
        plans.push(Plan {
            view_projections,
            size,
            texel,
            softness: light.shadow_softness.max(0.0),
            strength: light.shadow_strength.clamp(0.0, 1.0),
            shadow_radius: if light.shadow_radius.is_finite() { light.shadow_radius.max(0.0) } else { 0.0 },
            depth_bias,
            cube_center,
            light_position,
        });
    }
    Ok(plans)
}

fn direction(delta: Vec3, name: &str) -> Result<Vec3> {
    if !delta.is_finite() {
        return Err(Error::new(format!("{name} its position or target is not finite")));
    }
    if delta.length_squared() == 0.0 {
        return Err(Error::new(format!(
            "{name} its position and target coincide; move one of them or set castShadow to false"
        )));
    }
    Ok(delta.normalize())
}

fn depth_range(position: Vec3, center: Vec3, radius: f32) -> (f32, f32) {
    let distance = position.distance(center);
    let far = (distance + radius) * FAR_MARGIN;
    ((distance - radius).max(far * MIN_NEAR_FRACTION), far)
}

fn stable_up(axis: Vec3) -> Vec3 {
    if axis.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y }
}

pub(crate) fn cube_face(direction: Vec3) -> usize {
    let (x, y, z) = (direction.x.abs(), direction.y.abs(), direction.z.abs());
    if x >= y && x >= z {
        usize::from(direction.x < 0.0)
    } else if y >= z {
        2 + usize::from(direction.y < 0.0)
    } else {
        4 + usize::from(direction.z < 0.0)
    }
}

pub(crate) struct ShadowLayer {
    view_projection: Mat4,
    depth: Vec<f32>,
    size: usize,
}

impl ShadowLayer {
    fn build(casters: &[([Vec3; 3], Option<Vec4>)], view_projection: Mat4, size: usize, threads: usize) -> Self {
        let mut depth = vec![f32::INFINITY; size * size];
        let mut screen: Vec<[Vec3; 3]> = Vec::with_capacity(casters.len());
        for &(tri, clip_plane) in casters {
            project_clipped(tri, clip_plane, view_projection, size as f32, &mut screen);
        }
        let rows = size.div_ceil(threads.clamp(1, size));
        std::thread::scope(|scope| {
            for (index, band) in depth.chunks_mut(rows * size).enumerate() {
                let screen = &screen;
                scope.spawn(move || {
                    screen.iter().for_each(|&tri| rasterize(band, size, index * rows, tri));
                });
            }
        });
        Self { view_projection, depth, size }
    }
}

fn project_clipped(
    [a, b, c]: [Vec3; 3],
    clip_plane: Option<Vec4>,
    view_projection: Mat4,
    size: f32,
    out: &mut Vec<[Vec3; 3]>,
) {
    let polygon: Vec<(Vec4, f32)> = [a, b, c]
        .iter()
        .map(|point| {
            let d = clip_plane.map_or(0.0, |plane| plane.truncate().dot(*point) + plane.w);
            (view_projection * point.extend(1.0), d)
        })
        .collect();
    let polygon = match clip_plane {
        Some(_) if polygon.iter().all(|&(_, d)| d < 0.0) => return,
        Some(_) if polygon.iter().any(|&(_, d)| d < 0.0) => clip(polygon, |(_, d)| d),
        _ => polygon,
    };
    let polygon = clip(polygon, |(corner, _)| corner.z);
    let polygon = clip(polygon, |(corner, _)| corner.w - corner.z);
    let screen = |(corner, _): (Vec4, f32)| {
        let ndc = corner.truncate() / corner.w;
        Vec3::new((ndc.x * 0.5 + 0.5) * size, (0.5 - ndc.y * 0.5) * size, ndc.z)
    };
    for index in 1..polygon.len().saturating_sub(1) {
        out.push([screen(polygon[0]), screen(polygon[index]), screen(polygon[index + 1])]);
    }
}

fn clip(polygon: Vec<(Vec4, f32)>, inside: impl Fn((Vec4, f32)) -> f32) -> Vec<(Vec4, f32)> {
    if polygon.len() < 3 {
        return polygon;
    }
    let mut out = Vec::with_capacity(polygon.len() + 1);
    for index in 0..polygon.len() {
        let (a, b) = (polygon[index], polygon[(index + 1) % polygon.len()]);
        let (da, db) = (inside(a), inside(b));
        if da >= 0.0 {
            out.push(a);
        }
        if (da >= 0.0) != (db >= 0.0) {
            let t = da / (da - db);
            out.push((a.0.lerp(b.0, t), a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

pub(crate) struct LightShadow {
    plan: Plan,
    layers: Vec<ShadowLayer>,
}

impl LightShadow {
    pub(crate) fn rasterize(plan: Plan, casters: &[([Vec3; 3], Option<Vec4>)], threads: usize) -> Self {
        let layers =
            plan.view_projections.iter().map(|vp| ShadowLayer::build(casters, *vp, plan.size, threads)).collect();
        Self { plan, layers }
    }

    pub(crate) fn factor(&self, position: Vec3, normal: Vec3) -> f32 {
        let pcss_radius = self.plan.shadow_radius;
        let index = match self.plan.cube_center {
            None => 0,
            Some(center) => cube_face(position - center),
        };
        let texel = if pcss_radius > 0.0 {
            match self.plan.light_position {
                None => self.plan.texel,
                Some(origin) => self.plan.texel * position.distance(origin),
            }
        } else {
            match self.plan.cube_center {
                None => self.plan.texel,
                Some(center) => self.plan.texel * position.distance(center),
            }
        };
        let layer = &self.layers[index];
        let offset = position + normal * texel * 1.5 * self.plan.softness.max(1.0);
        let clip: Vec4 = layer.view_projection * offset.extend(1.0);
        let size = layer.size as f32;
        let (u, v, z) = match self.plan.depth_bias {
            DepthBias::Orthographic => ((clip.x * 0.5 + 0.5) * size, (0.5 - clip.y * 0.5) * size, clip.z),
            DepthBias::Perspective { .. } => {
                let ndc = clip.truncate() / clip.w;
                ((ndc.x * 0.5 + 0.5) * size, (0.5 - ndc.y * 0.5) * size, ndc.z)
            }
        };
        if !(0.0..size).contains(&u) || !(0.0..size).contains(&v) || !(0.0..=1.0).contains(&z) {
            return 1.0;
        }
        let bias = self.plan.depth_bias.value(z);
        if pcss_radius > 0.0 {
            let z_compare = z - bias;
            let max_radius = pcss_max_radius(size);
            let min_radius = (0.5 * self.plan.softness.max(1.0)).min(max_radius);
            let min_search = min_radius.max(1.5).min(max_radius);
            let search_radius = match self.plan.depth_bias {
                DepthBias::Orthographic => (pcss_radius * 2.0 / texel).clamp(min_search, max_radius),
                DepthBias::Perspective { .. } => (pcss_radius / texel).clamp(min_search, max_radius),
            };
            let max_texel = layer.size as i32 - 1;
            let mut blocker_sum = 0.0;
            let mut blocker_count = 0u32;
            for &(ox, oy) in &PCSS_BLOCKER_TAPS {
                let sx = ((u + ox * search_radius).floor() as i32).clamp(0, max_texel) as usize;
                let sy = ((v + oy * search_radius).floor() as i32).clamp(0, max_texel) as usize;
                let sample_z = layer.depth[sy * layer.size + sx];
                if sample_z < z_compare {
                    blocker_sum += sample_z;
                    blocker_count += 1;
                }
            }
            let raw = if blocker_count == 0 {
                1.0
            } else {
                let avg_blocker = blocker_sum / blocker_count as f32;
                let penumbra_texels = match self.plan.depth_bias {
                    DepthBias::Orthographic => pcss_radius * (z_compare - avg_blocker).max(0.0) * 2.0 * size,
                    DepthBias::Perspective { offset: bias_offset, .. } => {
                        let gap_ratio = ((z_compare - avg_blocker) / (bias_offset - z_compare)).max(0.0);
                        (pcss_radius * gap_ratio) / texel
                    }
                };
                let filter_radius = penumbra_texels.clamp(min_radius, max_radius);
                let hi = size - 0.5;
                let mut lit = 0.0;
                for &(ox, oy) in &PCSS_PCF_TAPS {
                    let su = (u + ox * filter_radius).clamp(0.5, hi);
                    let sv = (v + oy * filter_radius).clamp(0.5, hi);
                    lit += compare_bilinear(layer, su, sv, z, bias);
                }
                lit / PCSS_PCF_TAPS.len() as f32
            };
            return 1.0 - self.plan.strength * (1.0 - raw);
        }
        let px = u - 0.5;
        let py = v - 0.5;
        let x0 = px.floor();
        let y0 = py.floor();
        let fx = px - x0;
        let fy = py - y0;
        let raw = if (self.plan.softness - 1.0).abs() < 1e-6 {
            let x0 = x0 as i32;
            let y0 = y0 as i32;
            let wx = [1.0 - fx, 1.0, 1.0, fx];
            let wy = [1.0 - fy, 1.0, 1.0, fy];
            let max = layer.size as i32 - 1;
            let mut lit = 0.0;
            for (iy, &wy) in wy.iter().enumerate() {
                let sy = (y0 + iy as i32 - 1).clamp(0, max) as usize;
                let row = sy * layer.size;
                for (ix, &wx) in wx.iter().enumerate() {
                    let sx = (x0 + ix as i32 - 1).clamp(0, max) as usize;
                    if layer.depth[row + sx] + bias >= z {
                        lit += wx * wy;
                    }
                }
            }
            lit / 9.0
        } else {
            let w0x = 2.0 - fx;
            let w1x = 1.0 + fx;
            let w0y = 2.0 - fy;
            let w1y = 1.0 + fy;
            let hi = size - 0.5;
            let u0 = (u + (-1.0 - fx + 1.0 / w0x) * self.plan.softness).clamp(0.5, hi);
            let u1 = (u + (1.0 - fx + fx / w1x) * self.plan.softness).clamp(0.5, hi);
            let v0 = (v + (-1.0 - fy + 1.0 / w0y) * self.plan.softness).clamp(0.5, hi);
            let v1 = (v + (1.0 - fy + fy / w1y) * self.plan.softness).clamp(0.5, hi);
            let s00 = compare_bilinear(layer, u0, v0, z, bias);
            let s10 = compare_bilinear(layer, u1, v0, z, bias);
            let s01 = compare_bilinear(layer, u0, v1, z, bias);
            let s11 = compare_bilinear(layer, u1, v1, z, bias);
            ((w0x * s00 + w1x * s10) * w0y + (w0x * s01 + w1x * s11) * w1y) / 9.0
        };
        1.0 - self.plan.strength * (1.0 - raw)
    }
}

fn compare_bilinear(layer: &ShadowLayer, u: f32, v: f32, z: f32, bias: f32) -> f32 {
    let max = layer.size as i32 - 1;
    let px = (u - 0.5).clamp(0.0, max as f32);
    let py = (v - 0.5).clamp(0.0, max as f32);
    let x0 = px.floor() as i32;
    let y0 = py.floor() as i32;
    let x1 = (x0 + 1).min(max);
    let y1 = (y0 + 1).min(max);
    let fx = px - x0 as f32;
    let fy = py - y0 as f32;
    let sample = |sx: i32, sy: i32| {
        if layer.depth[sy as usize * layer.size + sx as usize] + bias >= z { 1.0 } else { 0.0 }
    };
    let top = sample(x0, y0) * (1.0 - fx) + sample(x1, y0) * fx;
    let bot = sample(x0, y1) * (1.0 - fx) + sample(x1, y1) * fx;
    top * (1.0 - fy) + bot * fy
}

fn rasterize(band: &mut [f32], size: usize, first_row: usize, [a, b, c]: [Vec3; 3]) {
    let area = cross2(b - a, c - a);
    if area.abs() < 1e-12 {
        return;
    }
    let side = |value: f32| (value.max(0.0) as usize).min(size);
    let min_x = side(a.x.min(b.x).min(c.x).floor());
    let max_x = side(a.x.max(b.x).max(c.x).ceil() + 1.0);
    let min_y = side(a.y.min(b.y).min(c.y).floor()).max(first_row);
    let max_y = side(a.y.max(b.y).max(c.y).ceil() + 1.0).min(first_row + band.len() / size);
    if min_x >= max_x {
        return;
    }
    let scale = 1.0 / area;
    let (edge0, edge1) = (c - b, a - c);
    for y in min_y..max_y {
        let py = y as f32 + 0.5;
        let (row0, row1) = (edge0.x * (py - b.y), edge1.x * (py - c.y));
        let start = (y - first_row) * size;
        let cells = &mut band[start + min_x..start + max_x];
        for (x, cell) in (min_x as u32..).zip(cells) {
            let px = x as f32 + 0.5;
            let w0 = (row0 - edge0.y * (px - b.x)) * scale;
            let w1 = (row1 - edge1.y * (px - c.x)) * scale;
            let w2 = 1.0 - w0 - w1;
            let z = w0 * a.z + w1 * b.z + w2 * c.z;
            let nearer = (w0 >= 0.0) & (w1 >= 0.0) & (w2 >= 0.0) & (z < *cell);
            *cell = if nearer { z } else { *cell };
        }
    }
}

fn cross2(a: Vec3, b: Vec3) -> f32 {
    a.x * b.y - a.y * b.x
}

#[cfg(test)]
mod tests {
    use super::*;

    fn occluder() -> [[Vec3; 3]; 2] {
        [
            [Vec3::new(-1.0, 2.0, -1.0), Vec3::new(0.0, 2.0, -1.0), Vec3::new(0.0, 2.0, 1.0)],
            [Vec3::new(-1.0, 2.0, -1.0), Vec3::new(0.0, 2.0, 1.0), Vec3::new(-1.0, 2.0, 1.0)],
        ]
    }

    fn sun() -> Light {
        Light { position: Vec3::Y, ..Light::default() }
    }

    #[test]
    fn shadow_edge_interpolates_within_a_single_texel() {
        let plan = plan(&[sun()], Vec3::ZERO, 4.0).expect("a plan").remove(0);
        let casters = occluder().map(|tri| (tri, None));
        let map = LightShadow::rasterize(plan, &casters, 1);
        let size = DEFAULT_SIZE as f32;
        let texel_world = 8.0 / size;
        let mut samples = Vec::new();
        for step in 0..16 {
            let x = (step as f32 - 8.0) * texel_world * 0.25;
            samples.push(map.factor(Vec3::new(x, 0.0, 0.0), Vec3::Y));
        }
        let distinct_mid: usize = samples.iter().filter(|&&v| v > 0.01 && v < 0.99).count();
        let non_ninths = samples.iter().any(|&v| {
            let scaled = v * 9.0;
            (scaled - scaled.round()).abs() > 0.05
        });
        assert!(
            distinct_mid >= 6 && non_ninths,
            "shadow penumbra should interpolate sub-texel instead of snapping to k/9: {samples:?}"
        );
    }

    fn spot() -> Light {
        Light { kind: LightKind::Spot { cone_degrees: 20.0 }, position: Vec3::new(0.0, 4.0, 0.0), ..Light::default() }
    }

    fn point() -> Light {
        Light { kind: LightKind::Point, position: Vec3::new(0.0, 1.5, 0.0), ..Light::default() }
    }

    #[test]
    fn a_plan_maps_every_shadow_light_to_orthographic_or_perspective_layers() {
        let lights = [sun(), Light::default(), spot(), point(), Light { kind: LightKind::Ambient, ..Light::default() }];
        let plans = plan(&lights, Vec3::ZERO, 3.0).expect("a plan");
        let shapes: Vec<(usize, usize)> = plans
            .iter()
            .map(|p| (p.view_projections.len(), usize::from(p.depth_bias != DepthBias::Orthographic)))
            .collect();
        assert_eq!(shapes, vec![(1, 0), (1, 0), (1, 1), (6, 1)]);
        assert_eq!(plans.iter().map(|p| p.size).collect::<Vec<_>>(), vec![2048, 2048, 1024, 1024]);
        assert!(plans[2].cube_center.is_none() && plans[3].cube_center == Some(Vec3::new(0.0, 1.5, 0.0)));
        assert!((plans[2].texel - 2.0 * (20.0_f32.to_radians()).tan() / 1024.0).abs() < 1e-9);
        assert!((plans[3].texel - 2.0 / 1024.0).abs() < 1e-9);
    }

    #[test]
    fn a_light_that_casts_no_shadow_is_skipped_and_ambient_lights_never_cast() {
        let lights = [Light { cast_shadow: false, ..sun() }, point()];
        let plans = plan(&lights, Vec3::ZERO, 3.0).expect("a plan");
        assert_eq!(plans.len(), 1);
        assert_eq!(plans[0].view_projections.len(), 6);
    }

    #[test]
    fn too_many_layers_fail_naming_the_light() {
        let lights: Vec<Light> = (0..5).map(|_| point()).collect();
        let error = plan(&lights, Vec3::ZERO, 3.0).err().map(|error| error.message().to_owned()).unwrap_or_default();
        assert!(error.contains("24") && error.contains("light 4 (point)"), "{error}");
    }

    #[test]
    fn a_shadow_light_without_a_direction_or_with_a_bad_position_fails_naming_it() {
        let cases: [(&str, Light); 3] = [
            ("directional", Light { target: Vec3::new(3.0, 5.0, 4.0), ..Light::default() }),
            (
                "spot",
                Light {
                    kind: LightKind::Spot { cone_degrees: 20.0 },
                    target: Vec3::new(3.0, 5.0, 4.0),
                    ..Light::default()
                },
            ),
            ("point", Light { kind: LightKind::Point, position: Vec3::splat(f32::NAN), ..Light::default() }),
        ];
        for (kind, light) in cases {
            let error =
                plan(&[light], Vec3::ZERO, 3.0).err().map(|error| error.message().to_owned()).unwrap_or_default();
            assert!(error.starts_with(&format!("Scene3D: light 0 ({kind}) casts a shadow but")), "{kind}: {error}");
        }
        let opt_out = Light { cast_shadow: false, target: Vec3::new(3.0, 5.0, 4.0), ..Light::default() };
        assert!(plan(&[opt_out], Vec3::ZERO, 3.0).expect("no plan").is_empty());
    }

    #[test]
    fn cube_faces_split_directions_by_their_dominant_axis() {
        assert_eq!(cube_face(Vec3::new(2.0, -1.0, 0.5)), 0);
        assert_eq!(cube_face(Vec3::new(-2.0, 1.0, 0.5)), 1);
        assert_eq!(cube_face(Vec3::new(1.0, 2.0, -0.5)), 2);
        assert_eq!(cube_face(Vec3::new(-1.0, -2.0, 0.5)), 3);
        assert_eq!(cube_face(Vec3::new(1.0, -1.0, 2.0)), 4);
        assert_eq!(cube_face(Vec3::new(-1.0, -1.0, -2.0)), 5);
        assert_eq!(cube_face(Vec3::new(1.0, 1.0, -1.0)), 0, "ties resolve to the lower face");
    }

    fn occluder_at(y: f32) -> [([Vec3; 3], Option<Vec4>); 2] {
        [
            ([Vec3::new(-1.0, y, -1.0), Vec3::new(0.0, y, -1.0), Vec3::new(0.0, y, 1.0)], None),
            ([Vec3::new(-1.0, y, -1.0), Vec3::new(0.0, y, 1.0), Vec3::new(-1.0, y, 1.0)], None),
        ]
    }

    fn penumbra_width(map: &LightShadow, span_world: f32) -> usize {
        let steps = 256;
        (0..steps)
            .filter(|&i| {
                let x = (i as f32 / (steps - 1) as f32 - 0.5) * span_world;
                let value = map.factor(Vec3::new(x, 0.0, 0.0), Vec3::Y);
                value > 0.05 && value < 0.95
            })
            .count()
    }

    #[test]
    fn pcss_cast_sharper_contact_shadow_than_elevated_shadow_and_zero_matches_baseline() {
        let base_plan = plan(&[sun()], Vec3::ZERO, 4.0).expect("plan").remove(0);
        let zero_light = Light { shadow_radius: 0.0, ..sun() };
        let zero_plan = plan(&[zero_light], Vec3::ZERO, 4.0).expect("plan").remove(0);
        let pcss_light = Light { shadow_radius: 0.12, ..sun() };
        let pcss_plan_near = plan(&[pcss_light], Vec3::ZERO, 4.0).expect("plan").remove(0);
        let pcss_plan_far = plan(&[pcss_light], Vec3::ZERO, 4.0).expect("plan").remove(0);

        let base_map = LightShadow::rasterize(base_plan, &occluder_at(1.5), 1);
        let zero_map = LightShadow::rasterize(zero_plan, &occluder_at(1.5), 1);
        let near_map = LightShadow::rasterize(pcss_plan_near, &occluder_at(0.1), 1);
        let far_map = LightShadow::rasterize(pcss_plan_far, &occluder_at(2.0), 1);

        for i in 0..64 {
            let x = (i as f32 - 32.0) * 0.005;
            assert_eq!(
                base_map.factor(Vec3::new(x, 0.0, 0.0), Vec3::Y).to_bits(),
                zero_map.factor(Vec3::new(x, 0.0, 0.0), Vec3::Y).to_bits(),
                "shadow_radius 0 matches omitted bit-identically"
            );
        }

        let near_width = penumbra_width(&near_map, 0.6);
        let far_width = penumbra_width(&far_map, 0.6);
        assert!(
            far_width > near_width * 2,
            "elevated occluder casts wider penumbra than contact occluder: near={near_width} far={far_width}"
        );
    }

    #[test]
    fn pcss_works_for_perspective_spot_and_point_lights() {
        let spot_light = Light { shadow_radius: 0.25, ..spot() };
        let spot_near = LightShadow::rasterize(
            plan(&[spot_light], Vec3::ZERO, 4.0).expect("plan").remove(0),
            &occluder_at(0.15),
            1,
        );
        let spot_far =
            LightShadow::rasterize(plan(&[spot_light], Vec3::ZERO, 4.0).expect("plan").remove(0), &occluder_at(2.0), 1);
        let spot_near_w = penumbra_width(&spot_near, 0.8);
        let spot_far_w = penumbra_width(&spot_far, 0.8);
        assert!(
            spot_far_w > spot_near_w * 2,
            "spot elevated penumbra wider than near: near={spot_near_w} far={spot_far_w}"
        );

        let point_light = Light { shadow_radius: 0.2, position: Vec3::new(0.0, 3.0, 0.0), ..point() };
        let point_near = LightShadow::rasterize(
            plan(&[point_light], Vec3::ZERO, 4.0).expect("plan").remove(0),
            &occluder_at(0.15),
            1,
        );
        let point_far = LightShadow::rasterize(
            plan(&[point_light], Vec3::ZERO, 4.0).expect("plan").remove(0),
            &occluder_at(1.6),
            1,
        );
        let point_near_w = penumbra_width(&point_near, 0.8);
        let point_far_w = penumbra_width(&point_far, 0.8);
        assert!(
            point_far_w > point_near_w * 2,
            "point elevated penumbra wider than near: near={point_near_w} far={point_far_w}"
        );
    }
}
