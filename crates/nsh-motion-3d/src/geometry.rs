use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3, Vec4};
use rustc_hash::FxHashMap;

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
    fn non_negative(&self, index: usize, default: f32) -> Result<f32> {
        let value = self.values.get(index).copied().unwrap_or(default);
        if value.is_finite() && value >= 0.0 {
            Ok(value)
        } else {
            Err(Error::new(format!(
                "geometry \"{}\" needs a non-negative argument {index}, not {value}",
                self.geometry
            )))
        }
    }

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

    fn segments(&self, index: usize, default: u32) -> Result<u32> {
        let value = self.values.get(index).copied().unwrap_or(default as f32);
        if value.is_finite() && value.fract() == 0.0 && (3.0..=512.0).contains(&value) {
            Ok(value as u32)
        } else {
            Err(Error::new(format!(
                "geometry \"{}\" needs a whole segment count from 3 to 512, not {value}",
                self.geometry
            )))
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
        "frustum" => frustum(
            args.non_negative(0, 0.5)?,
            args.non_negative(1, 0.25)?,
            args.positive(2, 1.0)?,
            args.segments(3, 32)?,
        )?,
        "circle" => circle(args.positive(0, 1.0)?, args.segments(1, 32)?)?,
        "capsule" => capsule(args.positive(0, 0.4)?, args.positive(1, 1.0)?),
        "torus" => torus(args.positive(0, 1.0)?, args.positive(1, 0.35)?),
        "icosahedron" => icosahedron(args.positive(0, 1.0)?, args.detail(1)?),
        "tetrahedron" => tetrahedron(args.positive(0, 1.0)?, args.detail(1)?),
        "octahedron" => octahedron(args.positive(0, 1.0)?, args.detail(1)?),
        "dodecahedron" => dodecahedron(args.positive(0, 1.0)?, args.detail(1)?),
        "torusKnot" => torus_knot(&args)?,
        "ring" => ring(args.non_negative(0, 0.5)?, args.positive(1, 1.0)?, args.count(2, 32)?)?,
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

pub fn ring(inner_radius: f32, outer_radius: f32, segments: u32) -> Result<Mesh> {
    if !(inner_radius.is_finite() && inner_radius >= 0.0) {
        return Err(Error::new(format!("ring innerRadius must be 0 or more, not {inner_radius}")));
    }
    if !(outer_radius.is_finite() && outer_radius > inner_radius) {
        return Err(Error::new(format!(
            "ring outerRadius {outer_radius} must be greater than innerRadius {inner_radius}"
        )));
    }
    if !(3..=512).contains(&segments) {
        return Err(Error::new(format!("ring segments must be from 3 to 512, not {segments}")));
    }
    let mut mesh = Mesh::default();
    let ratio = inner_radius / outer_radius;
    for i in 0..=segments {
        let angle = i as f32 / segments as f32 * TAU;
        let (sin, cos) = angle.sin_cos();
        mesh.positions.push(Vec3::new(inner_radius * cos, inner_radius * sin, 0.0));
        mesh.normals.push(Vec3::Z);
        mesh.uvs.push(Vec2::new(0.5 + 0.5 * ratio * cos, 0.5 - 0.5 * ratio * sin));
        mesh.positions.push(Vec3::new(outer_radius * cos, outer_radius * sin, 0.0));
        mesh.normals.push(Vec3::Z);
        mesh.uvs.push(Vec2::new(0.5 + 0.5 * cos, 0.5 - 0.5 * sin));
    }
    for i in 0..segments {
        let base = i * 2;
        push_quad(&mut mesh, base, base + 1, base + 3, base + 2);
    }
    let mesh = finish(mesh);
    mesh.check()?;
    Ok(mesh)
}

pub fn lathe_mesh(
    points: &[Vec2],
    segments: u32,
    phi_start: f32,
    phi_length: f32,
    colors: Option<&[Vec4]>,
) -> Result<Mesh> {
    if points.len() < 2 {
        return Err(Error::new("lathe needs at least 2 profile points"));
    }
    if points.iter().any(|p| !p.is_finite() || p.x < 0.0) {
        return Err(Error::new("lathe points must be finite with non-negative radius"));
    }
    if !(3..=512).contains(&segments) {
        return Err(Error::new(format!("lathe segments must be from 3 to 512, not {segments}")));
    }
    if !phi_start.is_finite() || !(phi_length.is_finite() && phi_length > 0.0) {
        return Err(Error::new("lathe phiStart must be finite and phiLength must be above 0"));
    }
    let columns = segments + 1;
    let total_vertices = points.len() * columns as usize;
    if let Some(c) = colors
        && c.len() != points.len()
        && c.len() != total_vertices
    {
        return Err(Error::new(format!(
            "lathe colors must have {} (per-ring) or {total_vertices} (per-vertex) entries, not {}",
            points.len(),
            c.len()
        )));
    }
    let signed: f32 = points.windows(2).map(|w| (w[0].x + w[1].x) * (w[1].y - w[0].y)).sum();
    let sign = if signed >= 0.0 { 1.0 } else { -1.0 };
    let seg_normals: Vec<Vec2> = points
        .windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            Vec2::new(d.y * sign, -d.x * sign).normalize_or_zero()
        })
        .collect();
    let mut profile_normals = Vec::with_capacity(points.len());
    for i in 0..points.len() {
        let prev = if i > 0 { seg_normals[i - 1] } else { Vec2::ZERO };
        let next = if i < seg_normals.len() { seg_normals[i] } else { Vec2::ZERO };
        let combined = if prev.length_squared() > 0.0 && next.length_squared() > 0.0 {
            if prev.dot(next) < -0.99 { next } else { (prev + next).normalize_or(next) }
        } else if next.length_squared() > 0.0 {
            next
        } else if prev.length_squared() > 0.0 {
            prev
        } else {
            Vec2::X
        };
        profile_normals.push(combined);
    }
    let mut arc = Vec::with_capacity(points.len());
    let mut length = 0.0f32;
    for (i, &p) in points.iter().enumerate() {
        if i > 0 {
            length += p.distance(points[i - 1]);
        }
        arc.push(length);
    }
    let total_arc = length.max(f32::MIN_POSITIVE);
    let mut mesh = Mesh::default();
    mesh.positions.reserve(total_vertices);
    mesh.normals.reserve(total_vertices);
    mesh.uvs.reserve(total_vertices);
    if colors.is_some() {
        mesh.colors.reserve(total_vertices);
    }
    for (row, (&pt, (&norm, &along))) in points.iter().zip(profile_normals.iter().zip(&arc)).enumerate() {
        for col in 0..columns {
            let u = col as f32 / segments as f32;
            let angle = phi_start + u * phi_length;
            let (sin, cos) = angle.sin_cos();
            mesh.positions.push(Vec3::new(pt.x * cos, pt.y, pt.x * sin));
            let n = Vec3::new(norm.x * cos, norm.y, norm.x * sin).normalize_or(Vec3::Y);
            mesh.normals.push(n);
            mesh.uvs.push(Vec2::new(u, along / total_arc));
            if let Some(c) = colors {
                let color = if c.len() == points.len() { c[row] } else { c[row * columns as usize + col as usize] };
                mesh.colors.push(color);
            }
        }
    }
    for row in 0..points.len() as u32 - 1 {
        for col in 0..segments {
            let a = row * columns + col;
            push_quad(&mut mesh, a, a + columns, a + columns + 1, a + 1);
        }
    }
    let mesh = finish(mesh);
    mesh.check()?;
    Ok(mesh)
}

pub fn polygon(points: &[Vec2]) -> Result<Mesh> {
    if points.iter().any(|p| !p.is_finite()) {
        return Err(Error::new("polygon points must be finite"));
    }
    let mut pts: Vec<Vec2> = Vec::with_capacity(points.len());
    for &p in points {
        if pts.last().is_none_or(|prev| prev.distance_squared(p) > 1e-10) {
            pts.push(p);
        }
    }
    while pts.len() > 1 && pts.first().zip(pts.last()).is_some_and(|(a, b)| a.distance_squared(*b) <= 1e-10) {
        pts.pop();
    }
    if pts.len() < 3 {
        return Err(Error::new("polygon needs at least 3 distinct points"));
    }
    let area: f32 = pts.iter().zip(pts.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>() * 0.5;
    if area.abs() <= 1e-12 {
        return Err(Error::new("polygon has zero area"));
    }
    if area < 0.0 {
        pts.reverse();
    }
    let (mut min_x, mut min_y, mut max_x, mut max_y) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for &p in &pts {
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    let span_x = (max_x - min_x).max(1e-6);
    let span_y = (max_y - min_y).max(1e-6);
    let mut mesh = Mesh::default();
    for &p in &pts {
        mesh.positions.push(Vec3::new(p.x, p.y, 0.0));
        mesh.normals.push(Vec3::Z);
        mesh.uvs.push(Vec2::new((p.x - min_x) / span_x, 1.0 - (p.y - min_y) / span_y));
    }
    let mut ring: Vec<u32> = (0..pts.len() as u32).collect();
    let mut guard = ring.len() * ring.len() + 4;
    while ring.len() > 3 && guard > 0 {
        guard -= 1;
        let n = ring.len();
        let mut clipped = false;
        for i in 0..n {
            let prev = ring[(i + n - 1) % n];
            let curr = ring[i];
            let next = ring[(i + 1) % n];
            let (a, b, c) = (pts[prev as usize], pts[curr as usize], pts[next as usize]);
            if cross2(b - a, c - a) <= 1e-12 {
                continue;
            }
            let has_inside = ring
                .iter()
                .any(|&idx| idx != prev && idx != curr && idx != next && point_in_tri(pts[idx as usize], a, b, c));
            if !has_inside {
                mesh.indices.extend_from_slice(&[prev, curr, next]);
                ring.remove(i);
                clipped = true;
                break;
            }
        }
        if !clipped {
            break;
        }
    }
    if ring.len() == 3 {
        mesh.indices.extend_from_slice(&[ring[0], ring[1], ring[2]]);
    } else if ring.len() > 3 {
        for i in 1..ring.len() - 1 {
            mesh.indices.extend_from_slice(&[ring[0], ring[i], ring[i + 1]]);
        }
    }
    let mesh = finish(mesh);
    mesh.check()?;
    Ok(mesh)
}

fn cross2(a: Vec2, b: Vec2) -> f32 {
    a.x * b.y - a.y * b.x
}

fn point_in_tri(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let c0 = cross2(b - a, p - a);
    let c1 = cross2(c - b, p - b);
    let c2 = cross2(a - c, p - c);
    c0 >= -1e-9 && c1 >= -1e-9 && c2 >= -1e-9
}

pub fn tube(
    path: &[Vec3],
    radius: f32,
    tubular_segments: Option<u32>,
    radial_segments: u32,
    closed: bool,
) -> Result<Mesh> {
    let min_points = if closed { 3 } else { 2 };
    if path.len() < min_points {
        return Err(Error::new(format!("tube needs at least {min_points} path points")));
    }
    if path.iter().any(|p| !p.is_finite()) {
        return Err(Error::new("tube path points must be finite"));
    }
    if !(radius.is_finite() && radius > 0.0) {
        return Err(Error::new(format!("tube radius must be above 0, not {radius}")));
    }
    if !(3..=256).contains(&radial_segments) {
        return Err(Error::new(format!("tube radialSegments must be from 3 to 256, not {radial_segments}")));
    }
    if let Some(segs) = tubular_segments
        && !(1..=2048).contains(&segs)
    {
        return Err(Error::new(format!("tube tubularSegments must be from 1 to 2048, not {segs}")));
    }
    let mut raw: Vec<Vec3> = Vec::with_capacity(path.len() + usize::from(closed));
    for &p in path {
        if raw.last().is_none_or(|prev| prev.distance_squared(p) > 1e-12) {
            raw.push(p);
        }
    }
    if closed && raw.len() > 1 && raw.first().zip(raw.last()).is_some_and(|(a, b)| a.distance_squared(*b) <= 1e-12) {
        raw.pop();
    }
    if raw.len() < min_points {
        return Err(Error::new("tube path has too few distinct points"));
    }
    if closed {
        raw.push(raw[0]);
    }
    let centers: Vec<Vec3> = match tubular_segments {
        None => raw,
        Some(segs) => resample_polyline(&raw, segs as usize),
    };
    let rings = centers.len() - 1;
    let tangents: Vec<Vec3> = (0..=rings)
        .map(|i| {
            let dir = if closed && (i == 0 || i == rings) {
                centers[1] - centers[rings - 1]
            } else if i == 0 {
                centers[1] - centers[0]
            } else if i == rings {
                centers[rings] - centers[rings - 1]
            } else {
                centers[i + 1] - centers[i - 1]
            };
            dir.try_normalize().unwrap_or(Vec3::Y)
        })
        .collect();
    let first_t = tangents[0];
    let helper = if first_t.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let mut normal = first_t.cross(helper).normalize_or(Vec3::X);
    let mut frames = Vec::with_capacity(rings + 1);
    for i in 0..=rings {
        let t = tangents[i];
        if i > 0 {
            let prev_t = tangents[i - 1];
            let axis = prev_t.cross(t);
            let axis_len = axis.length();
            if axis_len > 1e-6 {
                let axis = axis / axis_len;
                let angle = prev_t.dot(t).clamp(-1.0, 1.0).acos();
                let (s, c) = angle.sin_cos();
                normal = normal * c + axis.cross(normal) * s + axis * (axis.dot(normal) * (1.0 - c));
            }
            normal = (normal - t * normal.dot(t)).normalize_or(normal);
        }
        frames.push((centers[i], t, normal));
    }
    if closed {
        let (_, t0, n0) = frames[0];
        let (_, _, n_end) = frames[rings];
        let twist = n_end.cross(n0).dot(t0).atan2(n_end.dot(n0));
        for (i, (_, t, n)) in frames.iter_mut().enumerate() {
            let angle = twist * (i as f32 / rings as f32);
            let (s, c) = angle.sin_cos();
            *n = (*n * c + t.cross(*n) * s).normalize_or(*n);
        }
    }
    let columns = radial_segments + 1;
    let mut mesh = Mesh::default();
    mesh.positions.reserve((rings + 1) * columns as usize);
    mesh.normals.reserve((rings + 1) * columns as usize);
    mesh.uvs.reserve((rings + 1) * columns as usize);
    for (row, &(center, tangent, n)) in frames.iter().enumerate() {
        let b = tangent.cross(n).normalize_or(Vec3::Z);
        let v = row as f32 / rings as f32;
        for col in 0..columns {
            let u = col as f32 / radial_segments as f32;
            let (sin, cos) = (u * TAU).sin_cos();
            let radial = (n * cos + b * sin).normalize_or(n);
            mesh.positions.push(center + radial * radius);
            mesh.normals.push(radial);
            mesh.uvs.push(Vec2::new(u, v));
        }
    }
    for row in 0..rings as u32 {
        for col in 0..radial_segments {
            let a = row * columns + col;
            push_quad(&mut mesh, a, a + columns, a + columns + 1, a + 1);
        }
    }
    let mesh = finish(mesh);
    mesh.check()?;
    Ok(mesh)
}

pub fn edges(mesh: &Mesh, threshold_degrees: f32) -> Result<Vec<[Vec3; 2]>> {
    mesh.check()?;
    if !(threshold_degrees.is_finite() && (0.0..=180.0).contains(&threshold_degrees)) {
        return Err(Error::new(format!(
            "Edges3D: threshold must be a finite number from 0 to 180, not {threshold_degrees}"
        )));
    }
    if mesh.positions.iter().any(|p| !p.is_finite()) {
        return Err(Error::new("Edges3D: mesh positions must be finite"));
    }
    if mesh.indices.is_empty() {
        return Ok(Vec::new());
    }
    let max_abs = mesh.positions.iter().map(|p| p.abs().max_element()).fold(1.0f32, f32::max);
    let quant_scale = 1e5 / f64::from(max_abs);
    type VertexKey = [i64; 3];
    type EdgeKey = (VertexKey, VertexKey);
    let keys: Vec<VertexKey> = mesh
        .positions
        .iter()
        .map(|p| {
            [
                (f64::from(p.x) * quant_scale).round() as i64,
                (f64::from(p.y) * quant_scale).round() as i64,
                (f64::from(p.z) * quant_scale).round() as i64,
            ]
        })
        .collect();
    struct EdgeEntry {
        points: [Vec3; 2],
        first: Vec3,
        second: Option<Vec3>,
        extra: Vec<Vec3>,
    }
    let mut map: FxHashMap<EdgeKey, EdgeEntry> =
        FxHashMap::with_capacity_and_hasher(mesh.indices.len(), Default::default());
    for tri in mesh.indices.as_chunks::<3>().0 {
        let [i0, i1, i2] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [p0, p1, p2] = [mesh.positions[i0], mesh.positions[i1], mesh.positions[i2]];
        let cross = (p1 - p0).cross(p2 - p0);
        if cross.length_squared() <= 1e-20 {
            continue;
        }
        let normal = cross.normalize();
        for (a_idx, b_idx) in [(i0, i1), (i1, i2), (i2, i0)] {
            let (ka, kb) = (keys[a_idx], keys[b_idx]);
            if ka == kb {
                continue;
            }
            let (edge_key, seg) = if ka < kb {
                ((ka, kb), [mesh.positions[a_idx], mesh.positions[b_idx]])
            } else {
                ((kb, ka), [mesh.positions[b_idx], mesh.positions[a_idx]])
            };
            match map.get_mut(&edge_key) {
                Some(entry) => {
                    if entry.second.is_none() {
                        entry.second = Some(normal);
                    } else {
                        entry.extra.push(normal);
                    }
                }
                None => {
                    map.insert(edge_key, EdgeEntry { points: seg, first: normal, second: None, extra: Vec::new() });
                }
            }
        }
    }
    let mut kept: Vec<(EdgeKey, [Vec3; 2])> = Vec::new();
    for (edge_key, entry) in map {
        let keep = match entry.second {
            None => true,
            Some(second) if entry.extra.is_empty() => {
                entry.first.dot(second).clamp(-1.0, 1.0).acos().to_degrees() >= threshold_degrees
            }
            Some(second) => {
                let mut all = Vec::with_capacity(2 + entry.extra.len());
                all.push(entry.first);
                all.push(second);
                all.extend(entry.extra);
                (0..all.len()).any(|i| {
                    ((i + 1)..all.len())
                        .any(|j| all[i].dot(all[j]).clamp(-1.0, 1.0).acos().to_degrees() >= threshold_degrees)
                })
            }
        };
        if keep {
            kept.push((edge_key, entry.points));
        }
    }
    kept.sort_unstable_by_key(|a| a.0);
    Ok(kept.into_iter().map(|(_, seg)| seg).collect())
}

fn resample_polyline(points: &[Vec3], segments: usize) -> Vec<Vec3> {
    let mut cum = Vec::with_capacity(points.len());
    let mut total = 0.0f32;
    cum.push(0.0);
    for pair in points.windows(2) {
        total += pair[0].distance(pair[1]);
        cum.push(total);
    }
    if total <= 1e-9 {
        return vec![points[0]; segments + 1];
    }
    let mut out = Vec::with_capacity(segments + 1);
    let mut cursor = 0usize;
    for i in 0..=segments {
        let target = total * (i as f32 / segments as f32);
        while cursor + 1 < cum.len() - 1 && cum[cursor + 1] < target {
            cursor += 1;
        }
        let span = (cum[cursor + 1] - cum[cursor]).max(1e-9);
        let t = ((target - cum[cursor]) / span).clamp(0.0, 1.0);
        out.push(points[cursor].lerp(points[cursor + 1], t));
    }
    out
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

fn frustum(bottom_radius: f32, top_radius: f32, height: f32, segments: u32) -> Result<Mesh> {
    if !(bottom_radius > 0.0 || top_radius > 0.0) {
        return Err(Error::new("geometry \"frustum\" needs at least one positive radius"));
    }
    let half = height / 2.0;
    let slope = Vec2::new(height, bottom_radius - top_radius).normalize();
    let columns = segments + 1;
    let mut mesh = Mesh::default();
    for (row, (radius, y)) in [(bottom_radius, -half), (top_radius, half)].into_iter().enumerate() {
        let v = row as f32;
        for col in 0..columns {
            let u = col as f32 / segments as f32;
            let (sin, cos) = (u * TAU).sin_cos();
            mesh.positions.push(Vec3::new(radius * cos, y, radius * sin));
            mesh.normals.push(Vec3::new(slope.x * cos, slope.y, slope.x * sin).normalize_or_zero());
            mesh.uvs.push(Vec2::new(u, v));
        }
    }
    for col in 0..segments {
        let bot = col;
        let top = columns + col;
        if bottom_radius > 0.0 && top_radius > 0.0 {
            push_quad(&mut mesh, bot, top, top + 1, bot + 1);
        } else if top_radius == 0.0 {
            mesh.indices.extend_from_slice(&[bot, top, bot + 1]);
        } else {
            mesh.indices.extend_from_slice(&[bot, top, top + 1]);
        }
    }
    for (radius, y, normal_y, flip) in [(bottom_radius, -half, -1.0, false), (top_radius, half, 1.0, true)] {
        if radius <= 0.0 {
            continue;
        }
        let center = mesh.positions.len() as u32;
        let normal = Vec3::new(0.0, normal_y, 0.0);
        mesh.positions.push(Vec3::new(0.0, y, 0.0));
        mesh.normals.push(normal);
        mesh.uvs.push(Vec2::new(0.5, 0.5));
        for col in 0..columns {
            let angle = col as f32 / segments as f32 * TAU;
            let (sin, cos) = angle.sin_cos();
            mesh.positions.push(Vec3::new(radius * cos, y, radius * sin));
            mesh.normals.push(normal);
            let uv_y = if flip { 0.5 - 0.5 * sin } else { 0.5 + 0.5 * sin };
            mesh.uvs.push(Vec2::new(0.5 + 0.5 * cos, uv_y));
        }
        for col in 0..segments {
            if flip {
                mesh.indices.extend_from_slice(&[center, center + 2 + col, center + 1 + col]);
            } else {
                mesh.indices.extend_from_slice(&[center, center + 1 + col, center + 2 + col]);
            }
        }
    }
    Ok(finish(mesh))
}

fn circle(radius: f32, segments: u32) -> Result<Mesh> {
    let mut mesh = Mesh::default();
    mesh.positions.push(Vec3::ZERO);
    mesh.normals.push(Vec3::Z);
    mesh.uvs.push(Vec2::new(0.5, 0.5));
    for col in 0..=segments {
        let angle = col as f32 / segments as f32 * TAU;
        let (sin, cos) = angle.sin_cos();
        mesh.positions.push(Vec3::new(radius * cos, radius * sin, 0.0));
        mesh.normals.push(Vec3::Z);
        mesh.uvs.push(Vec2::new(0.5 + 0.5 * cos, 0.5 - 0.5 * sin));
    }
    for col in 0..segments {
        mesh.indices.extend_from_slice(&[0, 1 + col, 2 + col]);
    }
    Ok(finish(mesh))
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

fn subdivided_polyhedron(mut triangles: Vec<[Vec3; 3]>, radius: f32, detail: u32) -> Mesh {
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

fn tetrahedron(radius: f32, detail: u32) -> Mesh {
    let vertices =
        [Vec3::new(1.0, 1.0, 1.0), Vec3::new(-1.0, -1.0, 1.0), Vec3::new(-1.0, 1.0, -1.0), Vec3::new(1.0, -1.0, -1.0)]
            .map(Vec3::normalize);
    const FACES: [[usize; 3]; 4] = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
    let triangles = FACES.iter().map(|face| face.map(|index| vertices[index])).collect();
    subdivided_polyhedron(triangles, radius, detail)
}

fn octahedron(radius: f32, detail: u32) -> Mesh {
    let vertices = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(-1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
        Vec3::new(0.0, 0.0, -1.0),
    ];
    const FACES: [[usize; 3]; 8] =
        [[0, 2, 4], [4, 2, 1], [1, 2, 5], [5, 2, 0], [0, 4, 3], [4, 1, 3], [1, 5, 3], [5, 0, 3]];
    let triangles = FACES.iter().map(|face| face.map(|index| vertices[index])).collect();
    subdivided_polyhedron(triangles, radius, detail)
}

fn dodecahedron(radius: f32, detail: u32) -> Mesh {
    let t = (1.0 + 5f32.sqrt()) / 2.0;
    let r = 1.0 / t;
    let vertices = [
        Vec3::new(-1.0, -1.0, -1.0),
        Vec3::new(-1.0, -1.0, 1.0),
        Vec3::new(-1.0, 1.0, -1.0),
        Vec3::new(-1.0, 1.0, 1.0),
        Vec3::new(1.0, -1.0, -1.0),
        Vec3::new(1.0, -1.0, 1.0),
        Vec3::new(1.0, 1.0, -1.0),
        Vec3::new(1.0, 1.0, 1.0),
        Vec3::new(0.0, -r, -t),
        Vec3::new(0.0, -r, t),
        Vec3::new(0.0, r, -t),
        Vec3::new(0.0, r, t),
        Vec3::new(-r, -t, 0.0),
        Vec3::new(-r, t, 0.0),
        Vec3::new(r, -t, 0.0),
        Vec3::new(r, t, 0.0),
        Vec3::new(-t, 0.0, -r),
        Vec3::new(t, 0.0, -r),
        Vec3::new(-t, 0.0, r),
        Vec3::new(t, 0.0, r),
    ]
    .map(Vec3::normalize);
    const PENTAGONS: [[usize; 5]; 12] = [
        [3, 11, 7, 15, 13],
        [6, 10, 2, 13, 15],
        [1, 12, 14, 5, 9],
        [0, 8, 4, 14, 12],
        [7, 19, 17, 6, 15],
        [5, 14, 4, 17, 19],
        [2, 16, 18, 3, 13],
        [1, 18, 16, 0, 12],
        [7, 11, 9, 5, 19],
        [3, 18, 1, 9, 11],
        [6, 17, 4, 8, 10],
        [2, 10, 8, 0, 16],
    ];
    let triangles = PENTAGONS
        .iter()
        .flat_map(|&[a, b, c, d, e]| [[a, b, c], [a, c, d], [a, d, e]])
        .map(|face| face.map(|index| vertices[index]))
        .collect();
    subdivided_polyhedron(triangles, radius, detail)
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
    let triangles = FACES.iter().map(|face| face.map(|index| vertices[index])).collect();
    subdivided_polyhedron(triangles, radius, detail)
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
    use glam::{Vec3, Vec3Swizzles};

    use super::{RING, TUBE_RINGS, TUBE_SIDES, edges, primitive};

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
        let shapes: [(&str, &[f32]); 11] = [
            ("box", &[1.0, 1.0, 1.0]),
            ("sphere", &[1.0]),
            ("cylinder", &[0.5, 1.0]),
            ("cone", &[0.5, 1.0]),
            ("frustum", &[0.5, 0.25, 1.0, 16.0]),
            ("capsule", &[0.4, 1.0]),
            ("icosahedron", &[1.0, 1.0]),
            ("tetrahedron", &[1.0, 1.0]),
            ("octahedron", &[1.0, 1.0]),
            ("dodecahedron", &[1.0, 1.0]),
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

    #[test]
    fn ring_lathe_polygon_and_tube_build_valid_outward_meshes() {
        use glam::{Vec2, Vec4};
        use std::f32::consts::TAU;

        let ring = primitive("ring", &[0.4, 1.0, 24.0]).expect("ring");
        assert_eq!(ring.triangle_count(), 48);
        assert!(ring.normals.iter().all(|n| (n.z - 1.0).abs() < 1e-5));

        let profile = [Vec2::new(0.5, -1.0), Vec2::new(1.0, 0.0), Vec2::new(0.3, 1.0)];
        let ring_colors = [Vec4::new(1.0, 0.0, 0.0, 1.0), Vec4::new(0.0, 1.0, 0.0, 1.0), Vec4::new(0.0, 0.0, 1.0, 1.0)];
        let lathe = super::lathe_mesh(&profile, 16, 0.0, TAU, Some(&ring_colors)).expect("lathe");
        assert_eq!(lathe.colors.len(), lathe.positions.len());
        assert_eq!(lathe.colors[0], ring_colors[0]);
        assert_eq!(lathe.colors[17], ring_colors[1]);
        for tri in lathe.indices.as_chunks::<3>().0 {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| lathe.positions[i as usize]);
            let face = (b - a).cross(c - a);
            if face.length_squared() < 1e-12 {
                continue;
            }
            let outward: Vec3 = [tri[0], tri[1], tri[2]].iter().map(|&i| lathe.normals[i as usize]).sum();
            assert!(face.dot(outward) >= -1e-5, "lathe triangle wound outward");
        }

        let concave = [
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 2.0),
            Vec2::new(0.0, 2.0),
        ];
        let poly = super::polygon(&concave).expect("polygon");
        let area: f32 = poly
            .indices
            .as_chunks::<3>()
            .0
            .iter()
            .map(|tri| {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| poly.positions[i as usize]);
                (b - a).cross(c - a).length() * 0.5
            })
            .sum();
        assert!((area - 3.0).abs() < 1e-5, "concave L polygon area {area}");

        let path = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.5, 0.0), Vec3::new(2.0, 0.0, 1.0)];
        let open_tube = super::tube(&path, 0.15, Some(12), 8, false).expect("open tube");
        assert_eq!(open_tube.triangle_count(), 12 * 8 * 2);

        let loop_path: Vec<Vec3> = (0..16)
            .map(|i| {
                let a = i as f32 / 16.0 * TAU;
                Vec3::new(a.cos(), 0.2 * (2.0 * a).sin(), a.sin())
            })
            .collect();
        let closed_tube = super::tube(&loop_path, 0.1, Some(32), 8, true).expect("closed tube");
        let stride = 9usize;
        let closure = closed_tube.normals[0].dot(closed_tube.normals[32 * stride]);
        assert!(closure > 0.99, "closed tube frame closes smoothly: {closure}");
    }

    #[test]
    fn platonic_solids_have_exact_counts_radii_outward_normals_and_subdivision() {
        let cases = [("tetrahedron", 4usize), ("octahedron", 8usize), ("dodecahedron", 36usize)];
        for (name, base_tris) in cases {
            let radius = 1.75f32;
            for detail in [0u32, 1, 2] {
                let mesh = primitive(name, &[radius, detail as f32]).expect(name);
                mesh.check().expect("valid mesh");
                let expected_tris = base_tris * 4usize.pow(detail);
                assert_eq!(mesh.triangle_count(), expected_tris, "{name} detail {detail} triangles");
                for p in &mesh.positions {
                    assert!((p.length() - radius).abs() < 1e-4, "{name} vertex radius {} != {radius}", p.length());
                }
                for (n, uv) in mesh.normals.iter().zip(&mesh.uvs) {
                    assert!((n.length() - 1.0).abs() < 1e-4, "{name} normal not unit: {n:?}");
                    assert!(uv.is_finite(), "{name} uv not finite: {uv:?}");
                }
                let mut signed_volume = 0.0f32;
                for tri in mesh.indices.as_chunks::<3>().0 {
                    let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| mesh.positions[i as usize]);
                    let face = (b - a).cross(c - a);
                    signed_volume += a.dot(face) / 6.0;
                    let centroid = (a + b + c) / 3.0;
                    let normal = mesh.normals[tri[0] as usize];
                    assert!(normal.dot(centroid) > 0.0, "{name} detail {detail} inward normal");
                    assert!(face.dot(normal) > 0.0, "{name} detail {detail} inward winding");
                }
                assert!(signed_volume > 0.0, "{name} detail {detail} positive volume {signed_volume}");
            }
            let default_mesh = primitive(name, &[]).expect("default args");
            assert_eq!(default_mesh.triangle_count(), base_tris);
            assert!((default_mesh.positions[0].length() - 1.0).abs() < 1e-4);
            assert!(primitive(name, &[0.0, 0.0]).is_err(), "{name} rejects zero radius");
            assert!(primitive(name, &[-1.0, 0.0]).is_err(), "{name} rejects negative radius");
            assert!(primitive(name, &[f32::NAN, 0.0]).is_err(), "{name} rejects NaN radius");
            assert!(primitive(name, &[1.0, 5.0]).is_err(), "{name} rejects detail > 4");
            assert!(primitive(name, &[1.0, 1.5]).is_err(), "{name} rejects fractional detail");
        }
    }

    fn assert_outward_closed_mesh(mesh: &crate::scene::Mesh, label: &str) {
        mesh.check().expect("valid mesh");
        let mut signed_volume = 0.0f32;
        for tri in mesh.indices.as_chunks::<3>().0 {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| mesh.positions[i as usize]);
            let face = (b - a).cross(c - a);
            assert!(face.length_squared() > 1e-12, "{label} has degenerate triangle");
            signed_volume += a.dot(face) / 6.0;
            let outward: Vec3 = [tri[0], tri[1], tri[2]].iter().map(|&i| mesh.normals[i as usize]).sum();
            assert!(face.dot(outward) > 0.0, "{label} has inward-wound triangle");
        }
        assert!(signed_volume > 0.0, "{label} signed volume {signed_volume} must be positive");
        for (n, uv) in mesh.normals.iter().zip(&mesh.uvs) {
            assert!((n.length() - 1.0).abs() < 1e-4, "{label} normal not unit: {n:?}");
            assert!(uv.is_finite(), "{label} uv not finite: {uv:?}");
        }
    }

    #[test]
    fn frustum_builds_capped_and_pointed_meshes_with_outward_winding() {
        let normal = primitive("frustum", &[0.8, 0.4, 1.5, 16.0]).expect("frustum");
        assert_outward_closed_mesh(&normal, "frustum");
        assert_eq!(normal.triangle_count(), 16 * 4);
        let min_y = normal.positions.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let max_y = normal.positions.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!((min_y + 0.75).abs() < 1e-5, "min_y {min_y}");
        assert!((max_y - 0.75).abs() < 1e-5, "max_y {max_y}");
        assert!(normal.normals.iter().any(|n| (*n - Vec3::Y).length() < 1e-5), "top cap present");
        assert!(normal.normals.iter().any(|n| (*n + Vec3::Y).length() < 1e-5), "bottom cap present");

        let defaults = primitive("frustum", &[]).expect("default frustum");
        assert_outward_closed_mesh(&defaults, "default frustum");
        assert_eq!(defaults.triangle_count(), 32 * 4);

        let pointed = primitive("frustum", &[0.6, 0.0, 1.2, 16.0]).expect("pointed frustum");
        assert_outward_closed_mesh(&pointed, "pointed frustum");
        assert_eq!(pointed.triangle_count(), 16 * 2);
        assert!(!pointed.normals.iter().any(|n| (*n - Vec3::Y).length() < 1e-5), "top cap omitted");
        assert!(pointed.normals.iter().any(|n| (*n + Vec3::Y).length() < 1e-5), "bottom cap present");

        let inverted = primitive("frustum", &[0.0, 0.6, 1.2, 16.0]).expect("inverted frustum");
        assert_outward_closed_mesh(&inverted, "inverted frustum");
        assert_eq!(inverted.triangle_count(), 16 * 2);
        assert!(inverted.normals.iter().any(|n| (*n - Vec3::Y).length() < 1e-5), "top cap present");
        assert!(!inverted.normals.iter().any(|n| (*n + Vec3::Y).length() < 1e-5), "bottom cap omitted");

        for bad in [
            &[0.0, 0.0, 1.0][..],
            &[-0.5, 0.2, 1.0][..],
            &[0.5, -0.2, 1.0][..],
            &[f32::NAN, 0.2, 1.0][..],
            &[0.5, 0.2, 0.0][..],
            &[0.5, 0.2, -1.0][..],
            &[0.5, 0.2, 1.0, 2.0][..],
            &[0.5, 0.2, 1.0, 513.0][..],
            &[0.5, 0.2, 1.0, 4.5][..],
        ] {
            assert!(primitive("frustum", bad).is_err(), "frustum rejects {bad:?}");
        }
    }

    #[test]
    fn circle_builds_xy_disc_facing_pos_z() {
        let disc = primitive("circle", &[0.75, 24.0]).expect("circle");
        disc.check().expect("valid mesh");
        assert_eq!(disc.positions.len(), 26);
        assert_eq!(disc.triangle_count(), 24);
        assert!(disc.positions.iter().all(|p| p.z.abs() < 1e-6), "circle lies in XY plane");
        let max_r = disc.positions.iter().map(|p| p.xy().length()).fold(0.0f32, f32::max);
        assert!((max_r - 0.75).abs() < 1e-5, "max radius {max_r}");
        assert!(disc.normals.iter().all(|n| (*n - Vec3::Z).length() < 1e-5), "circle faces +Z");
        for tri in disc.indices.as_chunks::<3>().0 {
            let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| disc.positions[i as usize]);
            let face = (b - a).cross(c - a);
            assert!(face.z > 0.0, "circle triangle faces +Z: {face:?}");
        }

        let defaults = primitive("circle", &[]).expect("default circle");
        defaults.check().expect("valid mesh");
        assert_eq!(defaults.positions.len(), 34);
        assert_eq!(defaults.triangle_count(), 32);

        for bad in [&[0.0][..], &[-1.0][..], &[f32::NAN][..], &[1.0, 2.0][..], &[1.0, 513.0][..], &[1.0, 5.5][..]] {
            assert!(primitive("circle", bad).is_err(), "circle rejects {bad:?}");
        }
    }

    #[test]
    fn edges_extracts_exact_cube_edges_and_respects_threshold() {
        let cube = primitive("box", &[1.0, 1.0, 1.0]).expect("box");
        let crease = edges(&cube, 15.0).expect("cube edges at 15 deg");
        assert_eq!(crease.len(), 12, "unit cube has 12 crease edges, not diagonal splits");
        for [a, b] in &crease {
            let len = (*b - *a).length();
            assert!((len - 1.0).abs() < 1e-4, "cube edge length should be 1.0, got {len}");
        }
        let high = edges(&cube, 91.0).expect("cube edges at 91 deg");
        assert!(high.is_empty(), "90 deg cube creases vanish above 91 deg: {}", high.len());

        let plane = primitive("plane", &[2.0, 1.0]).expect("plane");
        let boundary = edges(&plane, 15.0).expect("plane boundary edges");
        assert_eq!(boundary.len(), 4, "single plane has 4 boundary edges");

        let cylinder = primitive("cylinder", &[0.5, 1.0]).expect("cylinder");
        let cyl_edges = edges(&cylinder, 15.0).expect("cylinder rim edges");
        assert_eq!(
            cyl_edges.len(),
            RING as usize * 2,
            "cylinder keeps top and bottom rims without cap spokes or wall seams"
        );

        for bad in [-1.0, 181.0, f32::NAN, f32::INFINITY] {
            let err = edges(&cube, bad).expect_err("invalid threshold").to_string();
            assert!(err.contains("Edges3D"), "expected Edges3D in error for {bad}: {err}");
        }
    }
}
