use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3, Vec4};

use crate::error::{Error, Result};
use crate::scene::Mesh;

const RING: u32 = 48;
const STACKS: u32 = 24;
const TUBE_RINGS: u32 = 160;
const TUBE_SIDES: u32 = 16;

struct Args<'a> {
    geometry: &'a str,
    values: &'a [f32],
}

impl Args<'_> {
    fn positive(&self, index: usize, default: f32) -> Result<f32> {
        let value = self.values.get(index).copied().unwrap_or(default);
        if value.is_finite() && value > 0.0 {
            Ok(value)
        } else {
            Err(Error::new(format!("geometry \"{}\" needs a positive argument {index}, not {value}", self.geometry)))
        }
    }

    fn detail(&self, index: usize) -> Result<u32> {
        let value = self.values.get(index).copied().unwrap_or(0.0);
        if value.fract() == 0.0 && (0.0..=4.0).contains(&value) {
            Ok(value as u32)
        } else {
            Err(Error::new(format!("geometry \"{}\" needs a whole detail from 0 to 4, not {value}", self.geometry)))
        }
    }

    fn count(&self, index: usize, default: u32) -> Result<u32> {
        let value = self.positive(index, default as f32)?.round();
        if (1.0..=512.0).contains(&value) {
            Ok(value as u32)
        } else {
            Err(Error::new(format!("geometry \"{}\" needs a segment count from 1 to 512, not {value}", self.geometry)))
        }
    }
}

pub fn primitive(kind: &str, args: &[f32]) -> Result<Mesh> {
    let args = Args { geometry: kind, values: args };
    let mesh = match kind {
        "box" => cuboid(args.positive(0, 1.0)?, args.positive(1, 1.0)?, args.positive(2, 1.0)?, 0.0),
        "roundedBox" => {
            let (width, height, depth) = (args.positive(0, 1.0)?, args.positive(1, 1.0)?, args.positive(2, 1.0)?);
            let radius = args.positive(3, 0.15)?;
            let limit = width.min(height).min(depth) / 2.0;
            if radius > limit {
                return Err(Error::new(format!(
                    "geometry \"roundedBox\" radius {radius} is more than half its smallest side"
                )));
            }
            cuboid(width, height, depth, radius)
        }
        "plane" => plane(args.positive(0, 1.0)?, args.positive(1, 1.0)?),
        "sphere" => sphere(args.positive(0, 1.0)?),
        "cylinder" => cylinder(args.positive(0, 0.5)?, args.positive(1, 1.0)?),
        "cone" => cone(args.positive(0, 0.5)?, args.positive(1, 1.0)?),
        "capsule" => capsule(args.positive(0, 0.4)?, args.positive(1, 1.0)?),
        "torus" => torus(args.positive(0, 1.0)?, args.positive(1, 0.35)?),
        "icosahedron" => icosahedron(args.positive(0, 1.0)?, args.detail(1)?),
        "torusKnot" => torus_knot(&args)?,
        other => return Err(Error::new(format!("unknown geometry \"{other}\""))),
    };
    mesh.check()?;
    Ok(mesh)
}

pub fn surface(columns: u32, rows: u32, positions: &[Vec3], colors: Option<Vec<Vec4>>) -> Result<Mesh> {
    if columns < 2 || rows < 2 {
        return Err(Error::new(format!("a surface needs at least 2 columns and 2 rows, not {columns}x{rows}")));
    }
    let count = columns as usize * rows as usize;
    if positions.len() != count {
        return Err(Error::new(format!("a surface of {columns}x{rows} needs {count} points, not {}", positions.len())));
    }
    let at = |row: u32, column: u32| positions[(row * columns + column) as usize];
    let mut mesh = Mesh::default();
    for row in 0..rows {
        for column in 0..columns {
            let before = column.saturating_sub(1);
            let after = (column + 1).min(columns - 1);
            let up = row.saturating_sub(1);
            let down = (row + 1).min(rows - 1);
            let du = at(row, after) - at(row, before);
            let dv = at(down, column) - at(up, column);
            let normal = du.cross(dv).try_normalize().unwrap_or(Vec3::Y);
            mesh.positions.push(at(row, column));
            mesh.normals.push(normal);
            mesh.uvs.push(Vec2::new(column as f32 / (columns - 1) as f32, row as f32 / (rows - 1) as f32));
        }
    }
    for row in 0..rows - 1 {
        for column in 0..columns - 1 {
            let a = row * columns + column;
            push_quad(&mut mesh, a, a + 1, a + columns + 1, a + columns);
        }
    }
    if let Some(colors) = colors {
        mesh.colors = colors;
    }
    mesh.check()?;
    Ok(mesh)
}

fn push_quad(mesh: &mut Mesh, a: u32, b: u32, c: u32, d: u32) {
    mesh.indices.extend_from_slice(&[a, b, c, a, c, d]);
}

fn finish(mut mesh: Mesh) -> Mesh {
    let front = mesh.indices.as_chunks::<3>().0.iter().find_map(|tri| {
        let (a, b, c) = (tri[0] as usize, tri[1] as usize, tri[2] as usize);
        let cross = (mesh.positions[b] - mesh.positions[a]).cross(mesh.positions[c] - mesh.positions[a]);
        (cross.length_squared() > 1e-20).then(|| {
            let normal = mesh.normals[a] + mesh.normals[b] + mesh.normals[c];
            cross.dot(normal) >= 0.0
        })
    });
    if front == Some(false) {
        for tri in mesh.indices.as_chunks_mut::<3>().0 {
            tri.swap(1, 2);
        }
    }
    mesh
}

fn face(
    mesh: &mut Mesh,
    center: Vec3,
    axes: (Vec3, Vec3),
    normal: Vec3,
    cells: u32,
    shape: &dyn Fn(Vec3, Vec3) -> (Vec3, Vec3),
) {
    let (u, v) = if axes.0.cross(axes.1).dot(normal) < 0.0 { (axes.1, axes.0) } else { axes };
    let base = mesh.positions.len() as u32;
    let stride = cells + 1;
    for j in 0..=cells {
        for i in 0..=cells {
            let s = i as f32 / cells as f32 * 2.0 - 1.0;
            let t = j as f32 / cells as f32 * 2.0 - 1.0;
            let (position, normal) = shape(center + u * s + v * t, normal);
            mesh.positions.push(position);
            mesh.normals.push(normal);
            mesh.uvs.push(Vec2::new(i as f32 / cells as f32, j as f32 / cells as f32));
        }
    }
    for j in 0..cells {
        for i in 0..cells {
            let a = base + j * stride + i;
            push_quad(mesh, a, a + 1, a + stride + 1, a + stride);
        }
    }
}

fn cuboid(width: f32, height: f32, depth: f32, radius: f32) -> Mesh {
    let half = Vec3::new(width, height, depth) / 2.0;
    let inner = half - Vec3::splat(radius);
    let rounded = |position: Vec3, normal: Vec3| {
        if radius <= 0.0 {
            return (position, normal);
        }
        let clamped = position.clamp(-inner, inner);
        let offset = position - clamped;
        if offset.length_squared() > 1e-12 {
            let direction = offset.normalize();
            (clamped + direction * radius, direction)
        } else {
            (position, normal)
        }
    };
    let cells = if radius > 0.0 { 10 } else { 1 };
    let (hx, hy, hz) = (Vec3::X * half.x, Vec3::Y * half.y, Vec3::Z * half.z);
    let mut mesh = Mesh::default();
    face(&mut mesh, hx, (-hz, hy), Vec3::X, cells, &rounded);
    face(&mut mesh, -hx, (hz, hy), -Vec3::X, cells, &rounded);
    face(&mut mesh, hy, (-hx, hz), Vec3::Y, cells, &rounded);
    face(&mut mesh, -hy, (hx, hz), -Vec3::Y, cells, &rounded);
    face(&mut mesh, hz, (hx, hy), Vec3::Z, cells, &rounded);
    face(&mut mesh, -hz, (-hx, hy), -Vec3::Z, cells, &rounded);
    finish(mesh)
}

fn plane(width: f32, height: f32) -> Mesh {
    let mut mesh = Mesh::default();
    face(&mut mesh, Vec3::ZERO, (Vec3::X * width / 2.0, Vec3::Y * height / 2.0), Vec3::Z, 1, &|p, n| (p, n));
    finish(mesh)
}

fn lathe(profile: &[(f32, f32, Vec2)]) -> Mesh {
    let columns = RING + 1;
    let mut arc = Vec::with_capacity(profile.len());
    let mut length = 0.0f32;
    for (index, &(radius, y, _)) in profile.iter().enumerate() {
        if index > 0 {
            let (previous_radius, previous_y, _) = profile[index - 1];
            length += (radius - previous_radius).hypot(y - previous_y);
        }
        arc.push(length);
    }
    let total = length.max(f32::MIN_POSITIVE);
    let mut mesh = Mesh::default();
    for (&(radius, y, normal), &along) in profile.iter().zip(&arc) {
        for column in 0..columns {
            let angle = column as f32 / RING as f32 * TAU;
            let (sin, cos) = angle.sin_cos();
            mesh.positions.push(Vec3::new(radius * cos, y, radius * sin));
            mesh.normals.push(Vec3::new(normal.x * cos, normal.y, normal.x * sin).normalize_or_zero());
            mesh.uvs.push(Vec2::new(column as f32 / RING as f32, along / total));
        }
    }
    for row in 0..profile.len() as u32 - 1 {
        for column in 0..RING {
            let a = row * columns + column;
            push_quad(&mut mesh, a, a + columns, a + columns + 1, a + 1);
        }
    }
    finish(mesh)
}

fn sphere(radius: f32) -> Mesh {
    let profile: Vec<(f32, f32, Vec2)> = (0..=STACKS)
        .map(|stack| {
            let theta = stack as f32 / STACKS as f32 * PI;
            (radius * theta.sin(), radius * theta.cos(), Vec2::new(theta.sin(), theta.cos()))
        })
        .collect();
    lathe(&profile)
}

fn cylinder(radius: f32, height: f32) -> Mesh {
    let half = height / 2.0;
    lathe(&[
        (0.0, -half, Vec2::new(0.0, -1.0)),
        (radius, -half, Vec2::new(0.0, -1.0)),
        (radius, -half, Vec2::new(1.0, 0.0)),
        (radius, half, Vec2::new(1.0, 0.0)),
        (radius, half, Vec2::new(0.0, 1.0)),
        (0.0, half, Vec2::new(0.0, 1.0)),
    ])
}

fn cone(radius: f32, height: f32) -> Mesh {
    let half = height / 2.0;
    let slope = Vec2::new(height, radius).normalize();
    lathe(&[
        (0.0, -half, Vec2::new(0.0, -1.0)),
        (radius, -half, Vec2::new(0.0, -1.0)),
        (radius, -half, slope),
        (0.0, half, slope),
    ])
}

fn capsule(radius: f32, length: f32) -> Mesh {
    let half = length / 2.0;
    let arc = |start: f32, end: f32, center: f32| -> Vec<(f32, f32, Vec2)> {
        (0..=STACKS)
            .map(|stack| {
                let theta = start + (end - start) * stack as f32 / STACKS as f32;
                (radius * theta.sin(), center + radius * theta.cos(), Vec2::new(theta.sin(), theta.cos()))
            })
            .collect()
    };
    let mut profile = arc(0.0, PI / 2.0, half);
    profile.extend(arc(PI / 2.0, PI, -half));
    lathe(&profile)
}

fn grid(rows: u32, columns: u32, sample: impl Fn(f32, f32) -> (Vec3, Vec3)) -> Mesh {
    let mut mesh = Mesh::default();
    for row in 0..=rows {
        for column in 0..=columns {
            let s = row as f32 / rows as f32;
            let t = column as f32 / columns as f32;
            let (position, normal) = sample(s, t);
            mesh.positions.push(position);
            mesh.normals.push(normal);
            mesh.uvs.push(Vec2::new(t, s));
        }
    }
    let stride = columns + 1;
    for row in 0..rows {
        for column in 0..columns {
            let a = row * stride + column;
            push_quad(&mut mesh, a, a + stride, a + stride + 1, a + 1);
        }
    }
    finish(mesh)
}

fn torus(major: f32, minor: f32) -> Mesh {
    grid(TUBE_RINGS, TUBE_SIDES * 3, |s, t| {
        let (sin_u, cos_u) = (s * TAU).sin_cos();
        let (sin_v, cos_v) = (t * TAU).sin_cos();
        let ring = major + minor * cos_v;
        (
            Vec3::new(ring * cos_u, minor * sin_v, ring * sin_u),
            Vec3::new(cos_v * cos_u, sin_v, cos_v * sin_u).normalize(),
        )
    })
}

fn torus_knot(args: &Args) -> Result<Mesh> {
    let (major, minor) = (args.positive(0, 1.0)?, args.positive(1, 0.4)?);
    let (p, q) = (args.count(2, 2)? as f32, args.count(3, 3)? as f32);
    let tube = args.positive(4, 0.12)?;
    let curve = move |s: f32| {
        let angle = s * TAU;
        let ring = major + minor * (q * angle).cos();
        Vec3::new(ring * (p * angle).cos(), ring * (p * angle).sin(), minor * (q * angle).sin())
    };
    let frames = knot_frames(&curve, TUBE_RINGS);
    Ok(grid(TUBE_RINGS, TUBE_SIDES, |s, t| {
        let row = ((s * TUBE_RINGS as f32).round() as usize).min(TUBE_RINGS as usize);
        let [center, normal_axis, binormal] = frames[row];
        let (sin_t, cos_t) = (t * TAU).sin_cos();
        let radial = normal_axis * cos_t + binormal * sin_t;
        (center + radial * tube, radial)
    }))
}

fn knot_frames(curve: &impl Fn(f32) -> Vec3, rings: u32) -> Vec<[Vec3; 3]> {
    const STEP: f32 = 1e-3;
    let step = 1.0 / rings as f32;
    let tangent = |s: f32| (curve(s + STEP) - curve(s - STEP)).normalize();
    let first = tangent(0.0);
    let helper = if first.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let mut normal = first.cross(helper).normalize();
    let mut transported = Vec::with_capacity(rings as usize + 1);
    for index in 0..=rings {
        let s = index as f32 * step;
        let t = tangent(s);
        if index > 0 {
            normal = (normal - t * normal.dot(t)).normalize();
        }
        transported.push((curve(s), t, normal));
    }
    let (_, _, last) = transported[rings as usize];
    let (_, _, start) = transported[0];
    let twist = last.cross(start).dot(first).atan2(last.dot(start));
    transported
        .into_iter()
        .enumerate()
        .map(|(index, (center, t, n))| {
            let angle = twist * index as f32 / rings as f32;
            let normal = n * angle.cos() + t.cross(n) * angle.sin();
            [center, normal, t.cross(normal)]
        })
        .collect()
}

fn icosahedron(radius: f32, detail: u32) -> Mesh {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let vertices = [
        Vec3::new(-1.0, t, 0.0),
        Vec3::new(1.0, t, 0.0),
        Vec3::new(-1.0, -t, 0.0),
        Vec3::new(1.0, -t, 0.0),
        Vec3::new(0.0, -1.0, t),
        Vec3::new(0.0, 1.0, t),
        Vec3::new(0.0, -1.0, -t),
        Vec3::new(0.0, 1.0, -t),
        Vec3::new(t, 0.0, -1.0),
        Vec3::new(t, 0.0, 1.0),
        Vec3::new(-t, 0.0, -1.0),
        Vec3::new(-t, 0.0, 1.0),
    ]
    .map(Vec3::normalize);
    const FACES: [[usize; 3]; 20] = [
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    let mut triangles: Vec<[Vec3; 3]> = FACES.iter().map(|face| face.map(|index| vertices[index])).collect();
    for _ in 0..detail.min(4) {
        triangles = triangles
            .iter()
            .flat_map(|[a, b, c]| {
                let ab = ((*a + *b) / 2.0).normalize();
                let bc = ((*b + *c) / 2.0).normalize();
                let ca = ((*c + *a) / 2.0).normalize();
                [[*a, ab, ca], [ab, *b, bc], [ca, bc, *c], [ab, bc, ca]]
            })
            .collect();
    }
    let mut mesh = Mesh::default();
    for [a, b, c] in triangles {
        let (a, b, c) = (a * radius, b * radius, c * radius);
        let mut normal = (b - a).cross(c - a).normalize();
        let (b, c) = if normal.dot(a + b + c) < 0.0 {
            normal = -normal;
            (c, b)
        } else {
            (b, c)
        };
        let base = mesh.positions.len() as u32;
        mesh.positions.extend([a, b, c]);
        mesh.normals.extend([normal; 3]);
        mesh.uvs.extend(seam_free([sphere_uv(a), sphere_uv(b), sphere_uv(c)]));
        mesh.indices.extend([base, base + 1, base + 2]);
    }
    mesh
}

fn sphere_uv(point: Vec3) -> Vec2 {
    let direction = point.normalize_or_zero();
    Vec2::new(0.5 + direction.z.atan2(direction.x) / TAU, 0.5 + direction.y.clamp(-1.0, 1.0).asin() / PI)
}

fn seam_free(mut uvs: [Vec2; 3]) -> [Vec2; 3] {
    let (low, high) = uvs.iter().fold((f32::MAX, f32::MIN), |(low, high), uv| (low.min(uv.x), high.max(uv.x)));
    if high - low > 0.5 {
        for uv in &mut uvs {
            if uv.x < 0.5 {
                uv.x += 1.0;
            }
        }
    }
    uvs
}

#[cfg(test)]
mod tests {
    use glam::Vec3;

    use super::{RING, TUBE_RINGS, TUBE_SIDES, primitive};

    #[test]
    fn lathe_shapes_carry_a_vertical_texture_coordinate() {
        let sphere = primitive("sphere", &[1.0]).expect("a sphere");
        let stride = RING as usize + 1;
        let first_ring = sphere.uvs[0].y;
        let second_ring = sphere.uvs[stride].y;
        assert!(second_ring > first_ring, "successive rings differ in v: {first_ring} then {second_ring}");
        assert!(sphere.uvs.iter().all(|uv| (0.0..=1.0).contains(&uv.y)), "v stays within 0 to 1");
        let last = sphere.uvs.last().expect("a vertex").y;
        assert!((last - 1.0).abs() < 1e-5, "the last ring closes at v 1, not {last}");
    }

    #[test]
    fn a_torus_knot_tube_has_no_twist_between_rings() {
        let knot = primitive("torusKnot", &[0.9, 0.3, 2.0, 3.0, 0.1]).expect("a knot");
        let stride = TUBE_SIDES as usize + 1;
        let normal = |row: usize| knot.normals[row * stride];
        for row in 0..TUBE_RINGS as usize {
            let turn = normal(row).dot(normal(row + 1));
            assert!(turn > 0.98, "ring {row} and {} turn by more than 11 degrees: {turn}", row + 1);
        }
        let closure = normal(0).dot(normal(TUBE_RINGS as usize));
        assert!(closure > 0.999, "the frame closes on itself: {closure}");
    }

    #[test]
    fn every_closed_shape_winds_its_front_faces_outward() {
        let shapes: [(&str, &[f32]); 7] = [
            ("box", &[1.0, 1.0, 1.0]),
            ("sphere", &[1.0]),
            ("cylinder", &[0.5, 1.0]),
            ("cone", &[0.5, 1.0]),
            ("capsule", &[0.4, 1.0]),
            ("icosahedron", &[1.0, 1.0]),
            ("torusKnot", &[0.9, 0.3, 2.0, 3.0, 0.1]),
        ];
        for (name, args) in shapes {
            let mesh = primitive(name, args).expect("a primitive");
            for tri in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|index| mesh.positions[index as usize]);
                let face = (b - a).cross(c - a);
                if face.length_squared() < 1e-12 {
                    continue;
                }
                let outward: Vec3 = [tri[0], tri[1], tri[2]].iter().map(|&index| mesh.normals[index as usize]).sum();
                assert!(face.dot(outward) >= -1e-6, "{name} has an inward-wound triangle");
            }
        }
    }
}
