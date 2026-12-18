use glam::{Mat4, Vec3, Vec4};

pub(crate) const DEFAULT_SIZE: usize = 2048;
const BIAS: f32 = 0.002;

pub(crate) struct ShadowMap {
    view_projection: Mat4,
    depth: Vec<f32>,
    size: usize,
    texel: f32,
    softness: f32,
    strength: f32,
}

impl ShadowMap {
    pub(crate) fn build(
        triangles: &[([Vec3; 3], Option<Vec4>)],
        to_light: Vec3,
        center: Vec3,
        radius: f32,
        size: usize,
        softness: f32,
        strength: f32,
        threads: usize,
    ) -> Self {
        let size = size.clamp(64, 4096);
        let up = if to_light.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
        let eye = center + to_light * radius * 2.0;
        let view = Mat4::look_at_rh(eye, center, up);
        let projection = Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, radius * 4.0);
        let view_projection = projection * view;
        let mut depth = vec![f32::INFINITY; size * size];
        let size_f = size as f32;
        let screen: Vec<([Vec3; 3], Option<[f32; 3]>)> = triangles
            .iter()
            .filter_map(|(tri, clip_plane)| {
                let clip_dists = match clip_plane {
                    Some(plane) => {
                        let normal = plane.truncate();
                        let d = tri.map(|point| normal.dot(point) + plane.w);
                        if d[0] < 0.0 && d[1] < 0.0 && d[2] < 0.0 {
                            return None;
                        }
                        if d[0] >= 0.0 && d[1] >= 0.0 && d[2] >= 0.0 { None } else { Some(d) }
                    }
                    None => None,
                };
                let projected = tri.map(|point| {
                    let clip = view_projection * point.extend(1.0);
                    Vec3::new((clip.x * 0.5 + 0.5) * size_f, (0.5 - clip.y * 0.5) * size_f, clip.z)
                });
                Some((projected, clip_dists))
            })
            .collect();
        let rows = size.div_ceil(threads.clamp(1, size));
        std::thread::scope(|scope| {
            for (index, band) in depth.chunks_mut(rows * size).enumerate() {
                let screen = &screen;
                scope.spawn(move || {
                    screen.iter().for_each(|&(tri, clip_dists)| rasterize(band, size, index * rows, tri, clip_dists));
                });
            }
        });
        Self {
            view_projection,
            depth,
            size,
            texel: 2.0 * radius / size_f,
            softness: softness.max(0.0),
            strength: strength.clamp(0.0, 1.0),
        }
    }

    fn compare_bilinear(&self, u: f32, v: f32, z: f32) -> f32 {
        let max = self.size as i32 - 1;
        let px = (u - 0.5).clamp(0.0, max as f32);
        let py = (v - 0.5).clamp(0.0, max as f32);
        let x0 = px.floor() as i32;
        let y0 = py.floor() as i32;
        let x1 = (x0 + 1).min(max);
        let y1 = (y0 + 1).min(max);
        let fx = px - x0 as f32;
        let fy = py - y0 as f32;
        let sample = |sx: i32, sy: i32| {
            if self.depth[sy as usize * self.size + sx as usize] + BIAS >= z { 1.0 } else { 0.0 }
        };
        let top = sample(x0, y0) * (1.0 - fx) + sample(x1, y0) * fx;
        let bot = sample(x0, y1) * (1.0 - fx) + sample(x1, y1) * fx;
        top * (1.0 - fy) + bot * fy
    }

    pub(crate) fn factor(&self, position: Vec3, normal: Vec3) -> f32 {
        let offset = position + normal * self.texel * 1.5 * self.softness.max(1.0);
        let clip: Vec4 = self.view_projection * offset.extend(1.0);
        let size = self.size as f32;
        let u = (clip.x * 0.5 + 0.5) * size;
        let v = (0.5 - clip.y * 0.5) * size;
        if !(0.0..size).contains(&u) || !(0.0..size).contains(&v) || !(0.0..=1.0).contains(&clip.z) {
            return 1.0;
        }
        let px = u - 0.5;
        let py = v - 0.5;
        let x0 = px.floor();
        let y0 = py.floor();
        let fx = px - x0;
        let fy = py - y0;
        let raw = if (self.softness - 1.0).abs() < 1e-6 {
            let x0 = x0 as i32;
            let y0 = y0 as i32;
            let wx = [1.0 - fx, 1.0, 1.0, fx];
            let wy = [1.0 - fy, 1.0, 1.0, fy];
            let max = self.size as i32 - 1;
            let mut lit = 0.0;
            for (iy, &wy) in wy.iter().enumerate() {
                let sy = (y0 + iy as i32 - 1).clamp(0, max) as usize;
                let row = sy * self.size;
                for (ix, &wx) in wx.iter().enumerate() {
                    let sx = (x0 + ix as i32 - 1).clamp(0, max) as usize;
                    if self.depth[row + sx] + BIAS >= clip.z {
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
            let u0 = (u + (-1.0 - fx + 1.0 / w0x) * self.softness).clamp(0.5, hi);
            let u1 = (u + (1.0 - fx + fx / w1x) * self.softness).clamp(0.5, hi);
            let v0 = (v + (-1.0 - fy + 1.0 / w0y) * self.softness).clamp(0.5, hi);
            let v1 = (v + (1.0 - fy + fy / w1y) * self.softness).clamp(0.5, hi);
            let s00 = self.compare_bilinear(u0, v0, clip.z);
            let s10 = self.compare_bilinear(u1, v0, clip.z);
            let s01 = self.compare_bilinear(u0, v1, clip.z);
            let s11 = self.compare_bilinear(u1, v1, clip.z);
            ((w0x * s00 + w1x * s10) * w0y + (w0x * s01 + w1x * s11) * w1y) / 9.0
        };
        1.0 - self.strength * (1.0 - raw)
    }
}

fn rasterize(band: &mut [f32], size: usize, first_row: usize, [a, b, c]: [Vec3; 3], clip_dists: Option<[f32; 3]>) {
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
            let unclipped = match clip_dists {
                Some([d0, d1, d2]) => w0 * d0 + w1 * d1 + w2 * d2 >= 0.0,
                None => true,
            };
            let z = w0 * a.z + w1 * b.z + w2 * c.z;
            let nearer = (w0 >= 0.0) & (w1 >= 0.0) & (w2 >= 0.0) & unclipped & (z < *cell);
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

    #[test]
    fn shadow_edge_interpolates_within_a_single_texel() {
        let blocker = [Vec3::new(-1.0, 2.0, -1.0), Vec3::new(0.0, 2.0, -1.0), Vec3::new(0.0, 2.0, 1.0)];
        let blocker2 = [Vec3::new(-1.0, 2.0, -1.0), Vec3::new(0.0, 2.0, 1.0), Vec3::new(-1.0, 2.0, 1.0)];
        let map =
            ShadowMap::build(&[(blocker, None), (blocker2, None)], Vec3::Y, Vec3::ZERO, 4.0, DEFAULT_SIZE, 1.0, 1.0, 1);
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
}
