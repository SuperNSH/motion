use std::f32::consts::PI;

use glam::Vec3;

use crate::scene::{Environment, Light, LightKind};
use crate::shadow::ShadowMap;

#[derive(Clone, Copy, Debug)]
enum Direct {
    Sun { to_light: Vec3, radiance: Vec3 },
    Local { position: Vec3, radiance: Vec3, spot: Option<Spot> },
}

#[derive(Clone, Copy, Debug)]
struct Spot {
    axis: Vec3,
    cos_outer: f32,
    cos_inner: f32,
}

pub(crate) struct Surface {
    pub position: Vec3,
    pub normal: Vec3,
    pub albedo: Vec3,
    pub metalness: f32,
    pub roughness: f32,
    pub emissive: Vec3,
    pub receive_shadow: bool,
}

pub(crate) struct Lighting {
    direct: Vec<Direct>,
    ambient: Vec3,
    environment: Environment,
    sh: [Vec3; 9],
    shadow_index: Option<usize>,
    shadow: Option<ShadowMap>,
}

impl Lighting {
    pub(crate) fn new(lights: &[Light], environment: Environment, shadow: Option<ShadowMap>) -> Self {
        let mut direct = Vec::new();
        let mut ambient = Vec3::ZERO;
        let mut shadow_index = None;
        for light in lights {
            let radiance = light.color * light.intensity;
            match light.kind {
                LightKind::Ambient => ambient += radiance,
                LightKind::Directional => {
                    if shadow_index.is_none() && shadow.is_some() {
                        shadow_index = Some(direct.len());
                    }
                    let to_light = (light.position - light.target).normalize_or(Vec3::Y);
                    direct.push(Direct::Sun { to_light, radiance });
                }
                LightKind::Point => direct.push(Direct::Local { position: light.position, radiance, spot: None }),
                LightKind::Spot { cone_degrees } => {
                    let cone = cone_degrees.to_radians();
                    let spot = Spot {
                        axis: (light.target - light.position).normalize_or(Vec3::NEG_Y),
                        cos_outer: cone.cos(),
                        cos_inner: (cone * 0.8).cos(),
                    };
                    direct.push(Direct::Local { position: light.position, radiance, spot: Some(spot) });
                }
            }
        }
        Self {
            direct,
            ambient,
            environment,
            sh: project(environment),
            shadow_index: shadow.as_ref().and(shadow_index),
            shadow,
        }
    }

    pub(crate) fn shadow_visibility(&self, position: Vec3, normal: Vec3) -> f32 {
        match (self.shadow_index, &self.shadow) {
            (Some(_), Some(map)) => map.factor(position, normal),
            _ => 1.0,
        }
    }

    pub(crate) fn shade(&self, surface: &Surface, eye: Vec3) -> Vec3 {
        let view = (eye - surface.position).normalize_or(Vec3::Z);
        let normal = surface.normal;
        let nv = normal.dot(view).max(1e-4);
        let alpha = (surface.roughness * surface.roughness).max(1e-3);
        let alpha2 = alpha * alpha;
        let f0 = Vec3::splat(0.04).lerp(surface.albedo, surface.metalness);
        let diffuse_albedo = surface.albedo * (1.0 - surface.metalness);
        let mut color = Vec3::ZERO;
        for (index, light) in self.direct.iter().enumerate() {
            let Some((to_light, radiance)) = direct_terms(light, surface.position) else {
                continue;
            };
            let nl = normal.dot(to_light);
            if nl <= 0.0 {
                continue;
            }
            let visibility = match (self.shadow_index, &self.shadow) {
                (Some(shadow_index), Some(map)) if shadow_index == index && surface.receive_shadow => {
                    map.factor(surface.position, normal)
                }
                _ => 1.0,
            };
            if visibility <= 0.0 {
                continue;
            }
            let half = (to_light + view).normalize_or_zero();
            let nh = normal.dot(half).max(0.0);
            let vh = view.dot(half).max(0.0);
            let fresnel = f0 + (Vec3::ONE - f0) * (1.0 - vh).powi(5);
            let specular = fresnel * (ggx(nh, alpha2) * smith(nl, nv, alpha2));
            let diffuse = (Vec3::ONE - fresnel) * diffuse_albedo / PI;
            color += (diffuse + specular) * radiance * (nl * visibility);
        }
        color += diffuse_albedo * self.ambient;
        let diffuse_light = irradiance(&self.sh, normal) / PI;
        let fresnel_ibl = f0 + (Vec3::splat(1.0 - surface.roughness).max(f0) - f0) * (1.0 - nv).powi(5);
        color += (Vec3::ONE - fresnel_ibl) * diffuse_albedo * diffuse_light;
        let reflected = 2.0 * nv * normal - view;
        let sharp = sky(self.environment, reflected);
        let blurred = irradiance(&self.sh, reflected) / PI;
        let specular_ibl = sharp.lerp(blurred, surface.roughness * surface.roughness);
        color += specular_ibl * fresnel_ibl;
        color + surface.emissive
    }
}

fn direct_terms(light: &Direct, position: Vec3) -> Option<(Vec3, Vec3)> {
    match *light {
        Direct::Sun { to_light, radiance } => Some((to_light, radiance)),
        Direct::Local { position: source, radiance, spot } => {
            let offset = source - position;
            let distance2 = offset.length_squared().max(1e-4);
            let to_light = offset / distance2.sqrt();
            let falloff = match spot {
                None => 1.0,
                Some(spot) => {
                    let cos_angle = (-to_light).dot(spot.axis);
                    smoothstep(spot.cos_outer, spot.cos_inner, cos_angle)
                }
            };
            (falloff > 0.0).then(|| (to_light, radiance * (falloff / distance2)))
        }
    }
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn ggx(nh: f32, alpha2: f32) -> f32 {
    let denominator = nh * nh * (alpha2 - 1.0) + 1.0;
    alpha2 / (PI * denominator * denominator).max(1e-7)
}

fn smith(nl: f32, nv: f32, alpha2: f32) -> f32 {
    let lambda_v = nl * (nv * nv * (1.0 - alpha2) + alpha2).sqrt();
    let lambda_l = nv * (nl * nl * (1.0 - alpha2) + alpha2).sqrt();
    0.5 / (lambda_v + lambda_l).max(1e-7)
}

fn sky(environment: Environment, direction: Vec3) -> Vec3 {
    let up = direction.y.clamp(-1.0, 1.0);
    let lobe = |axis: Vec3, power: f32| direction.dot(axis.normalize()).max(0.0).powf(power);
    match environment {
        Environment::None => Vec3::ZERO,
        Environment::Studio => {
            let base = Vec3::splat(0.05).lerp(Vec3::splat(0.3), (up + 1.0) * 0.5);
            let ceiling = lobe(Vec3::Y, 2.0) * 0.8;
            let key = lobe(Vec3::new(0.35, 1.0, 0.45), 5.0) * 2.4;
            let fill = lobe(Vec3::new(-1.0, 0.25, 0.6), 8.0) * 0.9;
            let rim = lobe(Vec3::new(0.2, 0.3, -1.0), 14.0) * 0.9;
            base + Vec3::splat(ceiling)
                + Vec3::new(key, key * 0.98, key * 0.95)
                + Vec3::new(fill * 0.95, fill, fill * 1.05)
                + Vec3::splat(rim)
        }
        Environment::Sunset => {
            let horizon = Vec3::new(1.0, 0.52, 0.30) * 0.55;
            let zenith = Vec3::new(0.10, 0.14, 0.32) * 0.5;
            let ground = Vec3::new(0.10, 0.06, 0.05) * 0.4;
            let sky = if up >= 0.0 { horizon.lerp(zenith, up.powf(0.6)) } else { horizon.lerp(ground, (-up).min(1.0)) };
            sky + Vec3::new(1.0, 0.78, 0.5) * lobe(Vec3::new(-0.5, 0.22, -0.8), 40.0) * 7.0
        }
        Environment::Night => {
            let zenith = Vec3::new(0.008, 0.012, 0.03);
            let horizon = Vec3::new(0.03, 0.04, 0.08);
            let sky = horizon.lerp(zenith, up.max(0.0).sqrt());
            sky + Vec3::new(0.7, 0.8, 1.0) * lobe(Vec3::new(0.6, 0.7, -0.35), 60.0) * 3.0
        }
    }
}

pub(crate) fn project(environment: Environment) -> [Vec3; 9] {
    let mut coefficients = [Vec3::ZERO; 9];
    if environment == Environment::None {
        return coefficients;
    }
    const COLUMNS: usize = 64;
    const ROWS: usize = 32;
    let delta = (PI / ROWS as f32) * (2.0 * PI / COLUMNS as f32);
    for row in 0..ROWS {
        let theta = (row as f32 + 0.5) / ROWS as f32 * PI;
        for column in 0..COLUMNS {
            let phi = (column as f32 + 0.5) / COLUMNS as f32 * 2.0 * PI;
            let direction = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
            let weight = theta.sin() * delta;
            let radiance = sky(environment, direction) * weight;
            for (coefficient, basis) in coefficients.iter_mut().zip(basis(direction)) {
                *coefficient += radiance * basis;
            }
        }
    }
    coefficients
}

fn basis(d: Vec3) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * d.y,
        0.488_603 * d.z,
        0.488_603 * d.x,
        1.092_548 * d.x * d.y,
        1.092_548 * d.y * d.z,
        0.315_392 * (3.0 * d.z * d.z - 1.0),
        1.092_548 * d.x * d.z,
        0.546_274 * (d.x * d.x - d.y * d.y),
    ]
}

fn irradiance(sh: &[Vec3; 9], n: Vec3) -> Vec3 {
    const C1: f32 = 0.429_043;
    const C2: f32 = 0.511_664;
    const C3: f32 = 0.743_125;
    const C4: f32 = 0.886_227;
    const C5: f32 = 0.247_708;
    let (x, y, z) = (n.x, n.y, n.z);
    C4 * sh[0] + 2.0 * C2 * (sh[3] * x + sh[1] * y + sh[2] * z) + C1 * sh[8] * (x * x - y * y) + C3 * sh[6] * z * z
        - C5 * sh[6]
        + 2.0 * C1 * (sh[4] * x * y + sh[7] * x * z + sh[5] * y * z)
}
