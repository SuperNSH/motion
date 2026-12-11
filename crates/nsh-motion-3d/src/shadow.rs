use glam::{Mat4, Vec3, Vec4};

const SIZE: usize = 2048;
const BIAS: f32 = 0.002;

pub(crate) struct ShadowMap {
    view_projection: Mat4,
    depth: Vec<f32>,
    texel: f32,
}

impl ShadowMap {
    pub(crate) fn build(triangles: &[[Vec3; 3]], to_light: Vec3, center: Vec3, radius: f32) -> Self {
        let up = if to_light.y.abs() > 0.99 { Vec3::Z } else { Vec3::Y };
        let eye = center + to_light * radius * 2.0;
        let view = Mat4::look_at_rh(eye, center, up);
        let projection = Mat4::orthographic_rh(-radius, radius, -radius, radius, 0.0, radius * 4.0);
        let view_projection = projection * view;
        let mut depth = vec![f32::INFINITY; SIZE * SIZE];
        let size = SIZE as f32;
        for tri in triangles {
            let screen = tri.map(|point| {
                let clip = view_projection * point.extend(1.0);
                Vec3::new((clip.x * 0.5 + 0.5) * size, (0.5 - clip.y * 0.5) * size, clip.z)
            });
            rasterize(&mut depth, screen);
        }
        Self { view_projection, depth, texel: 2.0 * radius / size }
    }

    pub(crate) fn factor(&self, position: Vec3, normal: Vec3) -> f32 {
        let offset = position + normal * self.texel * 1.5;
        let clip: Vec4 = self.view_projection * offset.extend(1.0);
        let size = SIZE as f32;
        let u = (clip.x * 0.5 + 0.5) * size;
        let v = (0.5 - clip.y * 0.5) * size;
        if !(0.0..size).contains(&u) || !(0.0..size).contains(&v) || !(0.0..=1.0).contains(&clip.z) {
            return 1.0;
        }
        let (x, y) = (u as i32, v as i32);
        let mut lit = 0.0;
        for dy in -1..=1 {
            for dx in -1..=1 {
                let sx = (x + dx).clamp(0, SIZE as i32 - 1) as usize;
                let sy = (y + dy).clamp(0, SIZE as i32 - 1) as usize;
                if self.depth[sy * SIZE + sx] + BIAS >= clip.z {
                    lit += 1.0;
                }
            }
        }
        lit / 9.0
    }
}

fn rasterize(depth: &mut [f32], tri: [Vec3; 3]) {
    let (a, b, c) = (tri[0], tri[1], tri[2]);
    let area = cross2(b - a, c - a);
    if area.abs() < 1e-12 {
        return;
    }
    let min_x = a.x.min(b.x).min(c.x).floor().max(0.0) as usize;
    let min_y = a.y.min(b.y).min(c.y).floor().max(0.0) as usize;
    let max_x = (a.x.max(b.x).max(c.x).ceil().max(0.0) as usize).min(SIZE - 1);
    let max_y = (a.y.max(b.y).max(c.y).ceil().max(0.0) as usize).min(SIZE - 1);
    for y in min_y..=max_y {
        for x in min_x..=max_x {
            let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.0);
            let w0 = cross2(c - b, p - b) / area;
            let w1 = cross2(a - c, p - c) / area;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = w0 * a.z + w1 * b.z + w2 * c.z;
            let cell = &mut depth[y * SIZE + x];
            if z < *cell {
                *cell = z;
            }
        }
    }
}

fn cross2(a: Vec3, b: Vec3) -> f32 {
    a.x * b.y - a.y * b.x
}
