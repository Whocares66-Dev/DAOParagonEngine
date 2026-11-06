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
use daolib_sys::{Gff4, Picture};

/// Halves a picture, each pixel the average of four (or two, along a side of one pixel), rounded to nearest.
fn halve(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
    let (w, h) = ((width / 2).max(1), (height / 2).max(1));
    let mut out = vec![0u8; (w * h * 4) as usize];
    let (width, height) = (width as usize, height as usize);
    for (y, row) in out.chunks_exact_mut(w as usize * 4).enumerate() {
        // The second row and column of a pair are the first again where the side is one pixel.
        let upper = &rgba[(y * 2).min(height - 1) * width * 4..][..width * 4];
        let lower = &rgba[(y * 2 + 1).min(height - 1) * width * 4..][..width * 4];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (left, right) = ((x * 2).min(width - 1) * 4, (x * 2 + 1).min(width - 1) * 4);
            for (c, out) in pixel.iter_mut().enumerate() {
                let sum = u32::from(upper[left + c])
                    + u32::from(upper[right + c])
                    + u32::from(lower[left + c])
                    + u32::from(lower[right + c]);
                *out = ((sum + 2) / 4) as u8;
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

/// A tint (`.tnt`, GFF4 in tints.erf) as the material's mml_vTintMaskColours: the two opacities,
/// then a diffuse and a specular colour for each of the tint mask's channels, red, green, blue and
/// alpha. The file's labels are 14000 to 14002 the diffuse red, green and blue, 14003 to 14005 the
/// specular's, 14006 and 14007 alpha's diffuse and specular, 14008 and 14009 the diffuse and
/// specular opacity; the order is the one Alistair's morph holds t3_har_dbl in, baked by the
/// toolset, value for value. An entry the file lacks is 0 for the opacities, 1 for the colours.
/// The exe's TintFile::Load (0x00749600) reads the same ten labels with the same defaults.
/// Read through the shim's generic GFF4 access, a stopgap until core's resolver gives tints.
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
    Ok([14008, 14009, 14000, 14003, 14001, 14004, 14002, 14005, 14006, 14007]
        .map(|label| field(label, if label >= 14008 { 0.0 } else { 1.0 })))
}

/// A material's mml_vTintMaskColours from a morph's list: a list of eight (the lashes', the hair
/// cards', the beards') has no alpha pair, which stays 1.
pub fn tint_of(values: &[[f32; 4]]) -> [Vec4; 10] {
    std::array::from_fn(|i| values.get(i).map_or(Vec4::ONE, |v| Vec4::from_array(*v)))
}

/// The hair cards' colour baked from their packed texture and a tint, as HairAlpha's pixel
/// shader (hair0.psh, elgara-agent's decompilation) colours them: C[2] x green + C[4] x noise +
/// C[6] x (1 - green), red's, green's and blue's diffuse, the noise taken at its mean, 0.5 (the
/// game samples its noise texture at the coordinates times mml_vHairParameters.w); the alpha is
/// the texture's blue. In the game's gamma space, kept as sRGB.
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

/// An eye's colour baked as Eye0.psh makes it before lighting (elgara-agent's decompilation): the
/// tint mask's red, green and blue times the diffuse opacity weigh C[2], C[4] and C[6], and their
/// sum is how far the diffuse texture goes to that colour (the iris). The alpha stays the
/// texture's (the cornea's highlight is scaled by it in the game). The enhanced path's stand-in: the vanilla path
/// draws Eye0.psh's own port (`dao_character.wesl`'s `eye`).
pub fn tinted_eye(diffuse: &[u8], mask: &[u8], tint: &[Vec4; 10]) -> daolib_sys::Result<Image> {
    let mut picture = Picture::decode(diffuse, false)?;
    let mask = Picture::decode(mask, false)?;
    let (width, height) = (picture.width as f32, picture.height as f32);
    for (i, px) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (u, v) = (
            ((i as u32 % picture.width) as f32 + 0.5) / width,
            ((i as u32 / picture.width) as f32 + 0.5) / height,
        );
        let w = texel(&mask, u, v).truncate() * tint[0].truncate();
        let iris = tint[2].truncate() * w.x + tint[4].truncate() * w.y + tint[6].truncate() * w.z;
        let base = Vec3::new(f32::from(px[0]), f32::from(px[1]), f32::from(px[2])) / 255.0;
        let out = base
            .lerp(iris, (w.x + w.y + w.z).clamp(0.0, 1.0))
            .clamp(Vec3::ZERO, Vec3::ONE)
            * 255.0;
        *px = [out.x.round() as u8, out.y.round() as u8, out.z.round() as u8, px[3]];
    }
    Ok(with_mips(&picture, TextureFormat::Rgba8UnormSrgb, |_| {}))
}

/// What Face's pixel shader colours a surface with besides its textures: the tint, and the morph's
/// facial hair colour, facial hair weights (g_vFacialHairWeights: the first where the second emotion
/// mask's colour covers the surface, the brows, the second elsewhere) and the diffuse's age weights
/// (mml_fAgeBlendWeight[0] and [1] against the two emotion masks, [2].w everywhere; [3] to [5] the same for the
/// age normal map, which the character shader blends).
#[derive(Clone, Debug)]
pub struct FaceLook {
    pub tint: [Vec4; 10],
    pub facial_hair_colour: Vec3,
    pub facial_hair_weights: [Vec4; 2],
    pub age: [Vec4; 6],
    /// `mml_vTattooParameters`: the first the intensity of each of the tattoo mask's channels (red, green, blue, alpha),
    /// the next four those channels' colours (ApplyTattooTintParameters 0x006AB170 fills them from the tattoo tint file).
    /// All zero for none.
    pub tattoo: [Vec4; 5],
}

/// Face0.psh's tattoo over the skin (face0.psh.asm lines 165-174, `smpTattooMask` s5, `mml_vTattooParameters` c28 to
/// c32): the mask's texel times the intensities, `t`; the tattoo's colour the channels' colours weighed by `t`, and its
/// share `sat(t.x + t.y + t.z + t.w)`; the skin `colour` goes to `colour * tattoo colour` by that share.
pub fn tattooed(colour: Vec3, mask: Vec4, tattoo: &[Vec4; 5]) -> Vec3 {
    let t = mask * tattoo[0];
    let share = (t.x + t.y + t.z + t.w).clamp(0.0, 1.0);
    let ink = tattoo[2].truncate() * t.y
        + tattoo[1].truncate() * t.x
        + tattoo[3].truncate() * t.z
        + tattoo[4].truncate() * t.w;
    colour + (ink * colour - colour) * share
}

/// A picture's texel nearest a coordinate, 0 to 1, as a colour 0 to 1.
fn texel(picture: &Picture, u: f32, v: f32) -> Vec4 {
    let x = ((u * picture.width as f32) as u32).min(picture.width - 1);
    let y = ((v * picture.height as f32) as u32).min(picture.height - 1);
    let at = ((y * picture.width + x) * 4) as usize;
    Vec4::from_array(std::array::from_fn(|i| f32::from(picture.rgba[at + i]) / 255.0))
}

/// The textures a Face-shader surface is baked from, as their files' bytes: the diffuse and tint mask, and where the
/// material has them the age diffuse, the brow and stubble texture and the two emotion masks (black where it has none,
/// as Face.mat's defaults are).
pub struct FaceTextures<'a> {
    pub diffuse: &'a [u8],
    pub mask: &'a [u8],
    pub age: Option<&'a [u8]>,
    pub stubble: Option<&'a [u8]>,
    pub emotions: [Option<&'a [u8]>; 2],
    /// `mml_tTattooMask`: none where the head has no tattoo mask.
    pub tattoo: Option<&'a [u8]>,
}

/// A Face-shader surface's colour (the head's skin, the scalp's hair) baked as Face's pixel shader (face0.psh, lines
/// 100-153 of its listing) makes it before lighting, the tattoo as [`tattooed`] (DAOElgaraShaders tools/shader_hlsl.py's
/// listing of the game's shaders.erf face0.psh): the diffuse blended to the age diffuse by the
/// age weight, min(1, mask0 . age[0] + mask1 . age[1] + age[2].w); times the skin's colour, 1 to C[8] by the tint
/// mask's alpha; to the facial hair colour by the stubble texture's weight, the brows' weights (the first) lerped to
/// the beard's (the second) by one less the second emotion mask's colour; and to the tint's colour, C[2], C[4] and
/// C[6] weighed by the mask's red, green and blue times the diffuse opacity, by their sum. The alpha is the highlight's
/// strength: the age-blended diffuse's alpha less the facial hair's share (`mad r1.x, r4.x, -r2.w, r2.w`).
pub fn tinted_face(textures: &FaceTextures, look: &FaceLook) -> daolib_sys::Result<Image> {
    let mut picture = Picture::decode(textures.diffuse, false)?;
    let mask = Picture::decode(textures.mask, false)?;
    let age = textures.age.and_then(|b| Picture::decode(b, false).ok());
    let stubble = textures.stubble.and_then(|b| Picture::decode(b, false).ok());
    let tattoo = textures.tattoo.and_then(|b| Picture::decode(b, false).ok());
    let emotions = textures
        .emotions
        .map(|e| e.and_then(|b| Picture::decode(b, false).ok()));
    let tint = &look.tint;
    let (width, height) = (picture.width as f32, picture.height as f32);
    for (i, px) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let (u, v) = (
            ((i as u32 % picture.width) as f32 + 0.5) / width,
            ((i as u32 / picture.width) as f32 + 0.5) / height,
        );
        let [m0, m1] = [0, 1].map(|e| emotions[e].as_ref().map_or(Vec4::ZERO, |p| texel(p, u, v)));
        let decal = Vec4::from_array(px.map(f32::from)) / 255.0;
        let aged = (m0.dot(look.age[0]) + m1.dot(look.age[1]) + look.age[2].w).min(1.0);
        let base = age.as_ref().map_or(decal, |a| decal.lerp(texel(a, u, v), aged));
        let m = texel(&mask, u, v);
        let skin = Vec3::ONE.lerp(tint[8].truncate(), m.w);
        let mut colour = base.truncate() * skin;
        if let Some(t) = &tattoo {
            colour = tattooed(colour, texel(t, u, v), &look.tattoo);
        }
        let mut hair = 0.0;
        if let Some(s) = &stubble {
            let s = texel(s, u, v);
            let brows = m1.truncate().dot(Vec3::ONE).clamp(0.0, 1.0);
            let [brow, beard] = look.facial_hair_weights.map(|w| s.dot(w));
            hair = (beard + (brow - beard) * brows).clamp(0.0, 1.0);
            colour = colour.lerp(look.facial_hair_colour, hair);
        }
        let w = m.truncate() * tint[0].truncate();
        let tinted = tint[2].truncate() * w.x + tint[4].truncate() * w.y + tint[6].truncate() * w.z;
        colour = colour.lerp(tinted, (w.x + w.y + w.z).clamp(0.0, 1.0));
        let out = colour.clamp(Vec3::ZERO, Vec3::ONE) * 255.0;
        let strength = (base.w * (1.0 - hair)).clamp(0.0, 1.0) * 255.0;
        *px = [
            out.x.round() as u8,
            out.y.round() as u8,
            out.z.round() as u8,
            strength.round() as u8,
        ];
    }
    Ok(with_mips(&picture, TextureFormat::Rgba8UnormSrgb, |_| {}))
}

/// A probe's reflection cube (core's dds::DecodeCube) as a cube image: six layers in Direct3D's
/// face order, which a cube view takes as it is (+X, -X, +Y, -Y, +Z, -Z), each with its pictures,
/// as stored: the character shader samples it in the game's gamma space, by a reflection in the
/// level's axes (z up), as the game's does (elgara-agent's notes, "Which way a cube lies").
pub fn cube_image(cube: &daolib_sys::Cube) -> Image {
    let pictures = cube.faces.iter().map(Vec::len).min().unwrap_or(0).max(1) as u32;
    let mut image = Image::new_uninit(
        Extent3d {
            width: cube.side.max(1),
            height: cube.side.max(1),
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = pictures;
    // Layer by layer, each layer's pictures largest first (Bevy's default order).
    image.data = Some(
        cube.faces
            .iter()
            .flat_map(|face| face.iter().take(pictures as usize).flatten().copied())
            .collect(),
    );
    image.texture_view_descriptor = Some(bevy::render::render_resource::TextureViewDescriptor {
        dimension: Some(bevy::render::render_resource::TextureViewDimension::Cube),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mipmap_filter: bevy::image::ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Face0.psh's tattoo: no intensity leaves the skin, a full green channel takes the second colour times the skin
    /// (`c30`), a half weight weighs the colour by a half and goes half way, and the share is capped at 1 where channels overlap.
    #[test]
    fn a_tattoo_darkens_the_skin_by_its_channel_colour() {
        let skin = Vec3::new(0.8, 0.6, 0.4);
        let ink = |c: Vec3| c.extend(1.0);
        let mut tattoo = [
            Vec4::ZERO,
            ink(Vec3::ONE),
            ink(Vec3::new(0.5, 0.0, 0.0)),
            ink(Vec3::ONE),
            ink(Vec3::ONE),
        ];
        assert_eq!(tattooed(skin, Vec4::ONE, &tattoo), skin);
        tattoo[0] = Vec4::ONE;
        let full = tattooed(skin, Vec4::new(0.0, 1.0, 0.0, 0.0), &tattoo);
        assert!((full - skin * Vec3::new(0.5, 0.0, 0.0)).abs().max_element() < 1e-6);
        let half = tattooed(skin, Vec4::new(0.0, 0.5, 0.0, 0.0), &tattoo);
        assert!((half - skin * Vec3::new(0.625, 0.5, 0.5)).abs().max_element() < 1e-6);
        let over = tattooed(skin, Vec4::ONE, &tattoo);
        let colour = tattoo[1].truncate() + tattoo[2].truncate() + tattoo[3].truncate() + tattoo[4].truncate();
        assert!((over - skin * colour).abs().max_element() < 1e-6);
    }

    /// The halving as it was first written, a pixel and a channel at a time.
    fn halve_plainly(width: u32, height: u32, rgba: &[u8]) -> (u32, u32, Vec<u8>) {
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

    #[test]
    fn halving_matches_the_plain_loop() {
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        };
        for (width, height) in [(8, 8), (7, 5), (1, 9), (9, 1), (1, 1), (2, 1), (16, 4), (3, 3)] {
            let rgba: Vec<u8> = (0..width * height * 4).map(|_| next()).collect();
            assert_eq!(
                halve(width, height, &rgba),
                halve_plainly(width, height, &rgba),
                "{width}x{height}"
            );
        }
    }
}
