use std::io::Cursor;
use std::sync::Arc;

use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::env_map::EnvMap;
use crate::error::{Error, Result};
use crate::lut::Lut3D;

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Camera {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_degrees: f32,
    pub ortho_height: Option<f32>,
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
            ortho_height: None,
            near: 0.1,
            far: 100.0,
        }
    }
}

impl Camera {
    pub fn projection(&self, aspect: f32) -> Mat4 {
        if let Some(height) = self.ortho_height {
            let half_h = height * 0.5;
            let half_w = half_h * aspect;
            Mat4::orthographic_rh(-half_w, half_w, -half_h, half_h, self.near, self.far)
        } else {
            Mat4::perspective_rh(self.fov_y_degrees.to_radians(), aspect, self.near, self.far)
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
    Hemisphere { ground_color: Vec3 },
    RectArea { width: f32, height: f32 },
}

pub(crate) fn rect_area_basis(light: &Light) -> Result<(Vec3, Vec3, Vec3, f32, f32)> {
    let LightKind::RectArea { width, height } = light.kind else {
        return Err(Error::new("Light: expected rectArea"));
    };
    if !(width.is_finite() && width > 0.0) {
        return Err(Error::new(format!("Light: rectArea width must be a finite number above 0, not {width}")));
    }
    if !(height.is_finite() && height > 0.0) {
        return Err(Error::new(format!("Light: rectArea height must be a finite number above 0, not {height}")));
    }
    if !(light.position.is_finite() && light.target.is_finite()) {
        return Err(Error::new("Light: rectArea position and target must be finite"));
    }
    let delta = light.target - light.position;
    let length_squared = delta.length_squared();
    if !length_squared.is_finite() || length_squared <= 1e-12 {
        return Err(Error::new("Light: rectArea position and target must not coincide"));
    }
    let forward = delta / length_squared.sqrt();
    let ref_up = if forward.cross(Vec3::Y).length_squared() > 1e-12 {
        Vec3::Y
    } else if forward.z.abs() < 0.9 {
        Vec3::Z
    } else {
        Vec3::X
    };
    let right = forward.cross(ref_up).normalize();
    let up = right.cross(forward).normalize();
    Ok((right, up, forward, width * 0.5, height * 0.5))
}

pub(crate) fn check_lights(lights: &[Light]) -> Result<()> {
    for light in lights {
        if !(light.shadow_radius.is_finite() && light.shadow_radius >= 0.0) {
            return Err(Error::new(format!(
                "Light: shadowRadius must be a finite number 0 or above, not {}",
                light.shadow_radius
            )));
        }
        if matches!(light.kind, LightKind::RectArea { .. }) {
            rect_area_basis(light)?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Light {
    pub kind: LightKind,
    pub color: Vec3,
    pub intensity: f32,
    pub position: Vec3,
    pub target: Vec3,
    pub shadow_map_size: Option<u32>,
    pub shadow_softness: f32,
    pub shadow_strength: f32,
    pub shadow_radius: f32,
    pub shadow_bounds: Option<f32>,
    pub cast_shadow: bool,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            kind: LightKind::Directional,
            color: Vec3::ONE,
            intensity: 1.0,
            position: Vec3::new(3.0, 5.0, 4.0),
            target: Vec3::ZERO,
            shadow_map_size: None,
            shadow_softness: 1.0,
            shadow_strength: 1.0,
            shadow_radius: 0.0,
            shadow_bounds: None,
            cast_shadow: true,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureWrap {
    #[default]
    Repeat,
    ClampToEdge,
    MirroredRepeat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TextureFilter {
    #[default]
    Linear,
    Nearest,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum AlphaMode {
    #[default]
    Auto,
    Opaque,
    Mask {
        cutoff: f32,
    },
    Blend,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Blending {
    #[default]
    Normal,
    Additive,
}

pub const DEFAULT_IOR: f32 = 1.5;
pub(crate) const MIN_IOR: f32 = 1.0;
pub(crate) const MAX_IOR: f32 = 2.5;
pub const MAX_SHADER_BYTES: usize = 32 * 1024;
pub const MAX_SHADER_UNIFORMS: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ShaderUniformKind {
    Float,
    Vec2,
    Vec3,
    Vec4,
}

#[derive(Clone, Debug)]
pub struct ShaderMaterial {
    pub wgsl: Arc<str>,
    pub time: f32,
    pub uniforms: [Vec4; MAX_SHADER_UNIFORMS],
    pub uniform_layout: Vec<(String, ShaderUniformKind)>,
    pub transparent: bool,
}

impl PartialEq for ShaderMaterial {
    fn eq(&self, other: &Self) -> bool {
        self.wgsl.as_ref() == other.wgsl.as_ref()
            && self.time.to_bits() == other.time.to_bits()
            && self.transparent == other.transparent
            && self.uniform_layout == other.uniform_layout
            && self
                .uniforms
                .iter()
                .zip(&other.uniforms)
                .all(|(a, b)| a.to_array().map(f32::to_bits) == b.to_array().map(f32::to_bits))
    }
}

impl ShaderMaterial {
    pub fn new(wgsl: impl Into<Arc<str>>) -> Self {
        Self {
            wgsl: wgsl.into(),
            time: 0.0,
            uniforms: [Vec4::ZERO; MAX_SHADER_UNIFORMS],
            uniform_layout: Vec::new(),
            transparent: false,
        }
    }

    pub fn check(&self) -> Result<()> {
        if self.wgsl.trim().is_empty() {
            return Err(Error::new("material shader wgsl must not be empty"));
        }
        if self.wgsl.len() > MAX_SHADER_BYTES {
            return Err(Error::new(format!(
                "material shader wgsl is {} bytes; limit is {MAX_SHADER_BYTES} bytes",
                self.wgsl.len()
            )));
        }
        if !self.time.is_finite() {
            return Err(Error::new(format!("material shader time must be a finite number, not {}", self.time)));
        }
        for (index, slot) in self.uniforms.iter().enumerate() {
            if !slot.is_finite() {
                return Err(Error::new(format!("material shader uniform[{index}] must be finite numbers")));
            }
        }
        if self.uniform_layout.len() > MAX_SHADER_UNIFORMS {
            return Err(Error::new(format!(
                "material shader accepts at most {MAX_SHADER_UNIFORMS} uniforms, not {}",
                self.uniform_layout.len()
            )));
        }
        for (index, (name, _)) in self.uniform_layout.iter().enumerate() {
            check_shader_uniform_name(name)?;
            if self.uniform_layout[..index].iter().any(|(prev, _)| prev == name) {
                return Err(Error::new(format!("material shader duplicate uniform \"{name}\"")));
            }
        }
        validate_wgsl_source(&self.wgsl)
    }
}

fn check_shader_uniform_name(name: &str) -> Result<()> {
    let bytes = name.as_bytes();
    let valid_start = |b: u8| b.is_ascii_alphabetic() || b == b'_';
    let valid_cont = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    if bytes.is_empty() || bytes.len() > 64 || !valid_start(bytes[0]) || !bytes[1..].iter().all(|&b| valid_cont(b)) {
        return Err(Error::new(format!("material shader uniform name \"{name}\" is not a valid WGSL identifier")));
    }
    if name.starts_with("nsh_") || name.starts_with("__") {
        return Err(Error::new(format!("material shader uniform name \"{name}\" uses a reserved prefix")));
    }
    const RESERVED: &[&str] = &[
        "alias",
        "array",
        "bool",
        "break",
        "case",
        "const",
        "const_assert",
        "continue",
        "continuing",
        "default",
        "diagnostic",
        "discard",
        "else",
        "enable",
        "f16",
        "f32",
        "false",
        "filter",
        "fn",
        "for",
        "from",
        "i32",
        "if",
        "let",
        "loop",
        "mat2x2",
        "mat2x2f",
        "mat2x3",
        "mat2x3f",
        "mat2x4",
        "mat2x4f",
        "mat3x2",
        "mat3x2f",
        "mat3x3",
        "mat3x3f",
        "mat3x4",
        "mat3x4f",
        "mat4x2",
        "mat4x2f",
        "mat4x3",
        "mat4x3f",
        "mat4x4",
        "mat4x4f",
        "meta",
        "override",
        "ptr",
        "ref",
        "requires",
        "return",
        "sampler",
        "self",
        "struct",
        "switch",
        "target",
        "true",
        "type",
        "u32",
        "var",
        "vec2",
        "vec2f",
        "vec2h",
        "vec2i",
        "vec2u",
        "vec3",
        "vec3f",
        "vec3h",
        "vec3i",
        "vec3u",
        "vec4",
        "vec4f",
        "vec4h",
        "vec4i",
        "vec4u",
        "while",
    ];
    if RESERVED.contains(&name) {
        return Err(Error::new(format!("material shader uniform name \"{name}\" is reserved in WGSL")));
    }
    Ok(())
}

fn strip_wgsl_comments(source: &str) -> Vec<u8> {
    let bytes = source.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    let mut block_depth = 0u32;
    while i < bytes.len() {
        if block_depth > 0 {
            if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                block_depth += 1;
                out.extend_from_slice(b"  ");
                i += 2;
            } else if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                block_depth -= 1;
                out.extend_from_slice(b"  ");
                i += 2;
            } else {
                out.push(if bytes[i] == b'\n' { b'\n' } else { b' ' });
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            while i < bytes.len() && bytes[i] != b'\n' {
                out.push(b' ');
                i += 1;
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            block_depth = 1;
            out.extend_from_slice(b"  ");
            i += 2;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    out
}

fn validate_wgsl_source(source: &str) -> Result<()> {
    let clean = strip_wgsl_comments(source);
    let mut i = 0;
    let mut prev_fn = false;
    let mut prev_dot = false;
    let mut has_entry = false;
    while i < clean.len() {
        let b = clean[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b'.' {
            prev_dot = true;
            prev_fn = false;
            i += 1;
            continue;
        }
        if b == b'@' {
            i += 1;
            while i < clean.len() && clean[i].is_ascii_whitespace() {
                i += 1;
            }
            let start = i;
            while i < clean.len() && (clean[i].is_ascii_alphanumeric() || clean[i] == b'_') {
                i += 1;
            }
            let attr = std::str::from_utf8(&clean[start..i]).unwrap_or("");
            if matches!(attr, "group" | "binding" | "vertex" | "fragment" | "compute" | "workgroup_size") {
                return Err(Error::new(format!("material shader must not declare @{attr}")));
            }
            prev_fn = false;
            prev_dot = false;
            continue;
        }
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < clean.len() && (clean[i].is_ascii_alphanumeric() || clean[i] == b'_') {
                i += 1;
            }
            let ident = std::str::from_utf8(&clean[start..i]).unwrap_or("");
            if !prev_dot && matches!(ident, "enable" | "diagnostic" | "requires") {
                return Err(Error::new(format!("material shader must not use directive \"{ident}\"")));
            }
            if prev_fn && ident == "shade_custom" {
                has_entry = true;
            }
            prev_fn = !prev_dot && ident == "fn";
            prev_dot = false;
            continue;
        }
        prev_fn = false;
        prev_dot = false;
        i += 1;
    }
    if !has_entry {
        return Err(Error::new("material shader must define fn shade_custom(input: CustomInput) -> vec4f"));
    }
    Ok(())
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Texture {
    pub width: u32,
    pub height: u32,
    pub texels: Vec<Vec4>,
    pub has_alpha: bool,
    pub wrap_u: TextureWrap,
    pub wrap_v: TextureWrap,
    pub filter: TextureFilter,
    pub repeat: Vec2,
    pub offset: Vec2,
    pub rotation: f32,
    pub linear: bool,
    pub(crate) raw_rgba8: Option<Vec<u8>>,
}

pub(crate) fn srgb_u8_to_linear_lut() -> &'static [f32; 256] {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| srgb_to_linear(i as f32 / 255.0)))
}

impl Texture {
    pub fn from_srgb_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Self> {
        let count = width as usize * height as usize;
        if width == 0 || height == 0 || rgba.len() != count * 4 {
            return Err(Error::new(format!("a texture of {width}x{height} needs {} bytes of RGBA", count * 4)));
        }
        let lut = srgb_u8_to_linear_lut();
        let mut has_alpha = false;
        let texels = rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| {
                has_alpha |= texel[3] < 255;
                Vec4::new(
                    lut[usize::from(texel[0])],
                    lut[usize::from(texel[1])],
                    lut[usize::from(texel[2])],
                    f32::from(texel[3]) / 255.0,
                )
            })
            .collect();
        Ok(Self {
            width,
            height,
            texels,
            has_alpha,
            wrap_u: TextureWrap::Repeat,
            wrap_v: TextureWrap::Repeat,
            filter: TextureFilter::Linear,
            repeat: Vec2::ONE,
            offset: Vec2::ZERO,
            rotation: 0.0,
            linear: false,
            raw_rgba8: Some(rgba.to_vec()),
        })
    }

    pub fn from_linear_rgba8(width: u32, height: u32, rgba: &[u8]) -> Result<Self> {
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
                    f32::from(texel[0]) / 255.0,
                    f32::from(texel[1]) / 255.0,
                    f32::from(texel[2]) / 255.0,
                    f32::from(texel[3]) / 255.0,
                )
            })
            .collect();
        Ok(Self {
            width,
            height,
            texels,
            has_alpha,
            wrap_u: TextureWrap::Repeat,
            wrap_v: TextureWrap::Repeat,
            filter: TextureFilter::Linear,
            repeat: Vec2::ONE,
            offset: Vec2::ZERO,
            rotation: 0.0,
            linear: true,
            raw_rgba8: Some(rgba.to_vec()),
        })
    }

    pub fn from_encoded(bytes: &[u8]) -> Result<Self> {
        let (width, height, rgba) = decode_encoded(bytes, "a texture")?;
        Self::from_srgb_rgba8(width, height, &rgba)
    }

    pub fn from_encoded_linear(bytes: &[u8]) -> Result<Self> {
        let (width, height, rgba) = decode_encoded(bytes, "a texture")?;
        Self::from_linear_rgba8(width, height, &rgba)
    }

    pub fn as_linear_data(&self) -> Self {
        if self.linear {
            return self.clone();
        }
        let mut out = if let Some(raw) = &self.raw_rgba8 {
            Self::from_linear_rgba8(self.width, self.height, raw).expect("raw_rgba8 matches dimensions")
        } else {
            let texels = self
                .texels
                .iter()
                .map(|t| {
                    Vec4::new(
                        linear_to_srgb(t.x.clamp(0.0, 1.0)),
                        linear_to_srgb(t.y.clamp(0.0, 1.0)),
                        linear_to_srgb(t.z.clamp(0.0, 1.0)),
                        t.w.clamp(0.0, 1.0),
                    )
                })
                .collect();
            Self {
                width: self.width,
                height: self.height,
                texels,
                has_alpha: self.has_alpha,
                wrap_u: self.wrap_u,
                wrap_v: self.wrap_v,
                filter: self.filter,
                repeat: self.repeat,
                offset: self.offset,
                rotation: self.rotation,
                linear: true,
                raw_rgba8: None,
            }
        };
        out.wrap_u = self.wrap_u;
        out.wrap_v = self.wrap_v;
        out.filter = self.filter;
        out.repeat = self.repeat;
        out.offset = self.offset;
        out.rotation = self.rotation;
        out
    }

    pub fn with_sampler(mut self, wrap_u: TextureWrap, wrap_v: TextureWrap, filter: TextureFilter) -> Self {
        self.wrap_u = wrap_u;
        self.wrap_v = wrap_v;
        self.filter = filter;
        self
    }

    pub fn with_repeat(mut self, repeat: Vec2) -> Self {
        self.repeat = repeat;
        if repeat != Vec2::ONE {
            self.wrap_u = TextureWrap::Repeat;
            self.wrap_v = TextureWrap::Repeat;
        }
        self
    }

    pub fn with_offset(mut self, offset: Vec2) -> Self {
        self.offset = offset;
        self
    }

    pub fn with_rotation(mut self, rotation: f32) -> Self {
        self.rotation = rotation;
        self
    }

    pub(crate) fn check(&self, what: &str) -> Result<()> {
        if !self.repeat.is_finite() {
            return Err(Error::new(format!("{what} repeat must be finite, got {:?}", self.repeat)));
        }
        if !self.offset.is_finite() {
            return Err(Error::new(format!("{what} offset must be finite, got {:?}", self.offset)));
        }
        if !self.rotation.is_finite() {
            return Err(Error::new(format!("{what} rotation must be finite, got {}", self.rotation)));
        }
        Ok(())
    }
}

pub(crate) fn decode_encoded(bytes: &[u8], what: &str) -> Result<(u32, u32, Vec<u8>)> {
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return decode_webp(bytes, what);
    }
    let decoded = image::load_from_memory(bytes)
        .map_err(|error| Error::new(format!("{what} is not a readable PNG, JPEG or WebP: {error}")))?;
    let rgba = decoded.to_rgba8();
    Ok((rgba.width(), rgba.height(), rgba.into_raw()))
}

fn decode_webp(bytes: &[u8], what: &str) -> Result<(u32, u32, Vec<u8>)> {
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes))
        .map_err(|error| Error::new(format!("{what} is not a readable WebP: {error}")))?;
    let (width, height) = decoder.dimensions();
    let size = decoder
        .output_buffer_size()
        .ok_or_else(|| Error::new(format!("{what} is a WebP that exceeds address space")))?;
    let mut buffer = vec![0u8; size];
    decoder
        .read_image(&mut buffer)
        .map_err(|error| Error::new(format!("{what} is a WebP that could not decode: {error}")))?;
    let rgba: Vec<u8> = if decoder.has_alpha() {
        buffer
    } else {
        buffer.as_chunks::<3>().0.iter().flat_map(|pixel| [pixel[0], pixel[1], pixel[2], 255]).collect()
    };
    Ok((width, height, rgba))
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Material {
    pub color: Vec4,
    pub metalness: f32,
    pub roughness: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub sheen: f32,
    pub sheen_color: Vec3,
    pub sheen_roughness: f32,
    pub toon_steps: u32,
    pub anisotropy: f32,
    pub anisotropy_rotation: f32,
    pub iridescence: f32,
    pub iridescence_ior: f32,
    pub iridescence_thickness: f32,
    pub emissive: Vec3,
    pub wireframe: bool,
    pub flat_shading: bool,
    pub double_sided: bool,
    pub unlit: bool,
    pub blending: Blending,
    pub alpha_mode: AlphaMode,
    pub texture: Option<Arc<Texture>>,
    pub emissive_map: Option<Arc<Texture>>,
    pub normal_map: Option<Arc<Texture>>,
    pub roughness_map: Option<Arc<Texture>>,
    pub metalness_from_roughness: bool,
    pub ao_map: Option<Arc<Texture>>,
    pub shadow_catcher: Option<f32>,
    pub cast_shadow: bool,
    pub receive_shadow: bool,
    pub clip_plane: Option<Vec4>,
    pub(crate) point_disc: bool,
    pub(crate) depth_test: bool,
    pub transmission: f32,
    pub ior: f32,
    pub thickness: f32,
    pub attenuation_color: Vec3,
    pub attenuation_distance: f32,
    pub shader: Option<ShaderMaterial>,
}

impl Default for Material {
    fn default() -> Self {
        Self {
            color: Vec4::ONE,
            metalness: 0.0,
            roughness: 0.5,
            clearcoat: 0.0,
            clearcoat_roughness: 0.08,
            sheen: 0.0,
            sheen_color: Vec3::ONE,
            sheen_roughness: 0.5,
            toon_steps: 0,
            anisotropy: 0.0,
            anisotropy_rotation: 0.0,
            iridescence: 0.0,
            iridescence_ior: 1.3,
            iridescence_thickness: 380.0,
            emissive: Vec3::ZERO,
            wireframe: false,
            flat_shading: false,
            double_sided: false,
            unlit: false,
            blending: Blending::Normal,
            alpha_mode: AlphaMode::Auto,
            texture: None,
            emissive_map: None,
            normal_map: None,
            roughness_map: None,
            metalness_from_roughness: false,
            ao_map: None,
            shadow_catcher: None,
            cast_shadow: true,
            receive_shadow: true,
            clip_plane: None,
            point_disc: false,
            depth_test: true,
            transmission: 0.0,
            ior: DEFAULT_IOR,
            thickness: 0.0,
            attenuation_color: Vec3::ONE,
            attenuation_distance: f32::INFINITY,
            shader: None,
        }
    }
}

impl Material {
    pub fn is_transparent(&self) -> bool {
        if self.shadow_catcher.is_some()
            || self.blending == Blending::Additive
            || self.point_disc
            || self.transmission > 0.0
            || self.shader.as_ref().is_some_and(|shader| shader.transparent)
        {
            return true;
        }
        match self.alpha_mode {
            AlphaMode::Opaque | AlphaMode::Mask { .. } => false,
            AlphaMode::Blend => true,
            AlphaMode::Auto => self.color.w < 1.0 || self.texture.as_ref().is_some_and(|texture| texture.has_alpha),
        }
    }

    pub fn has_extra_maps(&self) -> bool {
        self.emissive_map.is_some()
            || self.normal_map.is_some()
            || self.roughness_map.is_some()
            || self.ao_map.is_some()
    }

    pub fn check(&self) -> Result<()> {
        if !self.sheen.is_finite() || !(0.0..=1.0).contains(&self.sheen) {
            return Err(Error::new(format!("material sheen must be from 0 to 1, not {}", self.sheen)));
        }
        if !self.sheen_color.is_finite() || self.sheen_color.min_element() < 0.0 {
            return Err(Error::new("material sheenColor must be finite and non-negative"));
        }
        if !self.sheen_roughness.is_finite() || !(0.0..=1.0).contains(&self.sheen_roughness) {
            return Err(Error::new(format!(
                "material sheenRoughness must be from 0 to 1, not {}",
                self.sheen_roughness
            )));
        }
        if self.toon_steps == 1 || self.toon_steps > 16 {
            return Err(Error::new(format!("material toonSteps must be 0 or from 2 to 16, not {}", self.toon_steps)));
        }
        if !self.anisotropy.is_finite() || !(0.0..=1.0).contains(&self.anisotropy) {
            return Err(Error::new(format!("material anisotropy must be from 0 to 1, not {}", self.anisotropy)));
        }
        if !self.anisotropy_rotation.is_finite() {
            return Err(Error::new(format!(
                "material anisotropyRotation must be a finite number, not {}",
                self.anisotropy_rotation
            )));
        }
        if !self.iridescence.is_finite() || !(0.0..=1.0).contains(&self.iridescence) {
            return Err(Error::new(format!("material iridescence must be from 0 to 1, not {}", self.iridescence)));
        }
        if !self.iridescence_ior.is_finite() || !(1.0..=2.5).contains(&self.iridescence_ior) {
            return Err(Error::new(format!(
                "material iridescenceIor must be from 1 to 2.5, not {}",
                self.iridescence_ior
            )));
        }
        if !self.iridescence_thickness.is_finite() || !(0.0..=1200.0).contains(&self.iridescence_thickness) {
            return Err(Error::new(format!(
                "material iridescenceThickness must be from 0 to 1200, not {}",
                self.iridescence_thickness
            )));
        }
        for (slot, texture) in [
            ("material map", self.texture.as_deref()),
            ("material emissiveMap", self.emissive_map.as_deref()),
            ("material normalMap", self.normal_map.as_deref()),
            ("material roughnessMap", self.roughness_map.as_deref()),
            ("material aoMap", self.ao_map.as_deref()),
        ] {
            if let Some(tex) = texture {
                tex.check(slot)?;
            }
        }
        if self.transmission != 0.0 {
            let field = |name: &str, value: f32, range: &str, valid: bool| {
                valid
                    .then_some(())
                    .ok_or_else(|| Error::new(format!("a material's {name} must be {range}, not {value}")))
            };
            field("transmission", self.transmission, "from 0 to 1", (0.0..=1.0).contains(&self.transmission))?;
            field("ior", self.ior, "from 1 to 2.5", (MIN_IOR..=MAX_IOR).contains(&self.ior))?;
            field("thickness", self.thickness, "0 or more", self.thickness.is_finite() && self.thickness >= 0.0)?;
            field(
                "attenuationDistance",
                self.attenuation_distance,
                "above 0 or infinity",
                self.attenuation_distance == f32::INFINITY
                    || (self.attenuation_distance.is_finite() && self.attenuation_distance > 0.0),
            )?;
            if !self.attenuation_color.is_finite() {
                return Err(Error::new("a material's attenuationColor must be finite"));
            }
        }
        if let Some(shader) = &self.shader {
            shader.check()?;
        }
        Ok(())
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

pub(crate) fn check_points(
    positions: &[Vec3],
    colors: &[Vec4],
    sizes: &[f32],
    size: f32,
    color: Vec4,
    texture: Option<&Texture>,
    matrix: &Mat4,
) -> Result<()> {
    check_transform(matrix).map_err(|error| Error::new(format!("Points3D: {}", error.message())))?;
    if !(size.is_finite() && size > 0.0) {
        return Err(Error::new(format!("Points3D: size must be a finite number above 0, not {size}")));
    }
    if !color.is_finite() {
        return Err(Error::new("Points3D: color must be finite numbers"));
    }
    if positions.iter().any(|point| !point.is_finite()) {
        return Err(Error::new("Points3D: positions must be finite numbers"));
    }
    if !colors.is_empty() && colors.len() != positions.len() {
        return Err(Error::new(format!(
            "Points3D: colors length {} must match positions length {}",
            colors.len(),
            positions.len()
        )));
    }
    if colors.iter().any(|c| !c.is_finite()) {
        return Err(Error::new("Points3D: colors must be finite numbers"));
    }
    if !sizes.is_empty() && sizes.len() != positions.len() {
        return Err(Error::new(format!(
            "Points3D: sizes length {} must match positions length {}",
            sizes.len(),
            positions.len()
        )));
    }
    if sizes.iter().any(|s| !(s.is_finite() && *s >= 0.0)) {
        return Err(Error::new("Points3D: sizes must be finite numbers 0 or above"));
    }
    if let Some(tex) = texture {
        tex.check("Points3D map")?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn check_sprite(
    position: Vec3,
    size: Vec2,
    center: Vec2,
    rotation: f32,
    color: Vec4,
    texture: Option<&Texture>,
    matrix: &Mat4,
) -> Result<()> {
    check_transform(matrix).map_err(|error| Error::new(format!("Sprite3D: {}", error.message())))?;
    if !position.is_finite() {
        return Err(Error::new("Sprite3D: position must be finite numbers"));
    }
    if !(size.is_finite() && size.x > 0.0 && size.y > 0.0) {
        return Err(Error::new(format!("Sprite3D: size must be finite numbers above 0, not ({}, {})", size.x, size.y)));
    }
    if !center.is_finite() {
        return Err(Error::new("Sprite3D: center must be finite numbers"));
    }
    if !rotation.is_finite() {
        return Err(Error::new(format!("Sprite3D: rotation must be a finite number, not {rotation}")));
    }
    if !color.is_finite() {
        return Err(Error::new("Sprite3D: color must be finite numbers"));
    }
    if let Some(tex) = texture {
        tex.check("Sprite3D map")?;
    }
    Ok(())
}

pub(crate) fn check_reflector(
    width: f32,
    depth: f32,
    color: Vec3,
    reflectivity: f32,
    fresnel: f32,
    roughness: f32,
    matrix: &Mat4,
) -> Result<()> {
    check_transform(matrix).map_err(|error| Error::new(format!("Reflector3D: {}", error.message())))?;
    if !(width.is_finite() && width > 0.0) {
        return Err(Error::new(format!("Reflector3D: width must be a finite number above 0, not {width}")));
    }
    if !(depth.is_finite() && depth > 0.0) {
        return Err(Error::new(format!("Reflector3D: depth must be a finite number above 0, not {depth}")));
    }
    if !color.is_finite() || color.min_element() < 0.0 {
        return Err(Error::new("Reflector3D: color must be finite and non-negative"));
    }
    if !reflectivity.is_finite() || !(0.0..=1.0).contains(&reflectivity) {
        return Err(Error::new(format!("Reflector3D: reflectivity must be from 0 to 1, not {reflectivity}")));
    }
    if !fresnel.is_finite() || !(0.0..=1.0).contains(&fresnel) {
        return Err(Error::new(format!("Reflector3D: fresnel must be from 0 to 1, not {fresnel}")));
    }
    if !roughness.is_finite() || !(0.0..=1.0).contains(&roughness) {
        return Err(Error::new(format!("Reflector3D: roughness must be from 0 to 1, not {roughness}")));
    }
    Ok(())
}

pub fn check_clip_plane(plane: Vec4) -> Result<Vec4> {
    if !plane.is_finite() {
        return Err(Error::new("material clipPlane must be finite numbers"));
    }
    let length = plane.truncate().length();
    if length < 1e-6 {
        return Err(Error::new("material clipPlane normal length must be at least 1e-6"));
    }
    Ok(plane / length)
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

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Instance {
    pub matrix: Mat4,
    pub color: Vec4,
}

impl Default for Instance {
    fn default() -> Self {
        Self { matrix: Mat4::IDENTITY, color: Vec4::ONE }
    }
}

#[derive(Clone, Debug)]
pub enum Object {
    Mesh {
        mesh: Arc<Mesh>,
        matrix: Mat4,
        material: Material,
    },
    InstancedMesh {
        mesh: Arc<Mesh>,
        matrix: Mat4,
        material: Material,
        instances: Vec<Instance>,
    },
    Line {
        points: Vec<Vec3>,
        width: f32,
        color: Vec4,
        matrix: Mat4,
    },
    Points {
        positions: Vec<Vec3>,
        colors: Vec<Vec4>,
        sizes: Vec<f32>,
        size: f32,
        color: Vec4,
        size_attenuation: bool,
        blending: Blending,
        texture: Option<Arc<Texture>>,
        matrix: Mat4,
    },
    Sprite {
        position: Vec3,
        size: Vec2,
        center: Vec2,
        rotation: f32,
        color: Vec4,
        size_attenuation: bool,
        blending: Blending,
        depth_test: bool,
        texture: Option<Arc<Texture>>,
        matrix: Mat4,
    },
    Reflector {
        width: f32,
        depth: f32,
        matrix: Mat4,
        color: Vec3,
        reflectivity: f32,
        fresnel: f32,
        roughness: f32,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToneMapping {
    #[default]
    Aces,
    Neutral,
    Linear,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fog {
    Linear { near: f32, far: f32, color: Vec3 },
    Exp2 { density: f32, color: Vec3 },
    Height { density: f32, base_y: f32, falloff: f32, color: Vec3 },
}

impl Fog {
    pub fn amount(&self, distance: f32) -> f32 {
        match *self {
            Fog::Linear { near, far, .. } => ((distance - near) / (far - near).max(1e-6)).clamp(0.0, 1.0),
            Fog::Exp2 { density, .. } => {
                let depth = density * distance;
                1.0 - (-depth * depth).exp()
            }
            Fog::Height { density, .. } => {
                if density <= 0.0 || distance <= 0.0 {
                    0.0
                } else {
                    (1.0 - (-density * distance).exp()).clamp(0.0, 1.0)
                }
            }
        }
    }

    pub fn amount_at(&self, eye: Vec3, world: Vec3) -> f32 {
        match *self {
            Fog::Linear { .. } | Fog::Exp2 { .. } => self.amount(world.distance(eye)),
            Fog::Height { density, base_y, falloff, .. } => {
                let d = (world - eye).length();
                if density <= 0.0 || d <= 0.0 {
                    return 0.0;
                }
                let min_h = (falloff * (eye.y.min(world.y) - base_y)).clamp(-60.0, 60.0);
                let abs_k = falloff * (world.y - eye.y).abs();
                let factor = if abs_k < 1e-4 { 1.0 - 0.5 * abs_k } else { (1.0 - (-abs_k.min(60.0)).exp()) / abs_k };
                let optical = (density * d * (-min_h).exp() * factor).max(0.0);
                (1.0 - (-optical).exp()).clamp(0.0, 1.0)
            }
        }
    }

    pub fn color(&self) -> Vec3 {
        match *self {
            Fog::Linear { color, .. } | Fog::Exp2 { color, .. } | Fog::Height { color, .. } => color,
        }
    }

    pub(crate) fn is_active(&self) -> bool {
        !matches!(*self, Fog::Height { density, .. } if density == 0.0)
    }

    pub(crate) fn check(&self) -> Result<()> {
        match *self {
            Fog::Linear { near, far, color } => {
                if !(near.is_finite() && near >= 0.0) {
                    return Err(Error::new(format!("Scene3D: fog near must be finite and 0 or more, not {near}")));
                }
                if !(far.is_finite() && far > near) {
                    return Err(Error::new(format!("Scene3D: fog far {far} must be past its near {near}")));
                }
                if !color.is_finite() {
                    return Err(Error::new("Scene3D: fog color must be finite"));
                }
            }
            Fog::Exp2 { density, color } => {
                if !(density.is_finite() && density > 0.0) {
                    return Err(Error::new(format!("Scene3D: fog density must be finite and above 0, not {density}")));
                }
                if !color.is_finite() {
                    return Err(Error::new("Scene3D: fog color must be finite"));
                }
            }
            Fog::Height { density, base_y, falloff, color } => {
                if !(density.is_finite() && density >= 0.0) {
                    return Err(Error::new(format!(
                        "Scene3D: fog density must be finite and 0 or more, not {density}"
                    )));
                }
                if !base_y.is_finite() {
                    return Err(Error::new(format!("Scene3D: fog baseY must be finite, not {base_y}")));
                }
                if !(falloff.is_finite() && falloff > 0.0) {
                    return Err(Error::new(format!("Scene3D: fog falloff must be finite and above 0, not {falloff}")));
                }
                if !color.is_finite() {
                    return Err(Error::new("Scene3D: fog color must be finite"));
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Bloom {
    pub threshold: f32,
    pub intensity: f32,
    pub radius: f32,
}

impl Default for Bloom {
    fn default() -> Self {
        Self { threshold: 1.0, intensity: 0.6, radius: 0.02 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Ssao {
    pub radius: f32,
    pub intensity: f32,
    pub bias: f32,
}

impl Default for Ssao {
    fn default() -> Self {
        Self { radius: 0.5, intensity: 1.0, bias: 0.025 }
    }
}

impl Ssao {
    pub(crate) fn check(&self) -> Result<()> {
        if !(self.radius.is_finite() && self.radius > 0.0) {
            return Err(Error::new(format!("Scene3D: ssao radius must be above 0, not {}", self.radius)));
        }
        if !(self.intensity.is_finite() && self.intensity >= 0.0) {
            return Err(Error::new(format!("Scene3D: ssao intensity must be 0 or more, not {}", self.intensity)));
        }
        if !(self.bias.is_finite() && self.bias >= 0.0) {
            return Err(Error::new(format!("Scene3D: ssao bias must be 0 or more, not {}", self.bias)));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct Dof {
    pub focus_distance: f32,
    pub aperture: f32,
    pub max_blur: f32,
}

impl Default for Dof {
    fn default() -> Self {
        Self { focus_distance: 5.0, aperture: 0.05, max_blur: 0.02 }
    }
}

impl Dof {
    pub(crate) fn check(&self) -> Result<()> {
        if !(self.focus_distance.is_finite() && self.focus_distance > 0.0) {
            return Err(Error::new(format!(
                "Scene3D: dof focusDistance must be finite and above 0, not {}",
                self.focus_distance
            )));
        }
        if !(self.aperture.is_finite() && self.aperture >= 0.0) {
            return Err(Error::new(format!(
                "Scene3D: dof aperture must be finite and 0 or more, not {}",
                self.aperture
            )));
        }
        if !(self.max_blur.is_finite() && (0.0..=0.1).contains(&self.max_blur)) {
            return Err(Error::new(format!(
                "Scene3D: dof maxBlur must be finite and from 0 to 0.1, not {}",
                self.max_blur
            )));
        }
        Ok(())
    }

    pub(crate) fn is_active(&self) -> bool {
        self.aperture > 0.0 && self.max_blur > 0.0
    }
}

#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct PostFx {
    pub vignette: f32,
    pub chromatic_aberration: f32,
    pub saturation: f32,
    pub contrast: f32,
    pub grain: f32,
    pub grain_seed: u32,
    pub lut: Option<Arc<Lut3D>>,
    pub lut_intensity: f32,
}

impl Default for PostFx {
    fn default() -> Self {
        Self {
            vignette: 0.0,
            chromatic_aberration: 0.0,
            saturation: 1.0,
            contrast: 1.0,
            grain: 0.0,
            grain_seed: 0,
            lut: None,
            lut_intensity: 1.0,
        }
    }
}

impl PostFx {
    pub(crate) fn check(&self) -> Result<()> {
        if !(self.vignette.is_finite() && (0.0..=1.0).contains(&self.vignette)) {
            return Err(Error::new(format!(
                "Scene3D: post vignette must be finite and from 0 to 1, not {}",
                self.vignette
            )));
        }
        if !(self.chromatic_aberration.is_finite() && (0.0..=0.05).contains(&self.chromatic_aberration)) {
            return Err(Error::new(format!(
                "Scene3D: post chromaticAberration must be finite and from 0 to 0.05, not {}",
                self.chromatic_aberration
            )));
        }
        if !(self.saturation.is_finite() && (0.0..=3.0).contains(&self.saturation)) {
            return Err(Error::new(format!(
                "Scene3D: post saturation must be finite and from 0 to 3, not {}",
                self.saturation
            )));
        }
        if !(self.contrast.is_finite() && (0.0..=3.0).contains(&self.contrast)) {
            return Err(Error::new(format!(
                "Scene3D: post contrast must be finite and from 0 to 3, not {}",
                self.contrast
            )));
        }
        if !(self.grain.is_finite() && (0.0..=0.5).contains(&self.grain)) {
            return Err(Error::new(format!(
                "Scene3D: post grain must be finite and from 0 to 0.5, not {}",
                self.grain
            )));
        }
        if !(self.lut_intensity.is_finite() && (0.0..=1.0).contains(&self.lut_intensity)) {
            return Err(Error::new(format!(
                "Scene3D: post lutIntensity must be finite and from 0 to 1, not {}",
                self.lut_intensity
            )));
        }
        if let Some(lut) = &self.lut {
            lut.check()?;
        }
        Ok(())
    }

    pub(crate) fn is_active(&self) -> bool {
        self.vignette > 0.0
            || self.chromatic_aberration > 0.0
            || self.saturation != 1.0
            || self.contrast != 1.0
            || self.grain > 0.0
            || (self.lut.is_some() && self.lut_intensity > 0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub struct MotionBlur {
    pub samples: u32,
    pub shutter_angle: f32,
}

impl Default for MotionBlur {
    fn default() -> Self {
        Self { samples: 4, shutter_angle: 180.0 }
    }
}

impl MotionBlur {
    pub const MAX_SAMPLES: u32 = 16;

    pub fn new(samples: u32, shutter_angle: f32) -> Result<Self> {
        let blur = Self { samples, shutter_angle };
        blur.check()?;
        Ok(blur)
    }

    pub(crate) fn check(&self) -> Result<()> {
        if !(1..=Self::MAX_SAMPLES).contains(&self.samples) {
            return Err(Error::new(format!(
                "Scene3D: motionBlur samples must be a whole number from 1 to {}, not {}",
                Self::MAX_SAMPLES,
                self.samples
            )));
        }
        if !(self.shutter_angle.is_finite() && (0.0..=360.0).contains(&self.shutter_angle)) {
            return Err(Error::new(format!(
                "Scene3D: motionBlur shutterAngle must be finite and from 0 to 360, not {}",
                self.shutter_angle
            )));
        }
        Ok(())
    }

    pub fn is_active(&self) -> bool {
        self.samples > 1 && self.shutter_angle > 0.0
    }
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Scene {
    pub camera: Camera,
    pub background: Option<Vec4>,
    pub environment: Environment,
    pub env_map: Option<Arc<EnvMap>>,
    pub background_environment: bool,
    pub env_intensity: f32,
    pub env_rotation: f32,
    pub background_rotation: Option<f32>,
    pub background_blurriness: f32,
    pub lights: Vec<Light>,
    pub shadows: bool,
    pub antialias: u32,
    pub objects: Vec<Object>,
    pub tone_mapping: ToneMapping,
    pub exposure: f32,
    pub fog: Option<Fog>,
    pub bloom: Option<Bloom>,
    pub ssao: Option<Ssao>,
    pub dof: Option<Dof>,
    pub post: Option<PostFx>,
    pub motion_blur: Option<MotionBlur>,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            camera: Camera::default(),
            background: None,
            environment: Environment::Studio,
            env_map: None,
            background_environment: false,
            env_intensity: 1.0,
            env_rotation: 0.0,
            background_rotation: None,
            background_blurriness: 0.0,
            lights: Vec::new(),
            shadows: false,
            antialias: 2,
            objects: Vec::new(),
            tone_mapping: ToneMapping::Aces,
            exposure: 1.0,
            fog: None,
            bloom: None,
            ssao: None,
            dof: None,
            post: None,
            motion_blur: None,
        }
    }
}

impl Scene {
    pub(crate) fn check_sky(&self) -> Result<()> {
        if let Some(angle) = self.background_rotation
            && !angle.is_finite()
        {
            return Err(Error::new(format!("Scene3D: backgroundRotation must be a finite number, not {angle}")));
        }
        if !(0.0..=1.0).contains(&self.background_blurriness) {
            return Err(Error::new(format!(
                "Scene3D: backgroundBlurriness must be from 0 to 1, not {}",
                self.background_blurriness
            )));
        }
        Ok(())
    }

    pub(crate) fn sky_rotation(&self) -> f32 {
        self.background_rotation.unwrap_or(self.env_rotation)
    }

    pub(crate) fn sky_level(&self) -> f32 {
        self.background_blurriness * self.env_map.as_deref().map_or(0.0, EnvMap::max_level)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn from_encoded_decodes_png_jpeg_and_webp() -> Result<()> {
        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, 2, 1);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()
                .expect("header")
                .write_image_data(&[255, 0, 0, 255, 0, 255, 0, 128])
                .expect("png data");
        }
        let png_tex = Texture::from_encoded(&png_bytes)?;
        assert_eq!((png_tex.width, png_tex.height), (2, 1));
        assert!(png_tex.has_alpha);
        assert!((png_tex.texels[0].x - 1.0).abs() < 1e-4);
        assert!((png_tex.texels[1].y - 1.0).abs() < 1e-4);

        let rgb = image::RgbImage::from_raw(2, 1, vec![255, 0, 0, 0, 0, 255]).expect("rgb image");
        let mut jpeg_bytes = Vec::new();
        image::DynamicImage::ImageRgb8(rgb)
            .write_to(&mut Cursor::new(&mut jpeg_bytes), image::ImageFormat::Jpeg)
            .expect("jpeg encode");
        let jpeg_tex = Texture::from_encoded(&jpeg_bytes)?;
        assert_eq!((jpeg_tex.width, jpeg_tex.height), (2, 1));
        assert!(!jpeg_tex.has_alpha);
        assert!(jpeg_tex.texels[0].x > 0.7);
        assert!(jpeg_tex.texels[1].z > 0.7);

        let mut webp_rgba = Vec::new();
        image_webp::WebPEncoder::new(&mut webp_rgba)
            .encode(&[0, 255, 0, 255, 0, 0, 255, 128], 2, 1, image_webp::ColorType::Rgba8)
            .expect("webp rgba encode");
        let webp_tex = Texture::from_encoded(&webp_rgba)?;
        assert_eq!((webp_tex.width, webp_tex.height), (2, 1));
        assert!(webp_tex.has_alpha);
        assert!(webp_tex.texels[0].y > 0.9);
        assert!(webp_tex.texels[1].w < 0.6);

        let mut webp_rgb = Vec::new();
        image_webp::WebPEncoder::new(&mut webp_rgb)
            .encode(&[255, 255, 0, 0, 255, 255], 2, 1, image_webp::ColorType::Rgb8)
            .expect("webp rgb encode");
        let webp_rgb_tex = Texture::from_encoded(&webp_rgb)?;
        assert!(!webp_rgb_tex.has_alpha);
        assert!(webp_rgb_tex.texels[0].x > 0.9 && webp_rgb_tex.texels[0].y > 0.9);

        assert!(Texture::from_encoded(b"not an image").is_err());
        Ok(())
    }

    #[test]
    fn srgb_rgba8_lut_matches_exact_srgb_to_linear_and_roundtrips() {
        let mut rgba = Vec::with_capacity(256 * 4);
        for v in 0..=255u8 {
            rgba.extend_from_slice(&[v, 255 - v, v, v]);
        }
        let tex = Texture::from_srgb_rgba8(256, 1, &rgba).expect("texture");
        for v in 0..=255u8 {
            let expected = srgb_to_linear(f32::from(v) / 255.0);
            assert_eq!(tex.texels[usize::from(v)].x.to_bits(), expected.to_bits());
            let back = (linear_to_srgb(expected.clamp(0.0, 1.0)) * 255.0).round() as u8;
            assert_eq!(back, v);
        }
    }
}
