use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use base64::Engine as _;
use glam::{Mat4, Vec2, Vec3, Vec4};

use crate::error::{Error, Result};
use crate::json::ModelPart;
use crate::scene::{AlphaMode, Material, Mesh, Texture, TextureFilter, TextureWrap};

pub fn load(bytes: &[u8]) -> Result<Vec<ModelPart>> {
    load_with_base(bytes, None)
}

pub fn load_from_path(path: &Path) -> Result<Vec<ModelPart>> {
    let bytes =
        std::fs::read(path).map_err(|error| Error::new(format!("reading model {}: {error}", path.display())))?;
    load_with_base(&bytes, path.parent())
}

pub fn load_with_base(bytes: &[u8], base: Option<&Path>) -> Result<Vec<ModelPart>> {
    let gltf = gltf::Gltf::from_slice(bytes)
        .map_err(|error| Error::new(format!("a model is not a readable glTF file: {error}")))?;
    let buffers = gltf::import_buffers(&gltf.document, base, gltf.blob)
        .map_err(|error| Error::new(format!("a model buffer could not be read: {error}")))?;
    let roots: Vec<gltf::Node> = match gltf.document.default_scene().or_else(|| gltf.document.scenes().next()) {
        Some(scene) => scene.nodes().collect(),
        None => gltf.document.nodes().collect(),
    };
    let mut cache = TextureCache { buffers: &buffers, base, decoded: HashMap::new(), sampled: HashMap::new() };
    let mut parts = Vec::new();
    for node in roots {
        visit(&node, Mat4::IDENTITY, &buffers, &mut cache, &mut parts)?;
    }
    if parts.is_empty() {
        return Err(Error::new("a model has no triangle meshes"));
    }
    Ok(parts)
}

type SamplerKey = (usize, bool, u8, u8, u8);

struct TextureCache<'a> {
    buffers: &'a [gltf::buffer::Data],
    base: Option<&'a Path>,
    decoded: HashMap<(usize, bool), Texture>,
    sampled: HashMap<SamplerKey, Arc<Texture>>,
}

impl TextureCache<'_> {
    fn load_texture(&mut self, texture: gltf::Texture<'_>, linear: bool) -> Result<Arc<Texture>> {
        let image = texture.source();
        let sampler = texture.sampler();
        let wrap_u = map_wrap(sampler.wrap_s());
        let wrap_v = map_wrap(sampler.wrap_t());
        let filter = match sampler.mag_filter() {
            Some(gltf::texture::MagFilter::Nearest) => TextureFilter::Nearest,
            _ => TextureFilter::Linear,
        };
        let key: SamplerKey = (image.index(), linear, wrap_u as u8, wrap_v as u8, filter as u8);
        if let Some(hit) = self.sampled.get(&key) {
            return Ok(hit.clone());
        }
        let decode_key = (image.index(), linear);
        let base_texture = if let Some(decoded) = self.decoded.get(&decode_key) {
            decoded.clone()
        } else {
            let bytes = read_image_bytes(&image, self.buffers, self.base)?;
            let decoded = if linear { Texture::from_encoded_linear(&bytes)? } else { Texture::from_encoded(&bytes)? };
            self.decoded.insert(decode_key, decoded.clone());
            decoded
        };
        let entry = Arc::new(base_texture.with_sampler(wrap_u, wrap_v, filter));
        self.sampled.insert(key, entry.clone());
        Ok(entry)
    }
}

fn map_wrap(mode: gltf::texture::WrappingMode) -> TextureWrap {
    match mode {
        gltf::texture::WrappingMode::ClampToEdge => TextureWrap::ClampToEdge,
        gltf::texture::WrappingMode::MirroredRepeat => TextureWrap::MirroredRepeat,
        gltf::texture::WrappingMode::Repeat => TextureWrap::Repeat,
    }
}

fn read_image_bytes(image: &gltf::Image<'_>, buffers: &[gltf::buffer::Data], base: Option<&Path>) -> Result<Vec<u8>> {
    match image.source() {
        gltf::image::Source::View { view, .. } => {
            let buffer = buffers
                .get(view.buffer().index())
                .ok_or_else(|| Error::new(format!("a model image buffer {} is missing", view.buffer().index())))?;
            let start = view.offset();
            let end =
                start.checked_add(view.length()).ok_or_else(|| Error::new("a model image buffer view overflows"))?;
            buffer
                .0
                .get(start..end)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| Error::new("a model image buffer view extends past its buffer"))
        }
        gltf::image::Source::Uri { uri, .. } => {
            if uri.starts_with("data:") {
                return decode_data_uri(uri);
            }
            let dir = base.ok_or_else(|| {
                Error::new(format!("a model references external texture \"{uri}\" without a base directory"))
            })?;
            let resolved = resolve_uri_path(dir, uri)?;
            std::fs::read(&resolved)
                .map_err(|error| Error::new(format!("reading model texture {}: {error}", resolved.display())))
        }
    }
}

fn resolve_uri_path(base: &Path, uri: &str) -> Result<std::path::PathBuf> {
    if let Some(rest) = uri.strip_prefix("file://") {
        let decoded = percent_decode(rest.as_bytes())?;
        let text = String::from_utf8(decoded)
            .map_err(|_| Error::new(format!("a model texture URI \"{uri}\" is not valid UTF-8")))?;
        return Ok(std::path::PathBuf::from(text));
    }
    if uri.contains(':') {
        return Err(Error::new(format!("a model texture URI \"{uri}\" uses an unsupported scheme")));
    }
    let decoded = percent_decode(uri.as_bytes())?;
    let relative = String::from_utf8(decoded)
        .map_err(|_| Error::new(format!("a model texture URI \"{uri}\" is not valid UTF-8")))?;
    Ok(base.join(relative))
}

pub(crate) fn decode_data_uri(uri: &str) -> Result<Vec<u8>> {
    let rest = uri.strip_prefix("data:").ok_or_else(|| Error::new("expected a data: URI"))?;
    let (meta, payload) = rest.split_once(',').ok_or_else(|| Error::new("a data: URI has no comma"))?;
    if meta.split(';').any(|part| part.eq_ignore_ascii_case("base64")) {
        let compact: String = payload.chars().filter(|c| !c.is_ascii_whitespace()).collect();
        base64::engine::general_purpose::STANDARD
            .decode(compact.as_bytes())
            .map_err(|error| Error::new(format!("a data: URI has invalid base64: {error}")))
    } else {
        percent_decode(payload.as_bytes())
    }
}

fn percent_decode(input: &[u8]) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(input.len());
    let mut index = 0;
    while index < input.len() {
        if input[index] == b'%' {
            let hi = input.get(index + 1).and_then(|&b| hex_nibble(b));
            let lo = input.get(index + 2).and_then(|&b| hex_nibble(b));
            let (Some(hi), Some(lo)) = (hi, lo) else {
                return Err(Error::new("a URI has an incomplete percent escape"));
            };
            out.push((hi << 4) | lo);
            index += 3;
        } else {
            out.push(input[index]);
            index += 1;
        }
    }
    Ok(out)
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn visit(
    node: &gltf::Node,
    parent: Mat4,
    buffers: &[gltf::buffer::Data],
    cache: &mut TextureCache<'_>,
    parts: &mut Vec<ModelPart>,
) -> Result<()> {
    let matrix = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
    if let Some(mesh) = node.mesh() {
        for primitive in mesh.primitives() {
            if primitive.mode() != gltf::mesh::Mode::Triangles {
                return Err(Error::new("a model uses a primitive that is not a triangle list"));
            }
            let (material, tex_coord) = primitive_material(&primitive, cache)?;
            parts.push(ModelPart { mesh: Arc::new(primitive_mesh(&primitive, buffers, tex_coord)?), material, matrix });
        }
    }
    for child in node.children() {
        visit(&child, matrix, buffers, cache, parts)?;
    }
    Ok(())
}

fn primitive_mesh(primitive: &gltf::Primitive, buffers: &[gltf::buffer::Data], tex_coord: u32) -> Result<Mesh> {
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
    let uvs: Vec<Vec2> = reader
        .read_tex_coords(tex_coord)
        .or_else(|| if tex_coord != 0 { reader.read_tex_coords(0) } else { None })
        .map(|coords| coords.into_f32().map(Vec2::from_array).collect())
        .unwrap_or_default();
    let colors =
        reader.read_colors(0).map(|colors| colors.into_rgba_f32().map(Vec4::from_array).collect()).unwrap_or_default();
    let mesh = match reader.read_normals() {
        Some(normals) => Mesh { normals: normals.map(Vec3::from_array).collect(), positions, uvs, colors, indices },
        None => flat_shaded(&Mesh { positions, uvs, colors, indices, ..Mesh::default() })?,
    };
    mesh.check()?;
    Ok(mesh)
}

fn primitive_material(primitive: &gltf::Primitive, cache: &mut TextureCache<'_>) -> Result<(Material, u32)> {
    let gltf_mat = primitive.material();
    let pbr = gltf_mat.pbr_metallic_roughness();
    let (texture, tex_coord) = match pbr.base_color_texture() {
        Some(info) => (Some(cache.load_texture(info.texture(), false)?), info.tex_coord()),
        None => (None, 0),
    };
    let roughness_map = match pbr.metallic_roughness_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), true)?),
        None => None,
    };
    let normal_map = match gltf_mat.normal_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), true)?),
        None => None,
    };
    let emissive_map = match gltf_mat.emissive_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), false)?),
        None => None,
    };
    let ao_map = match gltf_mat.occlusion_texture() {
        Some(info) => Some(cache.load_texture(info.texture(), true)?),
        None => None,
    };
    let extensions = gltf_mat.extensions();
    let transmission =
        extension_factor(extension(extensions, "KHR_materials_transmission"), "transmissionFactor").unwrap_or(0.0);
    let clearcoat = extension(extensions, "KHR_materials_clearcoat");
    let clearcoat_roughness = clearcoat.map_or(Material::default().clearcoat_roughness, |_| {
        extension_factor(clearcoat, "clearcoatRoughnessFactor").unwrap_or(0.0)
    });
    let emissive_strength =
        extension_factor(extension(extensions, "KHR_materials_emissive_strength"), "emissiveStrength")
            .unwrap_or(1.0)
            .max(0.0);
    let unlit = extension(extensions, "KHR_materials_unlit").is_some();
    let alpha_mode = match gltf_mat.alpha_mode() {
        gltf::material::AlphaMode::Opaque => AlphaMode::Opaque,
        gltf::material::AlphaMode::Mask => AlphaMode::Mask { cutoff: gltf_mat.alpha_cutoff().unwrap_or(0.5) },
        gltf::material::AlphaMode::Blend => AlphaMode::Blend,
    };
    // why: no refraction in the rasterizers, so transmitted light becomes backdrop showing through
    let alpha_mode = if transmission > 0.0 { AlphaMode::Blend } else { alpha_mode };
    let metalness_from_roughness = roughness_map.is_some();
    let material = Material {
        color: Vec4::from_array(pbr.base_color_factor()) * (1.0 - transmission),
        metalness: pbr.metallic_factor(),
        roughness: pbr.roughness_factor().max(0.04),
        clearcoat: extension_factor(clearcoat, "clearcoatFactor").unwrap_or(0.0),
        clearcoat_roughness,
        emissive: Vec3::from_array(gltf_mat.emissive_factor()) * emissive_strength,
        double_sided: gltf_mat.double_sided(),
        unlit,
        alpha_mode,
        texture,
        emissive_map,
        normal_map,
        roughness_map,
        metalness_from_roughness,
        ao_map,
        ..Material::default()
    };
    Ok((material, tex_coord))
}

fn extension<'a>(
    extensions: Option<&'a serde_json::Map<String, serde_json::Value>>,
    name: &str,
) -> Option<&'a serde_json::Value> {
    extensions?.get(name)
}

fn extension_factor(extension: Option<&serde_json::Value>, key: &str) -> Option<f32> {
    extension?.get(key)?.as_f64().map(|value| value as f32)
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

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::path::PathBuf;

    use super::*;
    use crate::render;
    use crate::scene::{Camera, Environment, Light, LightKind, Object, Scene};

    fn png_bytes(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().expect("header").write_image_data(rgba).expect("png");
        out
    }

    fn jpeg_bytes(width: u32, height: u32, rgb: Vec<u8>) -> Vec<u8> {
        let mut out = Vec::new();
        let buffer = image::RgbImage::from_raw(width, height, rgb).expect("rgb");
        image::DynamicImage::ImageRgb8(buffer)
            .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Jpeg)
            .expect("jpeg");
        out
    }

    fn quad_bin() -> (Vec<u8>, usize, usize, usize) {
        let positions: [[f32; 3]; 4] = [[-1.0, 1.0, 0.0], [1.0, 1.0, 0.0], [1.0, -1.0, 0.0], [-1.0, -1.0, 0.0]];
        let uvs: [[f32; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        let indices: [u16; 6] = [0, 2, 1, 0, 3, 2];
        let mut bytes = Vec::new();
        for p in positions {
            for c in p {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let uv_offset = bytes.len();
        for uv in uvs {
            for c in uv {
                bytes.extend_from_slice(&c.to_le_bytes());
            }
        }
        let idx_offset = bytes.len();
        for i in indices {
            bytes.extend_from_slice(&i.to_le_bytes());
        }
        while !bytes.len().is_multiple_of(4) {
            bytes.push(0);
        }
        (bytes, uv_offset, idx_offset, positions.len() * 12)
    }

    const TEXTURED_MATERIAL: &str = r#"{"doubleSided": true, "pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "metallicFactor": 0, "roughnessFactor": 1}}"#;

    fn build_gltf_json(
        buf_len: usize,
        buf_uri: Option<&str>,
        uv_offset: usize,
        idx_offset: usize,
        pos_len: usize,
        img_json: &str,
        extra_views: &str,
        material_json: &str,
    ) -> String {
        let buffer_obj = match buf_uri {
            Some(uri) => format!(r#"{{"byteLength":{buf_len},"uri":"{uri}"}}"#),
            None => format!(r#"{{"byteLength":{buf_len}}}"#),
        };
        let media = if img_json.is_empty() {
            String::new()
        } else {
            format!(
                r#"  "textures": [{{"source": 0, "sampler": 0}}],
  "samplers": [{{"wrapS": 33071, "wrapT": 33071, "magFilter": 9728}}],
  "images": [{img_json}],
  "#
            )
        };
        format!(
            r#"{{
  "asset": {{"version": "2.0"}},
  "scene": 0,
  "scenes": [{{"nodes": [0]}}],
  "nodes": [{{"mesh": 0}}],
  "meshes": [{{
    "primitives": [{{
      "attributes": {{"POSITION": 0, "TEXCOORD_0": 1}},
      "indices": 2,
      "material": 0,
      "mode": 4
    }}]
  }}],
  "materials": [{material_json}],
{media}  "accessors": [
    {{"bufferView": 0, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-1,-1,0], "max": [1,1,0]}},
    {{"bufferView": 1, "componentType": 5126, "count": 4, "type": "VEC2"}},
    {{"bufferView": 2, "componentType": 5123, "count": 6, "type": "SCALAR"}}
  ],
  "bufferViews": [
    {{"buffer": 0, "byteOffset": 0, "byteLength": {pos_len}}},
    {{"buffer": 0, "byteOffset": {uv_offset}, "byteLength": 32}},
    {{"buffer": 0, "byteOffset": {idx_offset}, "byteLength": 12}}{extra_views}
  ],
  "buffers": [{buffer_obj}]
}}"#
        )
    }

    fn build_glb(json_text: &str, bin: &[u8]) -> Vec<u8> {
        let mut json_chunk = json_text.as_bytes().to_vec();
        while !json_chunk.len().is_multiple_of(4) {
            json_chunk.push(b' ');
        }
        let mut bin_chunk = bin.to_vec();
        while !bin_chunk.len().is_multiple_of(4) {
            bin_chunk.push(0);
        }
        let total_len = 12 + 8 + json_chunk.len() + 8 + bin_chunk.len();
        let mut out = Vec::with_capacity(total_len);
        out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&(total_len as u32).to_le_bytes());
        out.extend_from_slice(&(json_chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&json_chunk);
        out.extend_from_slice(&(bin_chunk.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin_chunk);
        out
    }

    fn render_parts(parts: Vec<ModelPart>) -> crate::render::Image {
        let scene = Scene {
            camera: Camera { position: Vec3::new(0.0, 0.0, 2.5), ..Camera::default() },
            environment: Environment::None,
            tone_mapping: crate::scene::ToneMapping::Linear,
            lights: vec![Light { kind: LightKind::Ambient, intensity: 1.0, ..Light::default() }],
            antialias: 1,
            objects: parts
                .into_iter()
                .map(|part| Object::Mesh { mesh: part.mesh, matrix: part.matrix, material: part.material })
                .collect(),
            ..Scene::default()
        };
        render::render(&scene, 64, 64, 1).expect("renders")
    }

    fn at(image: &crate::render::Image, x: u32, y: u32) -> [u8; 4] {
        let off = ((y * image.width + x) * 4) as usize;
        image.rgba[off..off + 4].try_into().expect("pixel")
    }

    #[test]
    fn gltf_loads_and_renders_data_uri_png_and_jpeg_textures() -> Result<()> {
        let b64 = |data: &[u8]| base64::engine::general_purpose::STANDARD.encode(data);
        let (geom_bytes, uv_offset, idx_offset, pos_len) = quad_bin();
        let buf_uri = format!("data:application/octet-stream;base64,{}", b64(&geom_bytes));

        let png = png_bytes(1, 2, &[255, 0, 0, 255, 0, 0, 255, 255]);
        let png_uri = format!("data:image/png;base64,{}", b64(&png));
        let png_img = format!(r#"{{"uri":"{png_uri}"}}"#);
        let gltf_png = build_gltf_json(
            geom_bytes.len(),
            Some(&buf_uri),
            uv_offset,
            idx_offset,
            pos_len,
            &png_img,
            "",
            TEXTURED_MATERIAL,
        );
        let parts = load(gltf_png.as_bytes())?;
        let texture = parts[0].material.texture.as_ref().expect("png texture loaded");
        assert_eq!(texture.wrap_u, TextureWrap::ClampToEdge);
        assert_eq!(texture.filter, TextureFilter::Nearest);
        let img = render_parts(parts);
        let top = at(&img, 32, 20);
        let bottom = at(&img, 32, 44);
        assert!(top[0] > 200 && top[2] < 20, "top half shows red texel: {top:?}");
        assert!(bottom[2] > 200 && bottom[0] < 20, "bottom half shows blue texel: {bottom:?}");

        let jpg = jpeg_bytes(1, 2, vec![0, 255, 0, 0, 0, 255]);
        let jpg_uri = format!("data:image/jpeg;base64,{}", b64(&jpg));
        let jpg_img = format!(r#"{{"uri":"{jpg_uri}"}}"#);
        let gltf_jpg = build_gltf_json(
            geom_bytes.len(),
            Some(&buf_uri),
            uv_offset,
            idx_offset,
            pos_len,
            &jpg_img,
            "",
            TEXTURED_MATERIAL,
        );
        let img_jpg = render_parts(load(gltf_jpg.as_bytes())?);
        let top_g = at(&img_jpg, 32, 20);
        let bottom_b = at(&img_jpg, 32, 44);
        assert!(top_g[1] > 180 && top_g[0] < 40, "top half shows green JPEG texel: {top_g:?}");
        assert!(bottom_b[2] > 180 && bottom_b[0] < 40, "bottom half shows blue JPEG texel: {bottom_b:?}");
        Ok(())
    }

    #[test]
    fn glb_loads_and_renders_buffer_view_embedded_texture() -> Result<()> {
        let (mut bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let img_offset = bin.len();
        let png = png_bytes(2, 1, &[255, 0, 0, 255, 0, 255, 0, 255]);
        let img_len = png.len();
        bin.extend_from_slice(&png);
        let extra = format!(r#", {{"buffer": 0, "byteOffset": {img_offset}, "byteLength": {img_len}}}"#);
        let json = build_gltf_json(
            bin.len(),
            None,
            uv_offset,
            idx_offset,
            pos_len,
            r#"{"bufferView":3,"mimeType":"image/png"}"#,
            &extra,
            TEXTURED_MATERIAL,
        );
        let glb = build_glb(&json, &bin);
        let parts = load(&glb)?;
        let img = render_parts(parts);
        let left = at(&img, 20, 32);
        let right = at(&img, 44, 32);
        assert!(left[0] > 200 && left[1] < 20, "left half red from GLB bufferView: {left:?}");
        assert!(right[1] > 200 && right[0] < 20, "right half green from GLB bufferView: {right:?}");
        Ok(())
    }

    struct ScopedTempDir(PathBuf);

    impl Drop for ScopedTempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn external_texture_uri_loads_relative_to_model_path() -> Result<()> {
        let unique = format!(
            "nsh-motion-3d-gltf-{}",
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("time").as_nanos()
        );
        let dir = std::env::temp_dir().join(unique);
        std::fs::create_dir_all(dir.join("textures")).expect("create dir");
        let _guard = ScopedTempDir(dir.clone());

        let (geom_bytes, uv_offset, idx_offset, pos_len) = quad_bin();
        std::fs::write(dir.join("quad.bin"), &geom_bytes).expect("write bin");
        let png = png_bytes(1, 2, &[0, 0, 255, 255, 255, 255, 0, 255]);
        std::fs::write(dir.join("textures/albedo.png"), &png).expect("write png");

        let gltf = build_gltf_json(
            geom_bytes.len(),
            Some("quad.bin"),
            uv_offset,
            idx_offset,
            pos_len,
            r#"{"uri":"textures/albedo.png"}"#,
            "",
            TEXTURED_MATERIAL,
        );
        let model_path = dir.join("quad.gltf");
        std::fs::write(&model_path, gltf.as_bytes()).expect("write gltf");

        assert!(load(&std::fs::read(&model_path).expect("read")).is_err());

        let parts = load_from_path(&model_path)?;
        let img = render_parts(parts);
        let top = at(&img, 32, 20);
        let bottom = at(&img, 32, 44);
        assert!(top[2] > 200 && top[0] < 20, "external blue top: {top:?}");
        assert!(bottom[0] > 200 && bottom[1] > 200 && bottom[2] < 20, "external yellow bottom: {bottom:?}");
        Ok(())
    }

    #[test]
    fn gltf_transmission_and_clearcoat_extensions_map_to_blend_and_clearcoat() -> Result<()> {
        let (bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let glass = r#"{"name":"BakuGlass","doubleSided":true,"pbrMetallicRoughness":{"baseColorFactor":[0.92,0.96,1.0,1.0],"metallicFactor":0,"roughnessFactor":0.04},"extensions":{"KHR_materials_transmission":{"transmissionFactor":0.55},"KHR_materials_clearcoat":{"clearcoatFactor":0.6,"clearcoatRoughnessFactor":0.03}}}"#;
        let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", glass);
        let parts = load(&build_glb(&json, &bin))?;
        let material = &parts[0].material;
        assert_eq!(material.alpha_mode, AlphaMode::Blend, "a transmissive surface lets the backdrop through");
        assert!((material.color.w - 0.45).abs() < 1e-6, "alpha is 1 - transmissionFactor: {}", material.color.w);
        let expected_albedo = Vec3::new(0.92, 0.96, 1.0) * 0.45;
        assert!(
            (material.color.truncate() - expected_albedo).length() < 1e-6,
            "transmitted light is not diffusely re-emitted, so albedo scales by 1 - transmissionFactor: {:?}",
            material.color
        );
        assert!((material.clearcoat - 0.6).abs() < 1e-6, "clearcoatFactor: {}", material.clearcoat);
        assert!(
            (material.clearcoat_roughness - 0.03).abs() < 1e-6,
            "clearcoatRoughnessFactor: {}",
            material.clearcoat_roughness
        );
        assert_eq!(material.metalness, 0.0);
        assert!(material.double_sided);
        let img = render_parts(parts);
        let alpha = at(&img, 32, 20)[3];
        assert!((112..=128).contains(&alpha), "a 55%-transmitted quad covers 45% of the backdrop: {alpha}");
        Ok(())
    }

    #[test]
    fn gltf_emissive_strength_and_unlit_extensions_map_to_material() -> Result<()> {
        let (bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let neon = r#"{"name":"Neon","emissiveFactor":[0.5,1.0,0.2],"extensions":{"KHR_materials_emissive_strength":{"emissiveStrength":4.0},"KHR_materials_unlit":{}}}"#;
        let json = build_gltf_json(bin.len(), None, uv_offset, idx_offset, pos_len, "", "", neon);
        let parts = load(&build_glb(&json, &bin))?;
        let material = &parts[0].material;
        assert!(material.unlit, "KHR_materials_unlit maps to unlit");
        assert!((material.emissive - Vec3::new(2.0, 4.0, 0.8)).length() < 1e-6, "emissiveStrength scales emissive");
        Ok(())
    }

    #[test]
    fn gltf_pbr_textures_load_with_correct_color_space_and_metalness_packing() -> Result<()> {
        let (mut bin, uv_offset, idx_offset, pos_len) = quad_bin();
        let png = png_bytes(1, 1, &[128, 128, 255, 255]);
        let img_offset = bin.len();
        bin.extend_from_slice(&png);
        let img_view = format!(r#",{{"buffer":0,"byteOffset":{img_offset},"byteLength":{}}}"#, png.len());
        let mat = r#"{"pbrMetallicRoughness":{"baseColorTexture":{"index":0},"metallicRoughnessTexture":{"index":0}},"normalTexture":{"index":0},"emissiveTexture":{"index":0},"occlusionTexture":{"index":0}}"#;
        let json = build_gltf_json(
            bin.len(),
            None,
            uv_offset,
            idx_offset,
            pos_len,
            r#"{"bufferView":3,"mimeType":"image/png"}"#,
            &img_view,
            mat,
        );
        let parts = load(&build_glb(&json, &bin))?;
        let material = &parts[0].material;
        assert!(material.texture.as_ref().is_some_and(|t| !t.linear), "baseColorTexture is sRGB");
        assert!(material.emissive_map.as_ref().is_some_and(|t| !t.linear), "emissiveTexture is sRGB");
        assert!(material.roughness_map.as_ref().is_some_and(|t| t.linear), "metallicRoughnessTexture is linear");
        assert!(material.metalness_from_roughness, "glTF metallicRoughnessTexture enables G/B unpacking");
        assert!(material.normal_map.as_ref().is_some_and(|t| t.linear), "normalTexture is linear");
        assert!(material.ao_map.as_ref().is_some_and(|t| t.linear), "occlusionTexture is linear");
        Ok(())
    }
}
