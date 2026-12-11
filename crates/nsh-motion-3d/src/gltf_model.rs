use std::sync::Arc;

use glam::{Mat4, Vec3, Vec4};

use crate::error::{Error, Result};
use crate::json::ModelPart;
use crate::scene::{Material, Mesh};

pub fn load(bytes: &[u8]) -> Result<Vec<ModelPart>> {
    let (document, buffers, _) = gltf::import_slice(bytes)
        .map_err(|error| Error::new(format!("a model is not a readable glTF file: {error}")))?;
    let roots: Vec<gltf::Node> = match document.default_scene().or_else(|| document.scenes().next()) {
        Some(scene) => scene.nodes().collect(),
        None => document.nodes().collect(),
    };
    let mut parts = Vec::new();
    for node in roots {
        visit(&node, Mat4::IDENTITY, &buffers, &mut parts)?;
    }
    if parts.is_empty() {
        return Err(Error::new("a model has no triangle meshes"));
    }
    Ok(parts)
}

fn visit(node: &gltf::Node, parent: Mat4, buffers: &[gltf::buffer::Data], parts: &mut Vec<ModelPart>) -> Result<()> {
    let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                return Err(Error::new("a model uses a primitive that is not a triangle list"));
            }
            parts.push(ModelPart {
                mesh: Arc::new(primitive_mesh(&primitive, buffers)?),
                material: primitive_material(&primitive),
                matrix,
            });
        }
    }
    for child in node.children() {
        visit(&child, matrix, buffers, parts)?;
    }
    Ok(())
}

fn primitive_mesh(primitive: &gltf::Primitive, buffers: &[gltf::buffer::Data]) -> Result<Mesh> {
    let reader = primitive.reader(|buffer| buffers.get(buffer.index()).map(|data| &data.0[..]));
    let positions: Vec<Vec3> = reader
        .read_positions()
        .ok_or_else(|| Error::new("a model primitive has no positions"))?
        .map(Vec3::from_array)
        .collect();
    let indices: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..positions.len() as u32).collect(),
    };
    let uvs =
        reader.read_tex_coords(0).map(|uvs| uvs.into_f32().map(glam::Vec2::from_array).collect()).unwrap_or_default();
    let colors =
        reader.read_colors(0).map(|colors| colors.into_rgba_f32().map(Vec4::from_array).collect()).unwrap_or_default();
    let mesh = match reader.read_normals() {
        Some(normals) => Mesh { normals: normals.map(Vec3::from_array).collect(), positions, uvs, colors, indices },
        None => flat_shaded(&Mesh { positions, uvs, colors, indices, ..Mesh::default() })?,
    };
    mesh.check()?;
    Ok(mesh)
}

fn primitive_material(primitive: &gltf::Primitive) -> Material {
    let pbr = primitive.material().pbr_metallic_roughness();
    Material {
        color: Vec4::from_array(pbr.base_color_factor()),
        metalness: pbr.metallic_factor(),
        roughness: pbr.roughness_factor().max(0.04),
        emissive: Vec3::from_array(primitive.material().emissive_factor()),
        ..Material::default()
    }
}

fn flat_shaded(source: &Mesh) -> Result<Mesh> {
    if !source.indices.len().is_multiple_of(3) {
        return Err(Error::new("a model primitive has an index count that is not a multiple of three"));
    }
    let mut mesh = Mesh::default();
    for tri in source.indices.as_chunks::<3>().0 {
        let corners = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
        let [a, b, c] = corners.map(|corner| source.positions[corner]);
        let normal = (b - a).cross(c - a).normalize_or(Vec3::Y);
        for corner in corners {
            mesh.positions.push(source.positions[corner]);
            mesh.normals.push(normal);
            if !source.uvs.is_empty() {
                mesh.uvs.push(source.uvs[corner]);
            }
            if !source.colors.is_empty() {
                mesh.colors.push(source.colors[corner]);
            }
            mesh.indices.push(mesh.positions.len() as u32 - 1);
        }
    }
    Ok(mesh)
}
