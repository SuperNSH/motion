use std::sync::Arc;

use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::error::{Error, Result};

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Camera {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_degrees: f32,
    pub near: f32,
    pub far: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::new(0.0, 0.0, 5.0),
            target: Vec3::ZERO,
            up: Vec3::Y,
            fov_y_degrees: 45.0,
            near: 0.1,
            far: 100.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Environment {
    #[default]
    Studio,
    Sunset,
    Night,
    None,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LightKind {
    Directional,
    Point,
    Spot { cone_degrees: f32 },
    Ambient,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Light {
    pub kind: LightKind,
    pub color: Vec3,
    pub intensity: f32,
    pub position: Vec3,
    pub target: Vec3,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            kind: LightKind::Directional,
            color: Vec3::ONE,
            intensity: 1.0,
            position: Vec3::new(3.0, 5.0, 4.0),
            target: Vec3::ZERO,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct Mesh {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub uvs: Vec<Vec2>,
    pub colors: Vec<Vec4>,
    pub indices: Vec<u32>,
}

impl Mesh {
    pub fn check(&self) -> Result<()> {
        let count = self.positions.len();
        if self.normals.len() != count {
            return Err(Error::new(format!("a mesh has {count} positions and {} normals", self.normals.len())));
        }
        if !self.uvs.is_empty() && self.uvs.len() != count {
            return Err(Error::new(format!("a mesh has {count} positions and {} uvs", self.uvs.len())));
        }
        if !self.colors.is_empty() && self.colors.len() != count {
            return Err(Error::new(format!("a mesh has {count} positions and {} colors", self.colors.len())));
        }
        if !self.indices.len().is_multiple_of(3) {
            return Err(Error::new("a mesh has an index count that is not a multiple of three"));
        }
        if let Some(index) = self.indices.iter().find(|index| **index as usize >= count) {
            return Err(Error::new(format!("a mesh index {index} is past its {count} vertices")));
        }
        Ok(())
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub texels: Vec<Vec4>,
    pub has_alpha: bool,
}

impl Texture {
    pub fn from_srgb_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Self> {
        let count = width as usize * height as usize;
        if width == 0 || height == 0 || rgba.len() != count * 4 {
            return Err(Error::new(format!("a texture of {width}x{height} needs {} bytes of RGBA", count * 4)));
        }
        let mut has_alpha = false;
        let texels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| {
                has_alpha |= texel[3] < 255;
                Vec4::new(
                    srgb_to_linear(f32::from(texel[0]) / 255.0),
                    srgb_to_linear(f32::from(texel[1]) / 255.0),
                    srgb_to_linear(f32::from(texel[2]) / 255.0),
                    f32::from(texel[3]) / 255.0,
                )
            })
            .collect();
        Ok(Self { width, height, texels, has_alpha })
    }
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Material {
    pub color: Vec4,
    pub metalness: f32,
    pub roughness: f32,
    pub emissive: Vec3,
    pub wireframe: bool,
    pub flat_shading: bool,
    pub double_sided: bool,
    pub texture: Option<Arc<Texture>>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: Vec4::ONE,
            metalness: 0.0,
            roughness: 0.5,
            emissive: Vec3::ZERO,
            wireframe: false,
            flat_shading: false,
            double_sided: false,
            texture: None,
        }
    }
}

impl Material {
    pub fn is_transparent(&self) -> bool {
        self.color.w < 1.0 || self.texture.as_ref().is_some_and(|texture| texture.has_alpha)
    }
}

pub fn check_transform(matrix: &Mat4) -> Result<()> {
    if !matrix.is_finite() {
        return Err(Error::new("an object has a non-finite transform"));
    }
    if (0..3).any(|column| matrix.col(column).truncate().length() < 1e-9) {
        return Err(Error::new("an object has a singular transform: its scale is zero on an axis"));
    }
    Ok(())
}

pub fn srgb_to_linear(value: f32) -> f32 {
    if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
}

pub fn linear_to_srgb(value: f32) -> f32 {
    if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * value.powf(1.0 / 2.4) - 0.055 }
}

pub fn srgb_color(red: f32, green: f32, blue: f32) -> Vec3 {
    Vec3::new(srgb_to_linear(red), srgb_to_linear(green), srgb_to_linear(blue))
}

#[derive(Clone, Debug)]
pub enum Object {
    Mesh { mesh: Arc<Mesh>, matrix: Mat4, material: Material },
    Line { points: Vec<Vec3>, width: f32, color: Vec4, matrix: Mat4 },
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Scene {
    pub camera: Camera,
    pub background: Option<Vec4>,
    pub environment: Environment,
    pub lights: Vec<Light>,
    pub shadows: bool,
    pub antialias: u32,
    pub objects: Vec<Object>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            background: None,
            environment: Environment::Studio,
            lights: Vec::new(),
            shadows: false,
            antialias: 2,
            objects: Vec::new(),
        }
    }
}
