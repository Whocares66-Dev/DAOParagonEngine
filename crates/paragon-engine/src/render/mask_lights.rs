//! Approximate a luminous window or fire mesh by its flux-weighted centre.
//! Work once per unique model, in local DAO coordinates. A bright diffuse
//! map, character highlight, or empty torch is never evidence of emission.
use super::practical_lights::PracticalLight;
use bevy::prelude::*;
use paragon_assets::{Index, Mao, Mesh, Model, Picture, Usage};

#[derive(Component, Default)]
pub(crate) struct MaskLights(pub Vec<PracticalLight>);

#[derive(Default)]
struct Flux {
    rgb: Vec3,
    moment: Vec3,
    weight: f32,
    area: f32,
    second: Vec3,
}

impl Flux {
    fn sample(&mut self, image: &Picture, uv: Vec2, at: Vec3, area: f32) {
        if !uv.is_finite()
            || !at.is_finite()
            || !area.is_finite()
            || area <= 0.
            || image.width == 0
            || image.height == 0
        {
            return;
        }
        let x = (uv.x.rem_euclid(1.) * image.width as f32) as usize;
        let y = (uv.y.rem_euclid(1.) * image.height as f32) as usize;
        let i = 4 * (y.min(image.height as usize - 1) * image.width as usize + x.min(image.width as usize - 1));
        let Some(c) = image.rgba.get(i..i + 3) else { return };
        let value = Vec3::new(c[0] as f32, c[1] as f32, c[2] as f32) / 255.;
        // Avoid treating compression residue around a mask as a light.
        if value.max_element() < 0.1 {
            return;
        }
        let rgb = value.powf(2.2) * area;
        let weight = rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722));
        self.rgb += rgb;
        self.moment += at * weight;
        self.second += at * at * weight;
        self.weight += weight;
        self.area += area;
    }

    // Approximate an elongated bright patch by two samples matching
    // its centre and dominant axial variance. Split compressed power
    // after fitting the entire patch to avoid doubling the energy.
    fn emit(&self, lights: &mut Vec<PracticalLight>, budget: usize) {
        let Some(mut lamp) = self.light() else { return };
        let variance = self.second / self.weight - lamp.position * lamp.position;
        let axis = if variance.x >= variance.y && variance.x >= variance.z {
            0
        } else if variance.y >= variance.z {
            1
        } else {
            2
        };
        let spread = variance[axis].max(0.).sqrt();
        if spread > 0.52 && lights.len() + 2 <= budget {
            let mut delta = Vec3::ZERO;
            delta[axis] = spread.min(1.5);
            lamp.color *= 0.5;
            lamp.source_radius *= std::f32::consts::FRAC_1_SQRT_2;
            lights.push(PracticalLight {
                position: lamp.position - delta,
                ..lamp
            });
            lamp.position += delta;
        }
        lights.push(lamp);
    }

    fn light(&self) -> Option<PracticalLight> {
        if self.weight < 0.001 || !self.weight.is_finite() {
            return None;
        }
        let position = self.moment / self.weight;
        let power = self.rgb.max_element();
        let color = self.rgb * (3.2 / (0.35 + power));
        let extent = (self.area / std::f32::consts::PI).sqrt();
        (position.is_finite() && color.is_finite()).then_some(PracticalLight {
            position,
            color,
            reach: (2. + extent * 2.5).clamp(2., 7.),
            source_radius: (extent * 0.32).clamp(0.06, 0.48),
        })
    }
}

pub(crate) fn model_lights(index: &Index, name: &str) -> Option<Vec<PracticalLight>> {
    let model = Model::parse(&index.read(&format!("{name}.mmh")).ok()?).ok()?;
    let mut transforms = Vec::<Mat4>::new();
    let mut cells = std::collections::BTreeMap::<[i32; 3], Flux>::new();
    for (id, node) in model.nodes().iter().enumerate() {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::splat(node.scale),
            Quat::from_array(node.rotation),
            Vec3::from_array(node.translation),
        );
        let mat = node
            .parent
            .and_then(|p| transforms.get(p))
            .copied()
            .unwrap_or(Mat4::IDENTITY)
            * local;
        transforms.push(mat);
        let Some(part) = &node.mesh else { continue };
        if model.mesh_default_hidden(id) {
            continue;
        }
        let mao = format!("{}.mao", part.material.trim_end_matches(".mao"));
        let Ok(material) = index.read(&mao).and_then(|b| Mao::parse(&b)) else {
            continue;
        };
        let lava = material.material().eq_ignore_ascii_case("lava.mat");
        let pic = if lava {
            None
        } else {
            let Some(tex) = material.textures().into_iter().find(|t| {
                t.slot.eq_ignore_ascii_case("mml_temissivemask")
                    && !t.resource.to_ascii_lowercase().starts_with("default_")
            }) else {
                continue;
            };
            let Ok(image) = index.read(&tex.resource).and_then(|b| Picture::decode(&b, false)) else {
                continue;
            };
            Some(image)
        };
        let mut file = model
            .mesh_file_for(id)
            .map(str::to_owned)
            .unwrap_or_else(|| model.mesh_file());
        if !file.ends_with(".msh") {
            file.push_str(".msh");
        }
        let Ok(mesh) = index.read(&file).and_then(|b| Mesh::parse(&b)) else {
            continue;
        };
        let Some(c) = (0..mesh.chunk_count()).find(|&c| mesh.chunk_name(c).eq_ignore_ascii_case(&part.chunk)) else {
            continue;
        };
        let (Some(pos), Some(uv), Ok(indices)) = (
            mesh.floats(c, Usage::Position, 0),
            mesh.floats(c, Usage::TexCoord, 0),
            mesh.indices(c),
        ) else {
            continue;
        };
        for tri in indices.chunks_exact(3) {
            let ids = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            if ids.iter().any(|&i| i >= pos.len() || i >= uv.len()) {
                continue;
            }
            let [a, b, c] = ids.map(|i| mat.transform_point3(Vec3::from_slice(&pos[i])));
            let [u, v, w] = ids.map(|i| Vec2::from_slice(&uv[i]));
            let area = (b - a).cross(c - a).length() * 0.5;
            // Fixed stratification, including both halves of the unit square.
            const N: usize = 12;
            for i in 0..N {
                for j in 0..N {
                    let mut x = (i as f32 + 0.33) / N as f32;
                    let mut y = (j as f32 + 0.33) / N as f32;
                    if x + y > 1. {
                        x = 1. - x;
                        y = 1. - y;
                    }
                    let at = a + (b - a) * x + (c - a) * y;
                    let patch = area / (N * N) as f32;
                    if !at.is_finite() || !patch.is_finite() || patch <= 0. {
                        continue;
                    }
                    // Keep disconnected fixtures separate, even on a single mesh.
                    let key = (at / 4.).round().as_ivec3().to_array();
                    let sum = cells.entry(key).or_default();
                    if let Some(pic) = &pic {
                        sum.sample(pic, u + (v - u) * x + (w - u) * y, at, patch);
                    } else {
                        // Animated lava has no static emission mask. Integrate
                        // a time-averaged warm source above the surface.
                        let weight = 0.08 * patch;
                        sum.rgb += Vec3::new(1., 0.16, 0.018) * weight;
                        sum.weight += weight;
                        let centre = at + Vec3::Z * 0.20;
                        sum.moment += centre * weight;
                        sum.second += centre * centre * weight;
                        sum.area += patch;
                    }
                }
            }
        }
    }
    let mut active: Vec<_> = cells.values().filter(|f| f.weight >= 0.001).collect();
    active.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    let mut result = Vec::new();
    active.truncate(16);
    for (i, flux) in active.iter().enumerate() {
        flux.emit(&mut result, 16 - (active.len() - i - 1));
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn extended_patch_preserves_energy_and_centroid() {
        let flux = Flux {
            rgb: Vec3::ONE,
            moment: Vec3::Y,
            weight: 1.,
            area: 2.,
            second: Vec3::new(1., 1., 0.),
        };
        let mut lights = Vec::new();
        flux.emit(&mut lights, 2);
        let single = flux.light().unwrap();
        assert_eq!(lights.len(), 2);
        assert_eq!(lights[0].color + lights[1].color, single.color);
        assert_eq!((lights[0].position + lights[1].position) * 0.5, single.position);
        assert_eq!(lights[1].position - lights[0].position, 2. * Vec3::X);
        lights.clear();
        flux.emit(&mut lights, 1);
        assert_eq!(lights.len(), 1);
    }
    #[test]
    fn only_emitting_texels_move_the_light() {
        let image = Picture {
            width: 2,
            height: 1,
            rgba: vec![2, 1, 0, 255, 240, 90, 25, 255],
        };
        let mut f = Flux::default();
        f.sample(&image, Vec2::ZERO, Vec3::ZERO, 1.);
        assert!(f.light().is_none());
        f.sample(&image, Vec2::new(-0.25, 0.), Vec3::X, 1.);
        let l = f.light().unwrap();
        assert!(l.position.distance(Vec3::X) < 0.0001 && l.color.x > l.color.y && l.color.y > l.color.z);
    }
}
