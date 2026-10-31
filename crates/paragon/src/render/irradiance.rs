//! What lights the figures, as one of Bevy's irradiance volumes, which lights only what has no
//! lightmap: the characters and creatures. The game lights a figure (elgara-agent's dev/NOTES.md,
//! read from the light manager) from the nearest probe of its room, with no blending (Prop1.vsh's
//! g_mLightParams, as the vanilla path's prop port does), and from the area's three fills, lights
//! far off that light figures alone; the level's lamps never light figures. Bevy's volume is a
//! grid of ambient cubes, one colour for each of the six directions of Bevy's world axes (the
//! shader takes the normal in world space), so the grid is laid out in Bevy's space, not under
//! the level's root. Each voxel side is the nearest probe's n^T M n for that direction in the game's
//! space, plus each fill's colour by the level shader's falloff (cos^2 of a quarter turn times the
//! distance over the reach) times the side's N.L, the sum turned linear from the game's gamma
//! space. The probe nearest the voxel stands for the figure's room's (rooms are not told apart
//! yet), the voxels' blending softening the switch the game makes in a frame.
//!
//! Bevy's packing (bevy_pbr light_probe/irradiance_volume.wesl at 0.20): a grid of (x, y, z) is a
//! 3D texture of (x, 2y, 3z); a side of X is in the first z third, Y the second, Z the third, a
//! positive side in the lower y half, a negative one in the upper.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

/// The spacing of the grid, metres; a side of it no longer than `MOST` voxels.
const SPACING: f32 = 1.5;
const MOST: u32 = 96;

/// n^T M n of a probe's three matrices (rows of red's, then green's, then blue's) for a direction
/// in the game's space, n = (direction, 1); none below 0.
fn evaluate(irradiance: &[f32; 48], n: Vec3) -> Vec3 {
    let n = n.extend(1.0);
    let channel = |first: usize| {
        let m = |row: usize| Vec4::from_slice(&irradiance[(first + row) * 4..][..4]);
        (n.x * m(0) + n.y * m(1) + n.z * m(2) + m(3)).dot(n).max(0.0)
    };
    Vec3::new(channel(0), channel(4), channel(8))
}

/// The game's sRGB: what its gamma-space sum meant, linear.
fn gamma_to_linear(c: Vec3) -> Vec3 {
    let f = |c: f32| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    Vec3::new(f(c.x), f(c.y), f(c.z))
}

/// A colour as RGB9E5: three 9-bit mantissas and a shared 5-bit exponent.
fn rgb9e5(c: Vec3) -> u32 {
    const MANTISSA: i32 = 9;
    const BIAS: i32 = 15;
    let c = c.clamp(Vec3::ZERO, Vec3::splat(65408.0));
    let most = c.max_element();
    if most <= 0.0 {
        return 0;
    }
    let mut exponent = (most.log2().floor() as i32).max(-BIAS - 1) + 1 + BIAS;
    let mut scale = 2f32.powi(exponent - BIAS - MANTISSA);
    if (most / scale + 0.5).floor() as u32 == 1 << MANTISSA {
        scale *= 2.0;
        exponent += 1;
    }
    let m = |v: f32| ((v / scale + 0.5).floor() as u32).min(511);
    m(c.x) | (m(c.y) << 9) | (m(c.z) << 18) | ((exponent.clamp(0, 31) as u32) << 27)
}

/// The volume over `min` to `max` (Bevy's space) from the probes (`at` in the game's space): its
/// texture, and its transform, the unit cube scaled and moved over the box.
/// `fills` are (place, colour, reach), in the game's space.
pub fn volume<'a>(
    probes: impl Iterator<Item = (Vec3, &'a [f32; 48])>,
    fills: &[(Vec3, Vec3, f32)],
    min: Vec3,
    max: Vec3,
) -> Option<(Image, Transform)> {
    // In Bevy's space: game (x, y, z) is Bevy (x, z, -y).
    let probes: Vec<(Vec3, &[f32; 48])> = probes.map(|(at, m)| (Vec3::new(at.x, at.z, -at.y), m)).collect();
    if probes.is_empty() {
        return None;
    }
    let size = (max - min).max(Vec3::splat(SPACING));
    let count = (size / SPACING).ceil().as_uvec3().clamp(UVec3::ONE, UVec3::splat(MOST));
    // The six sides as Bevy's axes, each with its direction in the game's space.
    let sides = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| {
        let game = |d: Vec3| Vec3::new(d.x, -d.z, d.y);
        (game(axis), game(-axis))
    });
    let (w, h) = (count.x as usize, count.y as usize);
    // One z of the grid, for each of the three axes: 2h rows of w texels (a positive side in the lower half, a negative
    // one in the upper). The z are independent, so threads each take some.
    let plane = |z: u32| -> Option<[Vec<u32>; 3]> {
        let mut planes = [vec![0u32; w * 2 * h], vec![0u32; w * 2 * h], vec![0u32; w * 2 * h]];
        for y in 0..count.y {
            for x in 0..count.x {
                let centre = min + (UVec3::new(x, y, z).as_vec3() + 0.5) / count.as_vec3() * size;
                let (_, probe) = probes
                    .iter()
                    .min_by(|a, b| a.0.distance_squared(centre).total_cmp(&b.0.distance_squared(centre)))?;
                // The voxel's centre in the game's space, for the fills' directions and falloff.
                let here = Vec3::new(centre.x, -centre.z, centre.y);
                let light = |n: Vec3| {
                    let mut sum = evaluate(probe, n);
                    for &(at, colour, reach) in fills {
                        let to = at - here;
                        let distance = to.length().max(0.001);
                        let falloff = (std::f32::consts::FRAC_PI_2 * (distance / reach).min(1.0))
                            .cos()
                            .powi(2);
                        sum += colour * falloff * n.dot(to / distance).max(0.0);
                    }
                    gamma_to_linear(sum)
                };
                for (axis, (positive, negative)) in sides.iter().enumerate() {
                    for (half, n) in [(0, positive), (1, negative)] {
                        planes[axis][(y as usize + half * h) * w + x as usize] = rgb9e5(light(*n));
                    }
                }
            }
        }
        Some(planes)
    };
    let zs: Vec<u32> = (0..count.z).collect();
    let threads = std::thread::available_parallelism()
        .map_or(4, |n| n.get())
        .clamp(1, zs.len());
    let planes: Vec<Option<[Vec<u32>; 3]>> = std::thread::scope(|scope| {
        let workers: Vec<_> = zs
            .chunks(zs.len().div_ceil(threads))
            .map(|chunk| scope.spawn(|| chunk.iter().map(|&z| plane(z)).collect::<Vec<_>>()))
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap_or_default())
            .collect()
    });
    let mut texels = vec![0u32; w * 2 * h * 3 * count.z as usize];
    for (z, planes) in planes.into_iter().enumerate() {
        for (axis, plane) in planes?.into_iter().enumerate() {
            let p = z + axis * count.z as usize;
            texels[p * 2 * h * w..][..2 * h * w].copy_from_slice(&plane);
        }
    }
    let mut image = Image::new(
        Extent3d {
            width: count.x,
            height: count.y * 2,
            depth_or_array_layers: count.z * 3,
        },
        TextureDimension::D3,
        texels.iter().flat_map(|t| t.to_le_bytes()).collect(),
        TextureFormat::Rgb9e5Ufloat,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        address_mode_w: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    Some((image, Transform::from_translation((min + max) / 2.0).with_scale(size)))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The grid as it was first written, a voxel at a time on one thread, as texels.
    fn plainly(probes: &[(Vec3, [f32; 48])], fills: &[(Vec3, Vec3, f32)], min: Vec3, max: Vec3) -> Vec<u32> {
        let probes: Vec<(Vec3, &[f32; 48])> = probes.iter().map(|(at, m)| (Vec3::new(at.x, at.z, -at.y), m)).collect();
        let size = (max - min).max(Vec3::splat(SPACING));
        let count = (size / SPACING).ceil().as_uvec3().clamp(UVec3::ONE, UVec3::splat(MOST));
        let sides = [Vec3::X, Vec3::Y, Vec3::Z].map(|axis| {
            let game = |d: Vec3| Vec3::new(d.x, -d.z, d.y);
            (game(axis), game(-axis))
        });
        let (w, h) = (count.x as usize, count.y as usize);
        let mut texels = vec![0u32; w * 2 * h * 3 * count.z as usize];
        for z in 0..count.z {
            for y in 0..count.y {
                for x in 0..count.x {
                    let centre = min + (UVec3::new(x, y, z).as_vec3() + 0.5) / count.as_vec3() * size;
                    let (_, probe) = probes
                        .iter()
                        .min_by(|a, b| a.0.distance_squared(centre).total_cmp(&b.0.distance_squared(centre)))
                        .unwrap();
                    let here = Vec3::new(centre.x, -centre.z, centre.y);
                    let light = |n: Vec3| {
                        let mut sum = evaluate(probe, n);
                        for &(at, colour, reach) in fills {
                            let to = at - here;
                            let distance = to.length().max(0.001);
                            let falloff = (std::f32::consts::FRAC_PI_2 * (distance / reach).min(1.0))
                                .cos()
                                .powi(2);
                            sum += colour * falloff * n.dot(to / distance).max(0.0);
                        }
                        gamma_to_linear(sum)
                    };
                    for (axis, (positive, negative)) in sides.iter().enumerate() {
                        for (half, n) in [(0, positive), (1, negative)] {
                            let t = y as usize + half * h;
                            let p = z as usize + axis * count.z as usize;
                            texels[(p * 2 * h + t) * w + x as usize] = rgb9e5(light(*n));
                        }
                    }
                }
            }
        }
        texels
    }

    #[test]
    fn threads_make_the_grid_a_single_thread_made() {
        let mut seed = 7u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as f32 / (1u32 << 24) as f32
        };
        let probes: Vec<(Vec3, [f32; 48])> = (0..4)
            .map(|_| {
                let at = Vec3::new(next() * 20.0, next() * 20.0, next() * 6.0);
                (at, std::array::from_fn(|_| next() * 0.5))
            })
            .collect();
        let fills = [(Vec3::new(5.0, 5.0, 3.0), Vec3::new(0.3, 0.2, 0.1), 12.0)];
        let (min, max) = (Vec3::new(-2.0, -1.0, -20.0), Vec3::new(22.0, 7.0, 2.0));
        let (image, _) = volume(probes.iter().map(|(at, m)| (*at, m)), &fills, min, max).unwrap();
        let wanted: Vec<u8> = plainly(&probes, &fills, min, max)
            .iter()
            .flat_map(|t| t.to_le_bytes())
            .collect();
        assert_eq!(image.data.unwrap(), wanted);
    }
}
