use std::f32::consts::PI;
use std::sync::{Arc, OnceLock};

use glam::Vec3;

use crate::env_map::EnvMap;
use crate::error::Result;
use crate::scene::{Environment, Light, LightKind, rect_area_basis};
use crate::shadow::{self, LightShadow};

#[derive(Clone, Copy, Debug)]
struct RectArea {
    position: Vec3,
    radiance: Vec3,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    half_width: f32,
    half_height: f32,
}

#[derive(Clone, Copy, Debug)]
enum Direct {
    Sun { to_light: Vec3, radiance: Vec3, shadow: Option<usize> },
    Local { position: Vec3, radiance: Vec3, spot: Option<Spot>, shadow: Option<usize> },
    RectArea(RectArea),
}

impl Direct {
    fn shadow(self) -> Option<usize> {
        match self {
            Self::Sun { shadow, .. } | Self::Local { shadow, .. } => shadow,
            Self::RectArea(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Spot {
    axis: Vec3,
    cos_outer: f32,
    cos_inner: f32,
}

#[derive(Clone, Copy, Debug)]
struct Hemisphere {
    up: Vec3,
    sky: Vec3,
    ground: Vec3,
}

pub(crate) struct Surface {
    pub position: Vec3,
    pub normal: Vec3,
    pub albedo: Vec3,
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
    pub ao: f32,
    pub receive_shadow: bool,
    pub transmission: f32,
}

pub(crate) struct Lighting {
    direct: Vec<Direct>,
    hemispheres: Vec<Hemisphere>,
    ambient: Vec3,
    environment: Environment,
    env_map: Option<Arc<EnvMap>>,
    env_intensity: f32,
    env_cos: f32,
    env_sin: f32,
    sh: [Vec3; 9],
    shadows: Vec<LightShadow>,
}

impl Lighting {
    pub(crate) fn new(
        lights: &[Light],
        environment: Environment,
        env_map: Option<Arc<EnvMap>>,
        env_intensity: f32,
        env_rotation: f32,
        shadows: Vec<LightShadow>,
    ) -> Result<Self> {
        let mut direct = Vec::new();
        let mut hemispheres = Vec::new();
        let mut ambient = Vec3::ZERO;
        let mut next_shadow = 0;
        for light in lights {
            let radiance = light.color * light.intensity;
            let shadow = (shadow::casts(light) && next_shadow < shadows.len()).then(|| {
                next_shadow += 1;
                next_shadow - 1
            });
            match light.kind {
                LightKind::Ambient => ambient += radiance,
                LightKind::Hemisphere { ground_color } => {
                    let up = (light.position - light.target).normalize_or(Vec3::Y);
                    hemispheres.push(Hemisphere { up, sky: radiance, ground: ground_color * light.intensity });
                }
                LightKind::Directional => {
                    let to_light = (light.position - light.target).normalize_or(Vec3::Y);
                    direct.push(Direct::Sun { to_light, radiance, shadow });
                }
                LightKind::Point => {
                    direct.push(Direct::Local { position: light.position, radiance, spot: None, shadow })
                }
                LightKind::Spot { cone_degrees } => {
                    let cone = cone_degrees.to_radians();
                    let spot = Spot {
                        axis: (light.target - light.position).normalize_or(Vec3::NEG_Y),
                        cos_outer: cone.cos(),
                        cos_inner: (cone * 0.8).cos(),
                    };
                    direct.push(Direct::Local { position: light.position, radiance, spot: Some(spot), shadow });
                }
                LightKind::RectArea { .. } => {
                    let (right, up, forward, half_width, half_height) = rect_area_basis(light)?;
                    direct.push(Direct::RectArea(RectArea {
                        position: light.position,
                        radiance,
                        right,
                        up,
                        forward,
                        half_width,
                        half_height,
                    }));
                }
            }
        }
        Ok(Self {
            direct,
            hemispheres,
            ambient,
            environment,
            env_map: env_map.clone(),
            env_intensity: env_intensity.max(0.0),
            env_cos: env_rotation.cos(),
            env_sin: env_rotation.sin(),
            sh: env_map.map_or_else(|| project(environment), |map| map.sh),
            shadows,
        })
    }

    fn rotate_env(&self, d: Vec3) -> Vec3 {
        Vec3::new(d.x * self.env_cos - d.z * self.env_sin, d.y, d.x * self.env_sin + d.z * self.env_cos)
    }

    pub(crate) fn shadow_mask(&self, position: Vec3, normal: Vec3) -> f32 {
        self.shadows.iter().map(|shadow| shadow.factor(position, normal)).product()
    }

    pub(crate) fn shade(&self, surface: &Surface, eye: Vec3) -> Vec3 {
        let view = (eye - surface.position).normalize_or(Vec3::Z);
        let normal = surface.normal;
        let nv = normal.dot(view).max(1e-4);
        let roughness = surface.roughness.clamp(0.04, 1.0);
        let alpha = (roughness * roughness).max(1e-3);
        let alpha2 = alpha * alpha;
        let f0 = Vec3::splat(0.04).lerp(surface.albedo, surface.metalness);
        let diffuse_albedo = surface.albedo * (1.0 - surface.metalness);
        let diffuse_scale = 1.0 - surface.transmission;
        let brdf = env_brdf(roughness, nv);
        let ess = (brdf.x + brdf.y).clamp(1e-4, 1.0);
        let energy_comp = Vec3::ONE + f0 * (1.0 / ess - 1.0);
        let coat = surface.clearcoat.clamp(0.0, 1.0);
        let coat_roughness = surface.clearcoat_roughness.clamp(0.04, 1.0);
        let coat_alpha = (coat_roughness * coat_roughness).max(1e-3);
        let coat_alpha2 = coat_alpha * coat_alpha;
        let sheen = surface.sheen.clamp(0.0, 1.0);
        let has_sheen = sheen > 0.0;
        let sheen_color = if has_sheen { surface.sheen_color.max(Vec3::ZERO) } else { Vec3::ZERO };
        let sheen_tint = sheen_color * sheen;
        let sheen_inv_alpha = if has_sheen {
            let sr = surface.sheen_roughness.clamp(0.04, 1.0);
            1.0 / (sr * sr).max(0.0016)
        } else {
            0.0
        };
        let is_toon = surface.toon_steps >= 2;
        let toon_f = surface.toon_steps as f32;
        let anisotropy = surface.anisotropy.clamp(0.0, 1.0);
        let has_aniso = anisotropy > 0.0;
        let (at, ab, tangent, bitangent, tv, bv) = if has_aniso {
            let (sin_r, cos_r) = surface.anisotropy_rotation.sin_cos();
            let (tangent, bitangent) = aniso_basis(normal, cos_r, sin_r);
            let k = anisotropy * anisotropy;
            let at = (alpha * (1.0 - k) + k).max(0.001);
            let ab = alpha.max(0.001);
            (at, ab, tangent, bitangent, tangent.dot(view), bitangent.dot(view))
        } else {
            (alpha, alpha, Vec3::X, Vec3::Y, 0.0, 0.0)
        };
        let iridescence = surface.iridescence.clamp(0.0, 1.0);
        let has_iridescence = iridescence > 0.0;
        let irid_ior = surface.iridescence_ior.clamp(1.0, 2.5);
        let irid_thickness = surface.iridescence_thickness.clamp(0.0, 1200.0);
        let rim_factor = if has_sheen { (1.0 - nv).powi(3) } else { 0.0 };
        let sheen_atten =
            if has_sheen { 1.0 - 0.15 * sheen * sheen_color.max_element().min(1.0) * rim_factor } else { 1.0 };
        let mut color = Vec3::ZERO;
        for light in self.direct.iter() {
            if let Direct::RectArea(rect) = *light {
                let params = ShadePoint {
                    position: surface.position,
                    normal,
                    view,
                    nv,
                    albedo: surface.albedo,
                    metalness: surface.metalness,
                    roughness,
                    alpha,
                    alpha2,
                    f0,
                    diffuse_albedo,
                    energy_comp,
                    coat,
                    coat_alpha,
                    coat_alpha2,
                    sheen,
                    sheen_tint,
                    sheen_inv_alpha,
                    rim_factor,
                    sheen_atten,
                    toon_steps: surface.toon_steps,
                    has_aniso,
                    at,
                    ab,
                    tangent,
                    bitangent,
                    tv,
                    bv,
                    iridescence,
                    irid_ior,
                    irid_thickness,
                };
                color += shade_rect_area(rect, params);
                continue;
            }
            let Some((to_light, radiance)) = direct_terms(light, surface.position) else {
                continue;
            };
            let nl = normal.dot(to_light);
            if nl <= 0.0 {
                continue;
            }
            let visibility = match light.shadow() {
                Some(slot) if surface.receive_shadow => self.shadows[slot].factor(surface.position, normal),
                _ => 1.0,
            };
            if visibility <= 0.0 {
                continue;
            }
            let half = (to_light + view).normalize_or_zero();
            let nh = normal.dot(half).max(0.0);
            let vh = view.dot(half).max(0.0);
            let f_pow5 = (1.0 - vh).powi(5);
            if !is_toon && !has_sheen {
                let base_fresnel = f0 + (Vec3::ONE - f0) * f_pow5;
                let fresnel = if has_iridescence {
                    base_fresnel.lerp(eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence)
                } else {
                    base_fresnel
                };
                let ndf_vis = if has_aniso {
                    ggx_aniso(at, ab, tangent.dot(half), bitangent.dot(half), nh)
                        * smith_aniso(at, ab, tv, bv, tangent.dot(to_light), bitangent.dot(to_light), nv, nl)
                } else {
                    ggx(nh, alpha2) * smith(nl, nv, alpha2)
                };
                let specular = fresnel * energy_comp * ndf_vis;
                let diffuse = (Vec3::ONE - fresnel) * (diffuse_albedo / PI) * diffuse_scale;
                let mut contrib = diffuse + specular;
                if coat > 0.0 {
                    let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                    let coat_spec = f_coat * ggx(nh, coat_alpha2) * smith(nl, nv, coat_alpha2);
                    contrib = contrib * (1.0 - f_coat) + Vec3::splat(coat_spec);
                }
                color += contrib * radiance * (nl * visibility);
            } else if is_toon {
                let toon_nl = quantize_toon(nl, toon_f);
                let diffuse = (Vec3::ONE - f0) * (diffuse_albedo / PI) * diffuse_scale * toon_nl;
                let gloss = ((0.8 - roughness) / 0.8).clamp(0.0, 1.0);
                let spec_edge = 1.0 - 0.04 - roughness * 0.08;
                let cel_spec = smoothstep(spec_edge - 0.008, spec_edge + 0.008, nh) * smoothstep(0.0, 0.05, nl);
                let mut spec_base = Vec3::splat(0.4).lerp(surface.albedo, surface.metalness);
                if has_iridescence {
                    spec_base = spec_base.lerp(eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence);
                }
                let specular = spec_base * (cel_spec * gloss);
                let mut contrib = diffuse + specular;
                if has_sheen {
                    let sheen_direct =
                        sheen_tint * (charlie_d(nh, sheen_inv_alpha) * sheen_vis(nl, nv) + 0.25 * rim_factor / PI);
                    contrib = contrib * sheen_atten + sheen_direct * nl;
                }
                if coat > 0.0 {
                    let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                    let coat_spec = f_coat * ggx(nh, coat_alpha2) * smith(nl, nv, coat_alpha2) * nl;
                    contrib = contrib * (1.0 - f_coat) + Vec3::splat(coat_spec);
                }
                color += contrib * radiance * visibility;
            } else {
                let base_fresnel = f0 + (Vec3::ONE - f0) * f_pow5;
                let fresnel = if has_iridescence {
                    base_fresnel.lerp(eval_iridescence(1.0, irid_ior, vh, irid_thickness, f0), iridescence)
                } else {
                    base_fresnel
                };
                let ndf_vis = if has_aniso {
                    ggx_aniso(at, ab, tangent.dot(half), bitangent.dot(half), nh)
                        * smith_aniso(at, ab, tv, bv, tangent.dot(to_light), bitangent.dot(to_light), nv, nl)
                } else {
                    ggx(nh, alpha2) * smith(nl, nv, alpha2)
                };
                let specular = fresnel * energy_comp * ndf_vis;
                let diffuse = (Vec3::ONE - fresnel) * (diffuse_albedo / PI) * diffuse_scale;
                let sheen_direct =
                    sheen_tint * (charlie_d(nh, sheen_inv_alpha) * sheen_vis(nl, nv) + 0.25 * rim_factor / PI);
                let mut contrib = (diffuse + specular) * sheen_atten + sheen_direct;
                if coat > 0.0 {
                    let f_coat = (0.04 + 0.96 * f_pow5) * coat;
                    let coat_spec = f_coat * ggx(nh, coat_alpha2) * smith(nl, nv, coat_alpha2);
                    contrib = contrib * (1.0 - f_coat) + Vec3::splat(coat_spec);
                }
                color += contrib * radiance * (nl * visibility);
            }
        }
        let mut indirect_diffuse = self.ambient;
        for hemi in &self.hemispheres {
            let weight = 0.5 * normal.dot(hemi.up) + 0.5;
            indirect_diffuse += hemi.ground.lerp(hemi.sky, weight);
        }
        let mut ibl = diffuse_albedo * indirect_diffuse * diffuse_scale;
        let mut sheen_env = indirect_diffuse;
        let mut coat_ibl = None;
        if self.environment != Environment::None && self.env_intensity > 0.0 {
            let env_scale = self.env_intensity;
            let env_normal = self.rotate_env(normal);
            let diffuse_light = irradiance(&self.sh, env_normal).max(Vec3::ZERO) / PI * env_scale;
            let mut fss_ess = f0 * brdf.x + Vec3::splat(brdf.y);
            if has_iridescence {
                let irid_f = eval_iridescence(1.0, irid_ior, nv, irid_thickness, f0);
                fss_ess = fss_ess.lerp(irid_f * ess, iridescence);
            }
            let ems = 1.0 - ess;
            let favg = f0 + (Vec3::ONE - f0) / 21.0;
            let fms = fss_ess * favg / (Vec3::ONE - ems * favg).max(Vec3::splat(1e-4));
            let reflected = (2.0 * nv * normal - view).normalize_or(normal);
            let env_reflected = self.rotate_env(reflected);
            let radiance = |blur: f32| match &self.env_map {
                Some(map) => map.sample(env_reflected, blur * map.max_level()),
                None => sky(self.environment, env_reflected, blur),
            };
            let env_spec = radiance(roughness) * env_scale;
            let env_blur = irradiance(&self.sh, env_reflected).max(Vec3::ZERO) / PI * env_scale;
            let prefiltered = env_spec.lerp(env_blur, roughness * roughness * roughness);
            let specular_ibl = fss_ess * prefiltered + fms * ems * diffuse_light;
            let diffuse_ibl =
                (Vec3::ONE - fss_ess - fms * ems).max(Vec3::ZERO) * diffuse_albedo * diffuse_light * diffuse_scale;
            ibl += diffuse_ibl + specular_ibl;
            if has_sheen {
                sheen_env += diffuse_light;
            }
            if coat > 0.0 {
                let coat_brdf = env_brdf(coat_roughness, nv);
                let coat_f = (0.04 * coat_brdf.x + coat_brdf.y) * coat;
                let coat_env = radiance(coat_roughness) * env_scale;
                let coat_prefiltered = coat_env.lerp(env_blur, coat_roughness * coat_roughness * coat_roughness);
                coat_ibl = Some((coat_f, coat_prefiltered));
            }
        }
        if has_sheen {
            ibl = ibl * sheen_atten + sheen_tint * (rim_factor * 0.5) * sheen_env;
        }
        if let Some((coat_f, coat_prefiltered)) = coat_ibl {
            ibl = ibl * (1.0 - coat_f) + coat_prefiltered * coat_f;
        }
        let out = color + ibl * surface.ao + surface.emissive;
        if (has_sheen || is_toon || has_aniso || has_iridescence) && !out.is_finite() { Vec3::ZERO } else { out }
    }
}

fn direct_terms(light: &Direct, position: Vec3) -> Option<(Vec3, Vec3)> {
    match *light {
        Direct::Sun { to_light, radiance, .. } => Some((to_light, radiance)),
        Direct::Local { position: source, radiance, spot, .. } => {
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
        Direct::RectArea(_) => None,
    }
}

struct ShadePoint {
    position: Vec3,
    normal: Vec3,
    view: Vec3,
    nv: f32,
    albedo: Vec3,
    metalness: f32,
    roughness: f32,
    alpha: f32,
    alpha2: f32,
    f0: Vec3,
    diffuse_albedo: Vec3,
    energy_comp: Vec3,
    coat: f32,
    coat_alpha: f32,
    coat_alpha2: f32,
    sheen: f32,
    sheen_tint: Vec3,
    sheen_inv_alpha: f32,
    rim_factor: f32,
    sheen_atten: f32,
    toon_steps: u32,
    has_aniso: bool,
    at: f32,
    ab: f32,
    tangent: Vec3,
    bitangent: Vec3,
    tv: f32,
    bv: f32,
    iridescence: f32,
    irid_ior: f32,
    irid_thickness: f32,
}

fn shade_rect_area(rect: RectArea, s: ShadePoint) -> Vec3 {
    let from_light = s.position - rect.position;
    let d_plane = from_light.dot(rect.forward);
    if d_plane <= 1e-5 {
        return Vec3::ZERO;
    }
    let eu = rect.right * rect.half_width;
    let ev = rect.up * rect.half_height;
    let c_rel = -from_light;
    let corners = [c_rel - eu - ev, c_rel + eu - ev, c_rel + eu + ev, c_rel - eu + ev];
    let heights =
        [corners[0].dot(s.normal), corners[1].dot(s.normal), corners[2].dot(s.normal), corners[3].dot(s.normal)];
    let max_h = heights[0].max(heights[1]).max(heights[2]).max(heights[3]);
    if max_h <= 0.0 {
        return Vec3::ZERO;
    }
    let mut poly = [Vec3::ZERO; 5];
    let mut poly_count = 0usize;
    if heights[0] >= 0.0 && heights[1] >= 0.0 && heights[2] >= 0.0 && heights[3] >= 0.0 {
        poly[0] = corners[0];
        poly[1] = corners[1];
        poly[2] = corners[2];
        poly[3] = corners[3];
        poly_count = 4;
    } else {
        for i in 0..4 {
            let j = (i + 1) & 3;
            let curr = corners[i];
            let next = corners[j];
            let hc = heights[i];
            let hn = heights[j];
            if hc >= 0.0 {
                poly[poly_count] = curr;
                poly_count += 1;
            }
            if (hc > 0.0 && hn < 0.0) || (hc < 0.0 && hn > 0.0) {
                let t = hc / (hc - hn);
                poly[poly_count] = curr + (next - curr) * t;
                poly_count += 1;
            }
        }
    }
    let mut vec_irrad = Vec3::ZERO;
    for i in 0..poly_count {
        let j = if i + 1 == poly_count { 0 } else { i + 1 };
        let a = poly[i].normalize_or_zero();
        let b = poly[j].normalize_or_zero();
        let c = a.cross(b);
        let sin_theta = c.length();
        let cos_theta = a.dot(b);
        let edge = if sin_theta > 1e-6 { c * (sin_theta.atan2(cos_theta) / sin_theta) } else { c };
        vec_irrad += edge;
    }
    let form_factor = (vec_irrad.dot(s.normal) * 0.5).max(0.0);
    let to_diff = vec_irrad.normalize_or(s.normal);
    let half_diff = (to_diff + s.view).normalize_or_zero();
    let vh_diff = s.view.dot(half_diff).max(0.0);
    let f_diff_pow5 = (1.0 - vh_diff).powi(5);
    let is_toon = s.toon_steps >= 2;
    let has_sheen = s.sheen > 0.0;
    let has_iridescence = s.iridescence > 0.0;
    let mut diffuse = if is_toon {
        let q_ff = quantize_toon(form_factor, s.toon_steps as f32);
        (Vec3::ONE - s.f0) * (s.diffuse_albedo / PI) * q_ff
    } else {
        let base_fresnel_diff = s.f0 + (Vec3::ONE - s.f0) * f_diff_pow5;
        let fresnel_diff = if has_iridescence {
            base_fresnel_diff.lerp(eval_iridescence(1.0, s.irid_ior, vh_diff, s.irid_thickness, s.f0), s.iridescence)
        } else {
            base_fresnel_diff
        };
        (Vec3::ONE - fresnel_diff) * (s.diffuse_albedo / PI) * form_factor
    };
    if has_sheen {
        diffuse = diffuse * s.sheen_atten + s.sheen_tint * (0.25 * s.rim_factor / PI * form_factor);
    }
    if s.coat > 0.0 {
        let f_coat_diff = (0.04 + 0.96 * f_diff_pow5) * s.coat;
        diffuse *= 1.0 - f_coat_diff;
    }
    let reflected = (2.0 * s.nv * s.normal - s.view).normalize_or(s.normal);
    let r_u = reflected.dot(rect.right);
    let r_v = reflected.dot(rect.up);
    let r_z = reflected.dot(rect.forward);
    let u0 = from_light.dot(rect.right);
    let v0 = from_light.dot(rect.up);
    let t_plane = if r_z < -1e-4 { d_plane / (-r_z) } else { (d_plane / 1e-4) * (1.0 - r_z.max(0.0)) };
    let u = (u0 + t_plane * r_u).clamp(-rect.half_width, rect.half_width);
    let v = (v0 + t_plane * r_v).clamp(-rect.half_height, rect.half_height);
    let rep_offset = (rect.right * u + rect.up * v) - from_light;
    let dist2 = rep_offset.length_squared().max(1e-4);
    let dist = dist2.sqrt();
    let to_light = rep_offset / dist;
    let nl = s.normal.dot(to_light);
    let mut specular_total = Vec3::ZERO;
    if nl > 0.0 {
        let cos_l = (-to_light).dot(rect.forward).max(0.0);
        let area = 4.0 * rect.half_width * rect.half_height;
        let solid_angle = area * cos_l / dist2;
        let half = (to_light + s.view).normalize_or_zero();
        let nh = s.normal.dot(half).max(0.0);
        let vh = s.view.dot(half).max(0.0);
        let f_pow5 = (1.0 - vh).powi(5);
        if !is_toon && !has_sheen {
            let base_fresnel = s.f0 + (Vec3::ONE - s.f0) * f_pow5;
            let fresnel = if has_iridescence {
                base_fresnel.lerp(eval_iridescence(1.0, s.irid_ior, vh, s.irid_thickness, s.f0), s.iridescence)
            } else {
                base_fresnel
            };
            let radius = (area * cos_l / PI).sqrt();
            let alpha_area = radius / (2.0 * dist * vh.max(0.1).sqrt());
            let spec_norm = (s.alpha / (s.alpha + alpha_area)).powi(2);
            let ndf_vis = if s.has_aniso {
                ggx_aniso(s.at, s.ab, s.tangent.dot(half), s.bitangent.dot(half), nh)
                    * smith_aniso(s.at, s.ab, s.tv, s.bv, s.tangent.dot(to_light), s.bitangent.dot(to_light), s.nv, nl)
            } else {
                ggx(nh, s.alpha2) * smith(nl, s.nv, s.alpha2)
            };
            let mut base_spec = fresnel * s.energy_comp * (ndf_vis * spec_norm);
            if s.coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * s.coat;
                let coat_norm = (s.coat_alpha / (s.coat_alpha + alpha_area)).powi(2);
                let coat_spec = f_coat * ggx(nh, s.coat_alpha2) * smith(nl, s.nv, s.coat_alpha2) * coat_norm;
                base_spec = base_spec * (1.0 - f_coat) + Vec3::splat(coat_spec);
            }
            specular_total = base_spec * (solid_angle * nl);
        } else if is_toon {
            let gloss = ((0.8 - s.roughness) / 0.8).clamp(0.0, 1.0);
            let spec_edge = 1.0 - 0.04 - s.roughness * 0.08;
            let cel_spec = smoothstep(spec_edge - 0.008, spec_edge + 0.008, nh) * smoothstep(0.0, 0.05, nl);
            let mut spec_base = Vec3::splat(0.4).lerp(s.albedo, s.metalness);
            if has_iridescence {
                spec_base =
                    spec_base.lerp(eval_iridescence(1.0, s.irid_ior, vh, s.irid_thickness, s.f0), s.iridescence);
            }
            let mut base_spec = spec_base * (cel_spec * gloss * solid_angle);
            if has_sheen {
                base_spec = base_spec * s.sheen_atten
                    + s.sheen_tint * (charlie_d(nh, s.sheen_inv_alpha) * sheen_vis(nl, s.nv) * solid_angle * nl);
            }
            if s.coat > 0.0 {
                let radius = (area * cos_l / PI).sqrt();
                let alpha_area = radius / (2.0 * dist * vh.max(0.1).sqrt());
                let f_coat = (0.04 + 0.96 * f_pow5) * s.coat;
                let coat_norm = (s.coat_alpha / (s.coat_alpha + alpha_area)).powi(2);
                let coat_spec =
                    f_coat * ggx(nh, s.coat_alpha2) * smith(nl, s.nv, s.coat_alpha2) * coat_norm * (solid_angle * nl);
                base_spec = base_spec * (1.0 - f_coat) + Vec3::splat(coat_spec);
            }
            specular_total = base_spec;
        } else {
            let base_fresnel = s.f0 + (Vec3::ONE - s.f0) * f_pow5;
            let fresnel = if has_iridescence {
                base_fresnel.lerp(eval_iridescence(1.0, s.irid_ior, vh, s.irid_thickness, s.f0), s.iridescence)
            } else {
                base_fresnel
            };
            let radius = (area * cos_l / PI).sqrt();
            let alpha_area = radius / (2.0 * dist * vh.max(0.1).sqrt());
            let spec_norm = (s.alpha / (s.alpha + alpha_area)).powi(2);
            let ndf_vis = if s.has_aniso {
                ggx_aniso(s.at, s.ab, s.tangent.dot(half), s.bitangent.dot(half), nh)
                    * smith_aniso(s.at, s.ab, s.tv, s.bv, s.tangent.dot(to_light), s.bitangent.dot(to_light), s.nv, nl)
            } else {
                ggx(nh, s.alpha2) * smith(nl, s.nv, s.alpha2)
            };
            let mut base_spec = fresnel * s.energy_comp * (ndf_vis * spec_norm);
            base_spec =
                base_spec * s.sheen_atten + s.sheen_tint * (charlie_d(nh, s.sheen_inv_alpha) * sheen_vis(nl, s.nv));
            if s.coat > 0.0 {
                let f_coat = (0.04 + 0.96 * f_pow5) * s.coat;
                let coat_norm = (s.coat_alpha / (s.coat_alpha + alpha_area)).powi(2);
                let coat_spec = f_coat * ggx(nh, s.coat_alpha2) * smith(nl, s.nv, s.coat_alpha2) * coat_norm;
                base_spec = base_spec * (1.0 - f_coat) + Vec3::splat(coat_spec);
            }
            specular_total = base_spec * (solid_angle * nl);
        }
    }
    (diffuse + specular_total) * rect.radiance
}

fn charlie_d(nh: f32, inv_alpha: f32) -> f32 {
    let cos2h = nh * nh;
    let sin2h = (1.0 - cos2h).max(0.0078125);
    let d = (2.0 + inv_alpha) * sin2h.powf(inv_alpha * 0.5) / (2.0 * PI);
    if d.is_finite() { d } else { 0.0 }
}

fn sheen_vis(nl: f32, nv: f32) -> f32 {
    1.0 / (4.0 * (nl + nv - nl * nv).max(0.1))
}

fn quantize_toon(value: f32, steps: f32) -> f32 {
    if value <= 0.0 { 0.0 } else { (value.clamp(0.0, 1.0) * steps).ceil().min(steps) / steps }
}

fn ior_to_fresnel0(transmitted_ior: f32, incident_ior: f32) -> f32 {
    let r = (transmitted_ior - incident_ior) / (transmitted_ior + incident_ior);
    r * r
}

fn ior_to_fresnel0_vec(transmitted_ior: Vec3, incident_ior: f32) -> Vec3 {
    let r = (transmitted_ior - Vec3::splat(incident_ior)) / (transmitted_ior + Vec3::splat(incident_ior));
    r * r
}

fn fresnel0_to_ior(fresnel0: Vec3) -> Vec3 {
    let sqrt_f0 = fresnel0.clamp(Vec3::ZERO, Vec3::splat(0.9999)).map(f32::sqrt);
    (Vec3::ONE + sqrt_f0) / (Vec3::ONE - sqrt_f0)
}

fn eval_sensitivity(opd: f32, shift: Vec3) -> Vec3 {
    let phase = 2.0 * PI * opd * 1.0e-9;
    let val = Vec3::new(5.4856e-13, 4.4201e-13, 5.2481e-13);
    let pos = Vec3::new(1.6810e+06, 1.7953e+06, 2.2084e+06);
    let var = Vec3::new(4.3278e+09, 9.3046e+09, 6.6121e+09);
    let mut xyz = val
        * (2.0 * PI * var).map(f32::sqrt)
        * (pos * phase + shift).map(f32::cos)
        * (-phase * phase * var).map(f32::exp);
    xyz.x += 9.7470e-14
        * (2.0 * PI * 4.5282e+09_f32).sqrt()
        * (2.2399e+06 * phase + shift.x).cos()
        * (-4.5282e+09 * phase * phase).exp();
    xyz /= 1.0685e-7;
    Vec3::new(
        Vec3::new(3.240_454_2, -1.537_138_5, -0.498_531_4).dot(xyz),
        Vec3::new(-0.969_266, 1.876_010_8, 0.041_556_0).dot(xyz),
        Vec3::new(0.055_643_4, -0.204_025_9, 1.057_225_2).dot(xyz),
    )
}

fn eval_iridescence(outside_ior: f32, eta2: f32, cos_theta1: f32, thickness_nm: f32, base_f0: Vec3) -> Vec3 {
    let cos_t1 = cos_theta1.clamp(0.0, 1.0);
    let thickness = thickness_nm.clamp(0.0, 1200.0);
    let irid_ior = outside_ior + (eta2.max(1.0) - outside_ior) * smoothstep(0.0, 0.03, thickness);
    let sin_t2_sq = (outside_ior / irid_ior) * (outside_ior / irid_ior) * (1.0 - cos_t1 * cos_t1);
    let cos_t2_sq = 1.0 - sin_t2_sq;
    if cos_t2_sq < 0.0 {
        return Vec3::ONE;
    }
    let cos_t2 = cos_t2_sq.sqrt();
    let r0 = ior_to_fresnel0(irid_ior, outside_ior);
    let r12 = r0 + (1.0 - r0) * (1.0 - cos_t1).powi(5);
    let t121 = 1.0 - r12;
    let phi12 = if irid_ior < outside_ior { PI } else { 0.0 };
    let phi21 = PI - phi12;
    let base_ior = fresnel0_to_ior(base_f0);
    let r1 = ior_to_fresnel0_vec(base_ior, irid_ior);
    let r23 = r1 + (Vec3::ONE - r1) * (1.0 - cos_t2).powi(5);
    let phi23 = Vec3::new(
        if base_ior.x < irid_ior { PI } else { 0.0 },
        if base_ior.y < irid_ior { PI } else { 0.0 },
        if base_ior.z < irid_ior { PI } else { 0.0 },
    );
    let opd = 2.0 * irid_ior * thickness * cos_t2;
    let phi = Vec3::splat(phi21) + phi23;
    let r123 = (r12 * r23).clamp(Vec3::splat(1e-5), Vec3::splat(0.9999));
    let sqrt_r123 = r123.map(f32::sqrt);
    let rs = (t121 * t121) * r23 / (Vec3::ONE - r123);
    let mut out = Vec3::splat(r12) + rs;
    let mut cm = rs - Vec3::splat(t121);
    for m in [1.0_f32, 2.0_f32] {
        cm *= sqrt_r123;
        let sm = 2.0 * eval_sensitivity(m * opd, m * phi);
        out += cm * sm;
    }
    let clamped = out.clamp(Vec3::ZERO, Vec3::ONE);
    if clamped.is_finite() { clamped } else { Vec3::ZERO }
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

fn aniso_basis(normal: Vec3, cos_r: f32, sin_r: f32) -> (Vec3, Vec3) {
    let ref_up = if normal.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
    let t0 = ref_up.cross(normal).normalize_or(Vec3::X);
    let b0 = normal.cross(t0);
    (t0 * cos_r + b0 * sin_r, -t0 * sin_r + b0 * cos_r)
}

fn ggx_aniso(at: f32, ab: f32, th: f32, bh: f32, nh: f32) -> f32 {
    let a2 = at * ab;
    let vx = ab * th;
    let vy = at * bh;
    let vz = a2 * nh;
    let v2 = vx * vx + vy * vy + vz * vz;
    if v2 <= 1e-20 || a2 <= 0.0 {
        return 0.0;
    }
    let w = v2 / a2;
    let d = a2 / (PI * w * w).max(1e-7);
    if d.is_finite() { d } else { 0.0 }
}

fn smith_aniso(at: f32, ab: f32, tv: f32, bv: f32, tl: f32, bl: f32, nv: f32, nl: f32) -> f32 {
    let lambda_v = nl * Vec3::new(at * tv, ab * bv, nv).length();
    let lambda_l = nv * Vec3::new(at * tl, ab * bl, nl).length();
    let vis = 0.5 / (lambda_v + lambda_l).max(1e-7);
    if vis.is_finite() { vis } else { 0.0 }
}

fn env_brdf(roughness: f32, nv: f32) -> glam::Vec2 {
    let r = glam::Vec4::new(-1.0, -0.0275, -0.572, 0.022) * roughness + glam::Vec4::new(1.0, 0.0425, 1.04, -0.04);
    let a004 = (r.x * r.x).min((-9.28 * nv).exp2()) * r.x + r.y;
    glam::Vec2::new(-1.04 * a004 + r.z, 1.04 * a004 + r.w)
}

fn softbox(direction: Vec3, center: Vec3, ref_up: Vec3, hu: f32, hv: f32, roughness: f32) -> f32 {
    let axis = center.normalize();
    let facing = direction.dot(axis);
    if facing <= 0.0 {
        return 0.0;
    }
    let right = axis.cross(ref_up).normalize();
    let up_axis = right.cross(axis);
    let inv_f = 1.0 / facing.max(0.18);
    let u = direction.dot(right).abs() * inv_f;
    let v = direction.dot(up_axis).abs() * inv_f;
    let blur = 0.045 + roughness * roughness * 1.45;
    let su = 1.0 - smoothstep((hu - blur).max(0.0), hu + blur, u);
    let sv = 1.0 - smoothstep((hv - blur).max(0.0), hv + blur, v);
    let hemi = smoothstep(0.0, 0.28, facing);
    let energy = (hu * hv) / ((hu + blur * 0.72) * (hv + blur * 0.72));
    su * sv * hemi * energy
}

fn sky(environment: Environment, direction: Vec3, roughness: f32) -> Vec3 {
    let up = direction.y.clamp(-1.0, 1.0);
    let blur_exp = 1.0 / (1.0 + roughness * roughness * 14.0);
    let lobe = |axis: Vec3, power: f32| {
        let p = (power * blur_exp).max(1.0);
        direction.dot(axis.normalize()).max(0.0).powf(p) * (p / power).sqrt()
    };
    match environment {
        Environment::None => Vec3::ZERO,
        Environment::Studio => {
            let floor = Vec3::new(0.018, 0.019, 0.024);
            let horizon = Vec3::new(0.095, 0.10, 0.115);
            let ceiling = Vec3::new(0.042, 0.046, 0.058);
            let base = if up >= 0.0 { horizon.lerp(ceiling, up.sqrt()) } else { horizon.lerp(floor, (-up).sqrt()) };
            let key = softbox(direction, Vec3::new(-0.62, 0.72, 0.58), Vec3::Y, 0.46, 0.27, roughness);
            let strip = softbox(direction, Vec3::new(0.98, 0.22, 0.18), Vec3::Y, 0.13, 0.68, roughness);
            let rim = softbox(direction, Vec3::new(-0.28, 0.36, -0.96), Vec3::Y, 0.68, 0.08, roughness);
            let warm_accent = softbox(direction, Vec3::new(0.58, -0.10, -0.78), Vec3::Y, 0.34, 0.18, roughness);
            let overhead = softbox(direction, Vec3::Y, Vec3::Z, 0.36, 0.36, roughness);
            base + Vec3::new(3.15, 3.12, 3.22) * key
                + Vec3::new(2.45, 2.50, 2.65) * strip
                + Vec3::new(1.85, 1.95, 2.15) * rim
                + Vec3::new(1.35, 1.05, 0.72) * warm_accent
                + Vec3::new(0.85, 0.88, 0.94) * overhead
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
    let index = match environment {
        Environment::Studio => 0,
        Environment::Sunset => 1,
        Environment::Night => 2,
        Environment::None => return [Vec3::ZERO; 9],
    };
    static CACHED: OnceLock<[[Vec3; 9]; 3]> = OnceLock::new();
    let table = CACHED.get_or_init(|| {
        [
            compute_project(Environment::Studio),
            compute_project(Environment::Sunset),
            compute_project(Environment::Night),
        ]
    });
    table[index]
}

fn compute_project(environment: Environment) -> [Vec3; 9] {
    let mut coefficients = [Vec3::ZERO; 9];
    const COLUMNS: usize = 64;
    const ROWS: usize = 32;
    let delta = (PI / ROWS as f32) * (2.0 * PI / COLUMNS as f32);
    for row in 0..ROWS {
        let theta = (row as f32 + 0.5) / ROWS as f32 * PI;
        for column in 0..COLUMNS {
            let phi = (column as f32 + 0.5) / COLUMNS as f32 * 2.0 * PI;
            let direction = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
            let weight = theta.sin() * delta;
            let radiance = sky(environment, direction, 0.0) * weight;
            for (coefficient, basis) in coefficients.iter_mut().zip(basis(direction)) {
                *coefficient += radiance * basis;
            }
        }
    }
    coefficients
}

pub(crate) fn basis(d: Vec3) -> [f32; 9] {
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

pub(crate) fn irradiance(sh: &[Vec3; 9], n: Vec3) -> Vec3 {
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
