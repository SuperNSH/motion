mod error;
mod extrude;
mod geometry;
mod gltf_model;
mod json;
mod raster;
mod render;
mod scene;
mod shade;
mod shadow;

pub use error::{Error, Result};
pub use extrude::extrusion;
pub use geometry::{primitive, surface};
pub use gltf_model::load as load_gltf;
pub use json::{Assets, ModelPart, parse_scene};
pub use render::{Image, render};
pub use scene::{
    Camera, Environment, Light, LightKind, Material, Mesh, Object, Scene, Texture, linear_to_srgb, srgb_color,
    srgb_to_linear,
};
