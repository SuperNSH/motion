use glam::{Vec2, Vec3};

use crate::error::{Error, Result};
use crate::scene::Mesh;

const SMOOTH_COS: f32 = 0.82;

pub fn extrusion(contours: &[Vec<Vec2>], depth: f32) -> Result<Mesh> {
    if !(depth.is_finite() && depth > 0.0) {
        return Err(Error::new(format!("an extrusion needs a depth above 0, not {depth}")));
    }
    let mut loops: Vec<Vec<Vec2>> = Vec::new();
    for contour in contours {
        if contour.iter().any(|point| !point.is_finite()) {
            return Err(Error::new("an extrusion has a point that is not finite"));
        }
        let mut points: Vec<Vec2> = Vec::with_capacity(contour.len());
        for &point in contour {
            if points.last().is_none_or(|prev| prev.distance_squared(point) > 1e-10) {
                points.push(point);
            }
        }
        while points.len() > 1
            && points.first().zip(points.last()).is_some_and(|(a, b)| a.distance_squared(*b) <= 1e-10)
        {
            points.pop();
        }
        if points.len() >= 3 {
            loops.push(points);
        }
    }
    if loops.is_empty() {
        return Err(Error::new("an extrusion needs at least one contour of three or more points"));
    }
    let solid_inside: Vec<bool> = (0..loops.len())
        .map(|index| {
            let start = loops[index][0];
            let nested =
                loops.iter().enumerate().filter(|(other, polygon)| *other != index && contains(polygon, start)).count();
            nested % 2 == 0
        })
        .collect();
    for (polygon, solid) in loops.iter_mut().zip(solid_inside) {
        if (signed_area(polygon) > 0.0) != solid {
            polygon.reverse();
        }
    }
    let mut mesh = Mesh::default();
    for polygon in &loops {
        let count = polygon.len();
        for index in 0..count {
            let a = polygon[index];
            let b = polygon[(index + 1) % count];
            let before = polygon[(index + count - 1) % count];
            let after = polygon[(index + 2) % count];
            let normal = edge_normal(a, b);
            let at_a = blend_normal(normal, edge_normal(before, a));
            let at_b = blend_normal(normal, edge_normal(b, after));
            let corners = [a.extend(depth), b.extend(depth), b.extend(0.0), a.extend(0.0)];
            let normals = [at_a.extend(0.0), at_b.extend(0.0), at_b.extend(0.0), at_a.extend(0.0)];
            let facing = normal.extend(0.0);
            triangle(&mut mesh, [corners[0], corners[1], corners[2]], [normals[0], normals[1], normals[2]], facing);
            triangle(&mut mesh, [corners[0], corners[2], corners[3]], [normals[0], normals[2], normals[3]], facing);
        }
    }
    for [a, b, c] in cover(&loops) {
        triangle(&mut mesh, [a.extend(depth), b.extend(depth), c.extend(depth)], [Vec3::Z; 3], Vec3::Z);
        triangle(&mut mesh, [a.extend(0.0), b.extend(0.0), c.extend(0.0)], [Vec3::NEG_Z; 3], Vec3::NEG_Z);
    }
    mesh.check()?;
    Ok(mesh)
}

fn triangle(mesh: &mut Mesh, corners: [Vec3; 3], normals: [Vec3; 3], facing: Vec3) {
    let turns = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
    let order = if turns.dot(facing) < 0.0 { [0, 2, 1] } else { [0, 1, 2] };
    let base = mesh.positions.len() as u32;
    for index in order {
        mesh.positions.push(corners[index]);
        mesh.normals.push(normals[index]);
        mesh.uvs.push(Vec2::ZERO);
    }
    mesh.indices.extend([base, base + 1, base + 2]);
}

fn edge_normal(a: Vec2, b: Vec2) -> Vec2 {
    let direction = b - a;
    Vec2::new(direction.y, -direction.x).normalize_or_zero()
}

fn blend_normal(this: Vec2, other: Vec2) -> Vec2 {
    if this.dot(other) >= SMOOTH_COS { (this + other).normalize_or(this) } else { this }
}

fn cover(loops: &[Vec<Vec2>]) -> Vec<[Vec2; 3]> {
    let mut heights: Vec<f32> = loops.iter().flatten().map(|point| point.y).collect();
    heights.sort_by(f32::total_cmp);
    heights.dedup();
    let edges: Vec<(Vec2, Vec2)> = loops
        .iter()
        .flat_map(|polygon| (0..polygon.len()).map(move |index| (polygon[index], polygon[(index + 1) % polygon.len()])))
        .filter(|(a, b)| a.y != b.y)
        .collect();
    let mut triangles = Vec::new();
    for band in heights.windows(2) {
        let (low, high) = (band[0], band[1]);
        let middle = (low + high) / 2.0;
        let mut crossings: Vec<(f32, Vec2, Vec2)> = edges
            .iter()
            .filter(|(a, b)| a.y.min(b.y) <= low && a.y.max(b.y) >= high)
            .map(|&(a, b)| (x_at(a, b, middle), Vec2::new(x_at(a, b, low), low), Vec2::new(x_at(a, b, high), high)))
            .collect();
        crossings.sort_by(|left, right| left.0.total_cmp(&right.0));
        for pair in crossings.as_chunks::<2>().0 {
            let (left, right) = (pair[0], pair[1]);
            triangles.push([left.1, right.1, right.2]);
            triangles.push([left.1, right.2, left.2]);
        }
    }
    triangles
}

fn x_at(a: Vec2, b: Vec2, y: f32) -> f32 {
    a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y)
}

fn signed_area(polygon: &[Vec2]) -> f32 {
    polygon.iter().zip(polygon.iter().cycle().skip(1)).map(|(a, b)| a.x * b.y - b.x * a.y).sum::<f32>() / 2.0
}

fn contains(polygon: &[Vec2], point: Vec2) -> bool {
    let mut inside = false;
    let mut previous = polygon[polygon.len() - 1];
    for &current in polygon {
        if (current.y > point.y) != (previous.y > point.y)
            && point.x < (previous.x - current.x) * (point.y - current.y) / (previous.y - current.y) + current.x
        {
            inside = !inside;
        }
        previous = current;
    }
    inside
}

#[cfg(test)]
mod tests {
    use glam::Vec2;

    use super::extrusion;
    use crate::scene::Mesh;

    fn square(low: f32, high: f32) -> Vec<Vec2> {
        vec![Vec2::new(low, low), Vec2::new(high, low), Vec2::new(high, high), Vec2::new(low, high)]
    }

    fn cap_area(mesh: &Mesh, z: f32) -> f32 {
        mesh.indices
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|tri| tri.iter().all(|&index| mesh.positions[index as usize].z == z))
            .map(|tri| {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|index| mesh.positions[index as usize]);
                (b - a).cross(c - a).length() / 2.0
            })
            .sum()
    }

    #[test]
    fn a_square_is_two_caps_and_four_walls() {
        let mesh = extrusion(&[square(0.0, 1.0)], 0.5).expect("a square extrudes");
        assert_eq!(mesh.triangle_count(), 12);
        assert!((cap_area(&mesh, 0.5) - 1.0).abs() < 1e-5);
        assert!((cap_area(&mesh, 0.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_hole_is_left_open() {
        let mesh = extrusion(&[square(0.0, 4.0), square(1.0, 3.0)], 0.5).expect("a ring extrudes");
        assert!((cap_area(&mesh, 0.5) - 12.0).abs() < 1e-4, "16 less the hole's 4");
    }

    #[test]
    fn a_hole_listed_in_either_order_is_the_same_solid() {
        let outer_first = extrusion(&[square(0.0, 4.0), square(1.0, 3.0)], 0.5).expect("a ring extrudes");
        let mut hole = square(1.0, 3.0);
        hole.reverse();
        let mut outer = square(0.0, 4.0);
        outer.reverse();
        let reversed = extrusion(&[hole, outer], 0.5).expect("a ring extrudes");
        assert!((cap_area(&reversed, 0.5) - cap_area(&outer_first, 0.5)).abs() < 1e-4);
    }

    #[test]
    fn a_concave_outline_fills_its_corner() {
        let l_shape = vec![
            Vec2::new(0.0, 0.0),
            Vec2::new(2.0, 0.0),
            Vec2::new(2.0, 1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(1.0, 2.0),
            Vec2::new(0.0, 2.0),
        ];
        let mesh = extrusion(&[l_shape], 1.0).expect("an L extrudes");
        assert!((cap_area(&mesh, 1.0) - 3.0).abs() < 1e-5);
    }

    #[test]
    fn walls_face_out_of_the_solid_and_into_the_hole() {
        let mesh = extrusion(&[square(0.0, 4.0), square(1.0, 3.0)], 0.5).expect("a ring extrudes");
        let wall_normals = |x: f32| -> Vec<f32> {
            mesh.indices
                .as_chunks::<3>()
                .0
                .iter()
                .filter(|tri| tri.iter().all(|&index| mesh.positions[index as usize].x == x))
                .flat_map(|tri| tri.iter().map(|&index| mesh.normals[index as usize].x).collect::<Vec<_>>())
                .collect()
        };
        assert!(wall_normals(0.0).iter().all(|&x| x < -0.5), "the outer wall faces out");
        assert!(wall_normals(1.0).iter().all(|&x| x > 0.5), "the hole's wall faces into the hole");
    }

    #[test]
    fn bad_input_is_named() {
        assert!(extrusion(&[square(0.0, 1.0)], 0.0).is_err());
        assert!(extrusion(&[], 1.0).is_err());
        assert!(extrusion(&[vec![Vec2::new(f32::NAN, 0.0), Vec2::X, Vec2::Y]], 1.0).is_err());
    }
}
