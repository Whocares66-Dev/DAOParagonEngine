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
use daolib_sys::{Element, Gff4, Picture};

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
pub fn with_mips(picture: &Picture, format: TextureFormat, fix: impl Fn(&mut [u8])) -> Image {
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

/// A tint (`.tnt`, GFF4 in tints.erf) as the material's mml_vTintMaskColours, in the order the
/// game's tint loader (0x00749600) fills it (lib-agent, 2026-10-17): [0] DiffuseOpacity,
/// [1] SpecularOpacity, [2] DiffuseR, [3] DiffuseG, [4] DiffuseB, [5] DiffuseA, [6] SpecularR,
/// [7] SpecularG, [8] SpecularB, [9] SpecularA; an entry the file lacks 0 for the opacities and 1
/// for the colours. The file's fields are labels 14000 to 14009, DiffuseR to SpecularA and then
/// the two opacities. Read through the shim's generic GFF4 access, a stopgap until core's
/// resolver gives tints.
pub fn tint(tnt: &[u8]) -> daolib_sys::Result<[Vec4; 10]> {
    let file = Gff4::parse(tnt)?;
    let field = |label: u32, fallback: f32| {
        let v = file.floats(&[], label);
        if v.len() >= 4 {
            Vec4::new(v[0], v[1], v[2], v[3])
        } else {
            Vec4::splat(fallback)
        }
    };
    let _ = Element::U8; // the generic access's list types are not needed for a tint
    Ok([
        field(14008, 0.0),
        field(14009, 0.0),
        field(14000, 1.0),
        field(14001, 1.0),
        field(14002, 1.0),
        field(14003, 1.0),
        field(14004, 1.0),
        field(14005, 1.0),
        field(14006, 1.0),
        field(14007, 1.0),
    ])
}

/// The hair cards' colour baked from their packed texture and a tint, as HairAlpha's pixel
/// shader (hair0.psh, elgara-agent's decompilation) colours them: C[2] x green + C[4] x noise +
/// C[6] x (1 - green), the noise taken at its mean, 0.5 (the game samples its noise texture at
/// the coordinates times mml_vHairParameters.w); the alpha is the texture's blue. In the game's
/// gamma space, kept as sRGB.
pub fn tinted_hair(packed: &[u8], tint: &[Vec4; 10]) -> daolib_sys::Result<Image> {
    let mut picture = Picture::decode(packed, false)?;
    let (c2, c4, c6) = (tint[2].truncate(), tint[4].truncate(), tint[6].truncate());
    for px in picture.rgba.as_chunks_mut::<4>().0 {
        let green = f32::from(px[1]) / 255.0;
        let colour = (c2 * green + c4 * 0.5 + c6 * (1.0 - green)).clamp(Vec3::ZERO, Vec3::ONE) * 255.0;
        let alpha = px[2];
        *px = [
            colour.x.round() as u8,
            colour.y.round() as u8,
            colour.z.round() as u8,
            alpha,
        ];
    }
    Ok(with_mips(&picture, TextureFormat::Rgba8UnormSrgb, |_| {}))
}

/// A face-shader surface's colour (the head's skin, the hair's base) baked from its diffuse
/// texture, its tint mask and a tint, in the manner of Face's pixel shader (face0.psh): the mask's
/// red, green and blue times the diffuse opacity weigh C[2], C[4] and C[6], and their sum is how
/// much the texture takes of that colour. An approximation for the stand-in material: the
/// shader's stubble, age, tattoo and emotion layers wait for the face family's port.
pub fn tinted_face(diffuse: &[u8], mask: &[u8], tint: &[Vec4; 10]) -> daolib_sys::Result<Image> {
    let mut picture = Picture::decode(diffuse, false)?;
    let mask = Picture::decode(mask, false)?;
    let (c2, c4, c6, opacity) = (
        tint[2].truncate(),
        tint[4].truncate(),
        tint[6].truncate(),
        tint[0].truncate(),
    );
    let same = mask.width == picture.width && mask.height == picture.height;
    for (i, px) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let m = if same {
            let at = i * 4;
            Vec3::new(
                f32::from(mask.rgba[at]),
                f32::from(mask.rgba[at + 1]),
                f32::from(mask.rgba[at + 2]),
            ) / 255.0
        } else {
            Vec3::X
        };
        let w = m * opacity;
        let cover = (w.x + w.y + w.z).clamp(0.0, 1.0);
        let colour = c2 * w.x + c4 * w.y + c6 * w.z;
        let colour = if cover > 1e-4 {
            colour / (w.x + w.y + w.z)
        } else {
            Vec3::ONE
        };
        let base = Vec3::new(f32::from(px[0]), f32::from(px[1]), f32::from(px[2])) / 255.0;
        let out = base.lerp(base * colour, cover).clamp(Vec3::ZERO, Vec3::ONE) * 255.0;
        *px = [out.x.round() as u8, out.y.round() as u8, out.z.round() as u8, px[3]];
    }
    Ok(with_mips(&picture, TextureFormat::Rgba8UnormSrgb, |_| {}))
}
