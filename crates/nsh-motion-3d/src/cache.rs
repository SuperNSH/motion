use std::sync::Arc;

use glam::Vec2;
use rustc_hash::FxHashMap;

use crate::error::Result;
use crate::scene::Mesh;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum MeshKey {
    Primitive { kind: String, args: Vec<u32> },
    Extrusion { contours: [u8; 32], depth: u32, bevel_size: u32, bevel_segments: u32 },
    Hashed { kind: &'static str, digest: [u8; 32] },
}

impl MeshKey {
    pub fn primitive(kind: &str, args: &[f32]) -> Self {
        Self::Primitive { kind: kind.to_owned(), args: args.iter().map(|arg| arg.to_bits()).collect() }
    }

    pub fn extrusion(contours: &[Vec<Vec2>], depth: f32) -> Self {
        Self::extrusion_beveled(contours, depth, 0.0, 0)
    }

    pub fn extrusion_beveled(contours: &[Vec<Vec2>], depth: f32, bevel_size: f32, bevel_segments: u32) -> Self {
        Self::Extrusion {
            contours: contours_key(contours),
            depth: depth.to_bits(),
            bevel_size: bevel_size.to_bits(),
            bevel_segments,
        }
    }

    pub fn hashed(kind: &'static str, digest: [u8; 32]) -> Self {
        Self::Hashed { kind, digest }
    }
}

pub fn contours_key(contours: &[Vec<Vec2>]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(&(contours.len() as u64).to_le_bytes());
    for contour in contours {
        hasher.update(&(contour.len() as u64).to_le_bytes());
        for point in contour {
            hasher.update(&point.x.to_bits().to_le_bytes());
            hasher.update(&point.y.to_bits().to_le_bytes());
        }
    }
    *hasher.finalize().as_bytes()
}

pub struct MeshCache {
    meshes: FxHashMap<MeshKey, (Arc<Mesh>, u64)>,
    clock: u64,
    limit: usize,
}

impl MeshCache {
    pub fn new(limit: usize) -> Self {
        Self { meshes: FxHashMap::default(), clock: 0, limit: limit.max(1) }
    }

    pub fn len(&self) -> usize {
        self.meshes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.meshes.is_empty()
    }

    pub fn get_or_build(&mut self, key: MeshKey, build: &mut dyn FnMut() -> Result<Mesh>) -> Result<Arc<Mesh>> {
        self.clock += 1;
        if let Some((mesh, used)) = self.meshes.get_mut(&key) {
            *used = self.clock;
            return Ok(mesh.clone());
        }
        let mesh = Arc::new(build()?);
        if self.meshes.len() >= self.limit
            && let Some(oldest) = self.meshes.iter().min_by_key(|(_, (_, used))| *used).map(|(key, _)| key.clone())
        {
            self.meshes.remove(&oldest);
        }
        self.meshes.insert(key, (mesh.clone(), self.clock));
        Ok(mesh)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use glam::Vec2;

    use super::{MeshCache, MeshKey, contours_key};
    use crate::geometry::primitive;

    #[test]
    fn an_equal_key_returns_the_same_mesh_and_the_cache_is_bounded() {
        let mut cache = MeshCache::new(2);
        let mut builds = 0;
        let mut sphere = || {
            builds += 1;
            primitive("sphere", &[0.5])
        };
        let first = cache.get_or_build(MeshKey::primitive("sphere", &[0.5]), &mut sphere).expect("a sphere");
        let again = cache.get_or_build(MeshKey::primitive("sphere", &[0.5]), &mut sphere).expect("a sphere");
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(builds, 1);
        for radius in [0.25, 0.75, 1.0] {
            cache
                .get_or_build(MeshKey::primitive("sphere", &[radius]), &mut || primitive("sphere", &[radius]))
                .unwrap();
        }
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn contour_keys_tell_apart_points_and_contour_breaks() {
        let one = vec![vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)]];
        let split = vec![vec![Vec2::new(0.0, 0.0)], vec![Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.0)]];
        let moved = vec![vec![Vec2::new(0.0, 0.0), Vec2::new(1.0, 0.0), Vec2::new(0.0, 1.5)]];
        assert_eq!(contours_key(&one), contours_key(&one.clone()));
        assert_ne!(contours_key(&one), contours_key(&split));
        assert_ne!(contours_key(&one), contours_key(&moved));
    }
}
