use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::scene::{Material, Texture};
use crate::shade::{Lighting, Surface};

pub(crate) const TILE: u32 = 32;

#[derive(Clone, Copy, Debug)]
pub(crate) struct WVertex {
    pub world: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub color: Vec4,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct WTri {
    pub vertices: [WVertex; 3],
    pub material: u32,
    pub casts_shadow: bool,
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
        let centroid = tri.vertices.iter().map(|vertex| vertex.world).sum::<Vec3>() / 3.0;
        let key = centroid.distance_squared(eye);
        for index in 1..polygon.len() - 1 {
            let corners = [polygon[0], polygon[index], polygon[index + 1]];
            let inv_w = corners.map(|corner| 1.0 / corner.clip.w);
            let ndc = corners.map(|corner| corner.clip.truncate());
            let pixels = [0, 1, 2].map(|k| {
                Vec2::new((ndc[k].x * inv_w[k] * 0.5 + 0.5) * width, (0.5 - ndc[k].y * inv_w[k] * 0.5) * height)
            });
            let depth = [0, 1, 2].map(|k| ndc[k].z * inv_w[k]);
            let area = cross2(pixels[1] - pixels[0], pixels[2] - pixels[0]);
            if area.abs() < 1e-9 || (area > 0.0 && !material.double_sided) {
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
                back: area > 0.0,
                transparent: material.is_transparent(),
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
        a.transparent
            .cmp(&b.transparent)
            .then_with(|| if a.transparent { b.key.total_cmp(&a.key) } else { a.key.total_cmp(&b.key) })
    });
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Tile {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

pub(crate) struct Drawing<'a> {
    pub triangles: &'a [ScreenTri],
    pub materials: &'a [Material],
    pub lighting: &'a Lighting,
    pub eye: Vec3,
    pub samples: u32,
}

#[derive(Clone, Copy, Default)]
struct Hit {
    slot: usize,
    depth: f32,
}

const MAX_SAMPLES: usize = 16;

pub(crate) fn draw_tile(drawing: &Drawing, tile: Tile, bin: &[u32], depth: &mut [f32], color: &mut [[f32; 4]]) {
    let samples = drawing.samples;
    let stride = (tile.width * samples) as usize;
    let count = stride * (tile.height * samples) as usize;
    depth[..count].fill(f32::INFINITY);
    color[..count].fill([0.0; 4]);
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
                        if z >= depth[slot] {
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
                let behind = 1.0 - alpha;
                for hit in &hits[..hit_count] {
                    let below = color[hit.slot];
                    color[hit.slot] = [
                        red + below[0] * behind,
                        green + below[1] * behind,
                        blue + below[2] * behind,
                        alpha + below[3] * behind,
                    ];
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
    for k in 0..3 {
        let vertex = tri.vertices[k];
        world += vertex.world * lambda[k];
        normal += vertex.normal * lambda[k];
        uv += vertex.uv * lambda[k];
        vertex_color += vertex.color * lambda[k];
    }
    let mut albedo = material.color.truncate() * vertex_color.truncate();
    let mut alpha = material.color.w * vertex_color.w;
    if let Some(texture) = &material.texture {
        let texel = sample_texture(texture, uv);
        albedo *= texel.truncate();
        alpha *= texel.w;
    }
    if alpha <= 0.0 {
        return None;
    }
    let mut normal = normal.try_normalize().unwrap_or(Vec3::Y);
    if tri.back && material.double_sided {
        normal = -normal;
    }
    let shaded = if material.wireframe {
        albedo
    } else {
        let surface = Surface {
            position: world,
            normal,
            albedo,
            metalness: material.metalness,
            roughness: material.roughness,
            emissive: material.emissive,
        };
        drawing.lighting.shade(&surface, drawing.eye)
    };
    let premultiplied = shaded * alpha;
    Some([premultiplied.x, premultiplied.y, premultiplied.z, alpha])
}

fn sample_texture(texture: &Texture, uv: Vec2) -> Vec4 {
    let (width, height) = (texture.width as i64, texture.height as i64);
    let x = uv.x.rem_euclid(1.0) * texture.width as f32 - 0.5;
    let y = uv.y.rem_euclid(1.0) * texture.height as f32 - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let texel = |tx: f32, ty: f32| {
        let cx = (tx as i64).rem_euclid(width) as usize;
        let cy = (ty as i64).rem_euclid(height) as usize;
        texture.texels[cy * texture.width as usize + cx]
    };
    let top = texel(x0, y0).lerp(texel(x0 + 1.0, y0), fx);
    let bottom = texel(x0, y0 + 1.0).lerp(texel(x0 + 1.0, y0 + 1.0), fx);
    top.lerp(bottom, fy)
}
