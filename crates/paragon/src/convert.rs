//! The game's textures turned into Bevy's conventions, for the enhanced path's
//! StandardMaterial: the game's material inputs mean the same things there, laid
//! out as Bevy expects, so the path needs no shader of its own.
//!
//! - A normal map: the game keeps x in alpha and y in green (Static1.psh's
//!   `r1.xy = r1.wy * 2 - 1`); core's `dds::Normals` decodes it to x, y, z in
//!   red, green and blue, which is Bevy's tangent-space layout, the game's
//!   binormal being Bevy's bitangent (both cross(normal, tangent) times the
//!   tangent's w).
//! - A specular mask: its alpha is a Blinn-Phong exponent (alpha * 255 + 1) and
//!   its colour scales the highlight. The exponent becomes GGX roughness by the
//!   usual match of the two lobes, alpha = sqrt(2 / (n + 2)), perceptual
//!   roughness its square root, in the green of a metallic-roughness map (blue,
//!   metalness, 0 until materials are classified); the colour becomes the
//!   specular tint.
//!
//! The pictures are kept uncompressed with a box-filtered mip chain. Compressing
//! them again (BC5, BC7) and keeping them on disk, through Bevy's asset processor,
//! is a later step: memory, not looks.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use daolib_sys::Picture;

/// Halves a picture, each pixel the average of four (or two, along a side of one pixel).
fn halve(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let mut out = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let mut sum = 0u32;
                let mut n = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((x * 2 + dx).min(width - 1), (y * 2 + dy).min(height - 1));
                    sum += u32::from(rgba[((sy * width + sx) * 4 + c) as usize]);
                    n += 1;
                }
                out[((y * w + x) * 4 + c) as usize] = ((sum + n / 2) / n) as u8;
            }
        }
    }
    (w, h, out)
}

/// A picture and its halvings down to a pixel, as one Bevy image of that many mips. `fix` is
/// applied to each halving (a normal map's vectors made length 1 again).
fn with_mips(picture: &Picture, format: TextureFormat, fix: impl Fn(&mut [u8])) -> Image {
    let (mut w, mut h) = (picture.width, picture.height);
    let mut level = picture.rgba.clone();
    let mut data = level.clone();
    let mut mips = 1;
    while w > 1 || h > 1 {
        let (nw, nh, mut next) = halve(w, h, &level);
        fix(&mut next);
        data.extend_from_slice(&next);
        (w, h, level) = (nw, nh, next);
        mips += 1;
    }
    // Image::new checks the data against one level; the chain is set whole.
    let mut image = Image::new_uninit(
        Extent3d {
            width: picture.width,
            height: picture.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.data = Some(data);
    image.texture_descriptor.mip_level_count = mips;
    // The game's textures tile; Bevy's default sampler clamps.
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

fn renormalise(rgba: &mut [u8]) {
    for px in rgba.as_chunks_mut::<4>().0 {
        let v = Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 127.5 - Vec3::ONE;
        let v = v.normalize_or(Vec3::Z);
        px[0] = ((v.x + 1.0) * 127.5).round() as u8;
        px[1] = ((v.y + 1.0) * 127.5).round() as u8;
        px[2] = ((v.z + 1.0) * 127.5).round() as u8;
    }
}

/// A game normal map's DDS as a Bevy tangent-space normal map.
pub fn normal_map(dds: &[u8]) -> daolib_sys::Result<Image> {
    let picture = Picture::decode(dds, true)?;
    Ok(with_mips(&picture, TextureFormat::Rgba8Unorm, renormalise))
}

/// A game specular mask's DDS as Bevy's metallic-roughness map and specular tint.
pub fn specular(dds: &[u8]) -> daolib_sys::Result<(Image, Image)> {
    let mask = Picture::decode(dds, false)?;
    let mut roughness = mask.clone();
    let mut tint = mask.clone();
    for (r, t) in roughness
        .rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(tint.rgba.as_chunks_mut::<4>().0)
    {
        let exponent = f32::from(r[3]) + 1.0; // alpha * 255 + 1
        let perceptual = (2.0 / (exponent + 2.0)).sqrt().sqrt().clamp(0.089, 1.0);
        r[0] = 255; // unused (occlusion is a texture of its own)
        r[1] = (perceptual * 255.0).round() as u8;
        r[2] = 0; // metalness
        r[3] = 255;
        t[3] = 255;
    }
    Ok((
        with_mips(&roughness, TextureFormat::Rgba8Unorm, |_| {}),
        with_mips(&tint, TextureFormat::Rgba8UnormSrgb, |_| {}),
    ))
}
