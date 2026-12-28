//! The game's textures turned into Bevy images and baked: a picture with a box-filtered mip chain, the tints of the
//! game's tint files, and the faces', hair and eyes' tinted bakes.
//!
//! The pictures are kept uncompressed with a box-filtered mip chain. Compressing them again (BC5, BC7) and keeping them
//! on disk, through Bevy's asset processor, is a later step: memory, not looks.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use paragon_assets::Picture;
use paragon_formats::gff4;
use std::borrow::Cow;

/// The stored RGBA8 bytes are the same in both formats. The texture view decodes sRGB on sampling.
fn rgba8_format(srgb: bool) -> TextureFormat {
    if srgb {
        TextureFormat::Rgba8UnormSrgb
    } else {
        TextureFormat::Rgba8Unorm
    }
}

/// Decodes one 8-bit sRGB code value to linear light per IEC 61966-2-1.
fn srgb_to_linear_channel(byte: u8) -> f32 {
    let s = f32::from(byte) / 255.0;
    if s <= 0.04045 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn srgb_to_linear_lut() -> &'static [f32; 256] {
    static LUT: std::sync::OnceLock<[f32; 256]> = std::sync::OnceLock::new();
    LUT.get_or_init(|| std::array::from_fn(|i| srgb_to_linear_channel(i as u8)))
}

/// Encodes a linear-light value in `[0, 1]` to an 8-bit sRGB code value per IEC 61966-2-1.
fn linear_to_srgb_channel(linear: f32) -> u8 {
    let l = linear.clamp(0.0, 1.0);
    let s = if l <= 0.0031308 {
        l * 12.92
    } else {
        1.055 * l.powf(1.0 / 2.4) - 0.055
    };
    (s * 255.0).round() as u8
}

/// Returns up to three `(src_index, weight)` taps and their weight sum for output texel `out_idx`
/// when box-filtering `src` texels down to `dst = (src / 2).max(1)`.
///
/// For odd `src > 1`, polyphase coverage weights `(dst - i, dst, i + 1)` include the trailing edge
/// texel and conserve energy uniformly across every input texel.
#[inline]
fn coverage_taps(src: usize, dst: usize, out_idx: usize) -> ([(usize, u64); 3], usize, u64) {
    if src == 1 {
        ([(0, 1), (0, 0), (0, 0)], 1, 1)
    } else if src.is_multiple_of(2) {
        let base = out_idx * 2;
        ([(base, 1), (base + 1, 1), (0, 0)], 2, 2)
    } else {
        let base = out_idx * 2;
        let w0 = (dst - out_idx) as u64;
        let w1 = dst as u64;
        let w2 = (out_idx + 1) as u64;
        ([(base, w0), (base + 1, w1), (base + 2, w2)], 3, src as u64)
    }
}

/// Halves a picture using exact box-filter coverage weights. When `linear_mips` is true, RGB
/// channels are filtered in linear light while alpha remains linear.
fn halve(width: u32, height: u32, rgba: &[u8], out: &mut [u8], linear_mips: bool) {
    let (src_w, src_h) = (width as usize, height as usize);
    let (dst_w, dst_h) = ((src_w / 2).max(1), (src_h / 2).max(1));
    let lut = linear_mips.then(srgb_to_linear_lut);
    for (y, row) in out.chunks_exact_mut(dst_w * 4).enumerate() {
        let (ytaps, ycount, ytotal) = coverage_taps(src_h, dst_h, y);
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (xtaps, xcount, xtotal) = coverage_taps(src_w, dst_w, x);
            let total = xtotal * ytotal;
            if let Some(lut) = lut {
                let mut rgb = [0.0f32; 3];
                let mut alpha = 0u64;
                for &(sy, wy) in &ytaps[..ycount] {
                    let row_off = sy * src_w * 4;
                    for &(sx, wx) in &xtaps[..xcount] {
                        let w = wx * wy;
                        let wf = w as f32;
                        let idx = row_off + sx * 4;
                        rgb[0] += lut[usize::from(rgba[idx])] * wf;
                        rgb[1] += lut[usize::from(rgba[idx + 1])] * wf;
                        rgb[2] += lut[usize::from(rgba[idx + 2])] * wf;
                        alpha += u64::from(rgba[idx + 3]) * w;
                    }
                }
                let inv_total = 1.0 / (total as f32);
                pixel[0] = linear_to_srgb_channel(rgb[0] * inv_total);
                pixel[1] = linear_to_srgb_channel(rgb[1] * inv_total);
                pixel[2] = linear_to_srgb_channel(rgb[2] * inv_total);
                pixel[3] = ((alpha + total / 2) / total) as u8;
            } else {
                let mut sum = [0u64; 4];
                for &(sy, wy) in &ytaps[..ycount] {
                    let row_off = sy * src_w * 4;
                    for &(sx, wx) in &xtaps[..xcount] {
                        let w = wx * wy;
                        let idx = row_off + sx * 4;
                        for (c, acc) in sum.iter_mut().enumerate() {
                            *acc += u64::from(rgba[idx + c]) * w;
                        }
                    }
                }
                for (c, out_c) in pixel.iter_mut().enumerate() {
                    *out_c = ((sum[c] + total / 2) / total) as u8;
                }
            }
        }
    }
}

/// Minimum side kept when applying `mip_skip` to uncompressed 2D textures (matches the 4×4 BC block floor).
const MIN_MIP_SKIP_SIDE: u32 = 4;

/// A picture and its halvings down to a pixel, as one Bevy image of that many mips. `linear_mips`
/// chooses whether RGB channels are box-filtered in linear light independently of the GPU upload
/// `format` (so authored-space `Rgba8Unorm` textures can keep linear-light mip quality). `fix` is
/// applied to each halving (a normal map's vectors made length 1 again).
pub fn with_mips(picture: &Picture, format: TextureFormat, linear_mips: bool, fix: impl Fn(&mut [u8])) -> Image {
    with_mips_skipped(picture, format, linear_mips, 0, fix)
}

/// Like [`with_mips`], dropping up to `mip_skip` top mip levels (Medium = 1, Low = 2) while both
/// halved dimensions stay at least `4×4`.
pub fn with_mips_skipped(
    picture: &Picture,
    format: TextureFormat,
    linear_mips: bool,
    mip_skip: u32,
    fix: impl Fn(&mut [u8]),
) -> Image {
    mip_image_skipped(
        picture.width,
        picture.height,
        Cow::Borrowed(&picture.rgba),
        format,
        linear_mips,
        mip_skip,
        fix,
    )
}

/// Extra mip levels to drop so an uncompressed texture's longest side does not exceed `max_side`
/// (while respecting the [`MIN_MIP_SKIP_SIDE`] floor). `max_side == 0` disables the cap.
fn extra_mip_skip_for_max_side(width: u32, height: u32, max_side: u32) -> u32 {
    if max_side == 0 {
        return 0;
    }
    let mut side = width.max(height);
    let mut extra = 0;
    while side > max_side && side / 2 >= MIN_MIP_SKIP_SIDE {
        side /= 2;
        extra += 1;
    }
    extra
}

fn baked_face_image(picture: Picture, mip_skip: u32, max_side: u32) -> Image {
    let effective_skip = mip_skip.max(extra_mip_skip_for_max_side(picture.width, picture.height, max_side));
    mip_image_skipped(
        picture.width,
        picture.height,
        Cow::Owned(picture.rgba),
        TextureFormat::Rgba8Unorm,
        true,
        effective_skip,
        |_| {},
    )
}

fn mip_image_skipped(
    mut width: u32,
    mut height: u32,
    mut rgba: Cow<'_, [u8]>,
    format: TextureFormat,
    linear_mips: bool,
    mip_skip: u32,
    fix: impl Fn(&mut [u8]),
) -> Image {
    for _ in 0..mip_skip {
        let (nw, nh) = (width / 2, height / 2);
        if nw < MIN_MIP_SKIP_SIDE || nh < MIN_MIP_SKIP_SIDE {
            break;
        }
        let mut next = vec![0u8; nw as usize * nh as usize * 4];
        halve(width, height, &rgba, &mut next, linear_mips);
        fix(&mut next);
        width = nw;
        height = nh;
        rgba = Cow::Owned(next);
    }
    mip_image(width, height, rgba, format, linear_mips, fix)
}

fn mip_image(
    width: u32,
    height: u32,
    rgba: Cow<'_, [u8]>,
    format: TextureFormat,
    linear_mips: bool,
    fix: impl Fn(&mut [u8]),
) -> Image {
    let (mut w, mut h) = (width, height);
    let mut mip_bytes = 0;
    let mut mips = 1;
    while w > 1 || h > 1 {
        (w, h) = ((w / 2).max(1), (h / 2).max(1));
        mip_bytes += w as usize * h as usize * 4;
        mips += 1;
    }
    let mut data = match rgba {
        Cow::Borrowed(rgba) => {
            let mut data = Vec::with_capacity(rgba.len() + mip_bytes);
            data.extend_from_slice(rgba);
            data
        }
        Cow::Owned(mut rgba) => {
            rgba.reserve_exact(mip_bytes);
            rgba
        }
    };
    (w, h) = (width, height);
    let mut start = 0;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let end = data.len();
        data.resize(end + nw as usize * nh as usize * 4, 0);
        let (previous, next) = data.split_at_mut(end);
        halve(w, h, &previous[start..], next, linear_mips);
        fix(next);
        start = end;
        (w, h) = (nw, nh);
    }
    // Image::new checks the data against one level; the chain is set whole.
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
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

/// A tint (`.tnt`, GFF4 in tints.erf) as the material's mml_vTintMaskColours: the two opacities,
/// then a diffuse and a specular colour for each of the tint mask's channels, red, green, blue and
/// alpha. The file's labels are 14000 to 14002 the diffuse red, green and blue, 14003 to 14005 the
/// specular's, 14006 and 14007 alpha's diffuse and specular, 14008 and 14009 the diffuse and
/// specular opacity; the order is the one Alistair's morph holds t3_har_dbl in, baked by the
/// toolset, value for value. An entry the file lacks is 0 for the opacities, 1 for the colours.
/// The exe's TintFile::Load (0x00749600) reads the same ten labels with the same defaults.
pub fn tint(tnt: &[u8]) -> paragon_assets::Result<[Vec4; 10]> {
    let file = gff4::File::parse(tnt).map_err(|e| paragon_assets::Error(e.to_string()))?;
    let root = file.root();
    let field = |label: u32, fallback: f32| {
        root.and_then(|r| r.floats(label))
            .filter(|v| v.len() >= 4)
            .map_or(Vec4::splat(fallback), |v| Vec4::new(v[0], v[1], v[2], v[3]))
    };
    Ok(TINT_LABELS.map(|label| field(label, if label >= 14008 { 0.0 } else { 1.0 })))
}

/// The tint file's label behind each of [`tint`]'s ten vectors, in its order.
pub const TINT_LABELS: [u32; 10] = [14008, 14009, 14000, 14003, 14001, 14004, 14002, 14005, 14006, 14007];

/// The vector of a tint read by [`tint`] that the file's `label` gave; `None` for a label not among [`TINT_LABELS`].
pub fn tint_label(tint: &[Vec4; 10], label: u32) -> Option<Vec4> {
    TINT_LABELS.iter().position(|&l| l == label).map(|i| tint[i])
}

/// A material's mml_vTintMaskColours from a morph's list: a list of eight (the lashes', the hair
/// cards', the beards') has no alpha pair, which stays 1.
pub fn tint_of(values: &[[f32; 4]]) -> [Vec4; 10] {
    std::array::from_fn(|i| values.get(i).map_or(Vec4::ONE, |v| Vec4::from_array(*v)))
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
    /// `mml_vTattooParameters`: the first the intensity of each of the tattoo mask's channels (red, green, blue,
    /// alpha), the next four those channels' colours (ApplyTattooTintParameters 0x006AB170 fills them from the tattoo
    /// tint file). All zero for none.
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
/// 100-153 of its listing) makes it before lighting, the tattoo as [`tattooed`] (DAOElgaraShaders
/// tools/shader_hlsl.py's listing of the game's shaders.erf face0.psh): the diffuse blended to the age diffuse by the
/// age weight, min(1, mask0 . age[0] + mask1 . age[1] + age[2].w); times the skin's colour, 1 to C[8] by the tint
/// mask's alpha; to the facial hair colour by the stubble texture's weight, the brows' weights (the first) lerped to
/// the beard's (the second) by one less the second emotion mask's colour; and to the tint's colour, C[2], C[4] and C[6]
/// weighed by the mask's red, green and blue times the diffuse opacity, by their sum. The alpha is the highlight's
/// strength: the age-blended diffuse's alpha less the facial hair's share (`mad r1.x, r4.x, -r2.w, r2.w`).
pub fn tinted_face(textures: &FaceTextures, look: &FaceLook) -> paragon_assets::Result<Image> {
    tinted_face_with_mip_skip(textures, look, 0, 0)
}

/// Like [`tinted_face`], dropping up to `mip_skip` top mip levels (Medium = 1, Low = 2) and capping
/// the uploaded uncompressed `Rgba8Unorm` face side to `max_side` (`0` = uncapped) so 2K/4K face
/// mods do not exhaust VRAM on 8 GiB GPUs (`#657`).
pub fn tinted_face_with_mip_skip(
    textures: &FaceTextures,
    look: &FaceLook,
    mip_skip: u32,
    max_side: u32,
) -> paragon_assets::Result<Image> {
    let mut picture = Picture::decode(textures.diffuse, false)?;
    let mask = Picture::decode(textures.mask, false)?;
    let age = textures.age.and_then(|b| Picture::decode(b, false).ok());
    let stubble = textures.stubble.and_then(|b| Picture::decode(b, false).ok());
    let tattoo = textures.tattoo.and_then(|b| Picture::decode(b, false).ok());
    let emotions = textures
        .emotions
        .map(|e| e.and_then(|b| Picture::decode(b, false).ok()));
    let layers = FaceLayers {
        mask,
        age,
        stubble,
        tattoo,
        emotions,
    };
    bake_face(&mut picture, &layers, look);
    drop(layers);
    Ok(baked_face_image(picture, mip_skip, max_side))
}

struct FaceLayers {
    mask: Picture,
    age: Option<Picture>,
    stubble: Option<Picture>,
    tattoo: Option<Picture>,
    emotions: [Option<Picture>; 2],
}

fn bake_face(picture: &mut Picture, layers: &FaceLayers, look: &FaceLook) {
    let FaceLayers {
        mask,
        age,
        stubble,
        tattoo,
        emotions,
    } = layers;
    let tint = &look.tint;
    let (width, height) = (picture.width as f32, picture.height as f32);
    for (i, px) in picture.rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let sample = |p: &Picture| {
            if p.width == picture.width && p.height == picture.height {
                Vec4::from_array(std::array::from_fn(|c| f32::from(p.rgba[i * 4 + c]) / 255.0))
            } else {
                let (u, v) = (
                    ((i as u32 % picture.width) as f32 + 0.5) / width,
                    ((i as u32 / picture.width) as f32 + 0.5) / height,
                );
                texel(p, u, v)
            }
        };
        let [m0, m1] = [0, 1].map(|e| emotions[e].as_ref().map_or(Vec4::ZERO, sample));
        let decal = Vec4::from_array(px.map(f32::from)) / 255.0;
        let aged = (m0.dot(look.age[0]) + m1.dot(look.age[1]) + look.age[2].w).min(1.0);
        let base = age.as_ref().map_or(decal, |a| decal.lerp(sample(a), aged));
        let m = sample(mask);
        let skin = Vec3::ONE.lerp(tint[8].truncate(), m.w);
        let mut colour = base.truncate() * skin;
        if let Some(t) = tattoo {
            colour = tattooed(colour, sample(t), &look.tattoo);
        }
        let mut hair = 0.0;
        if let Some(s) = stubble {
            let s = sample(s);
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
}

/// A probe's reflection cube (core's dds::DecodeCube) as a cube image: six layers in Direct3D's
/// face order, which a cube view takes as it is (+X, -X, +Y, -Y, +Z, -Z), each with its pictures,
/// as stored. The format selects whether sampling decodes the RGB channels to linear light.
pub fn cube_image(cube: &paragon_assets::Cube, srgb: bool) -> Image {
    let pictures = cube.faces.iter().map(Vec::len).min().unwrap_or(0).max(1) as u32;
    let mut image = Image::new_uninit(
        Extent3d {
            width: cube.side.max(1),
            height: cube.side.max(1),
            depth_or_array_layers: 6,
        },
        TextureDimension::D2,
        rgba8_format(srgb),
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = pictures;
    // Layer by layer, each layer's pictures largest first (Bevy's default order).
    let capacity = cube
        .faces
        .iter()
        .flat_map(|face| face.iter().take(pictures as usize))
        .map(Vec::len)
        .sum();
    let mut data = Vec::with_capacity(capacity);
    for face in &cube.faces {
        for level in face.iter().take(pictures as usize) {
            data.extend_from_slice(level);
        }
    }
    image.data = Some(data);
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

/// A volume texture (`paragon_assets::Volume`) as a 3D Bevy image with its full mip chain, largest first.
pub fn volume_image(volume: &paragon_assets::Volume, srgb: bool) -> Image {
    let mips = volume.mips.len().max(1) as u32;
    let mut image = Image::new_uninit(
        Extent3d {
            width: volume.width.max(1),
            height: volume.height.max(1),
            depth_or_array_layers: volume.depth.max(1),
        },
        TextureDimension::D3,
        rgba8_format(srgb),
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = mips;
    let capacity = volume.mips.iter().map(Vec::len).sum();
    let mut data = Vec::with_capacity(capacity);
    for level in &volume.mips {
        data.extend_from_slice(level);
    }
    image.data = Some(data);
    image.texture_view_descriptor = Some(bevy::render::render_resource::TextureViewDescriptor {
        dimension: Some(bevy::render::render_resource::TextureViewDimension::D3),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mipmap_filter: bevy::image::ImageFilterMode::Linear,
        ..ImageSamplerDescriptor::linear()
    });
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_sampling_format_preserves_face_and_mip_bytes() {
        let cube = paragon_assets::Cube {
            side: 2,
            faces: std::array::from_fn(|face| vec![vec![face as u8; 16], vec![face as u8 + 6; 4]]),
        };
        // Each D3D face owns five texels, including its 1x1 mip, before the next face begins.
        let expected = [
            0, 0, 0, 0, 6, 1, 1, 1, 1, 7, 2, 2, 2, 2, 8, 3, 3, 3, 3, 9, 4, 4, 4, 4, 10, 5, 5, 5, 5, 11,
        ]
        .map(|value| [value; 4]);
        for (srgb, format) in [
            (false, TextureFormat::Rgba8Unorm),
            (true, TextureFormat::Rgba8UnormSrgb),
        ] {
            let image = cube_image(&cube, srgb);
            assert_eq!(image.texture_descriptor.format, format);
            assert_eq!(image.texture_descriptor.size.depth_or_array_layers, 6);
            assert_eq!(image.texture_descriptor.mip_level_count, 2);
            assert_eq!(image.data.as_deref(), Some(expected.as_flattened()));
            assert_eq!(
                image.texture_view_descriptor.unwrap().dimension,
                Some(bevy::render::render_resource::TextureViewDimension::Cube)
            );
        }
    }

    #[test]
    fn volume_image_preserves_dimensions_mips_and_format() {
        let volume = paragon_assets::Volume {
            width: 4,
            height: 2,
            depth: 2,
            mips: vec![vec![1u8; 4 * 2 * 2 * 4], vec![2u8; 2 * 4], vec![3u8; 4]],
        };
        let expected = [[1u8; 64].as_slice(), &[2; 8], &[3; 4]].concat();
        for (srgb, format) in [
            (false, TextureFormat::Rgba8Unorm),
            (true, TextureFormat::Rgba8UnormSrgb),
        ] {
            let image = volume_image(&volume, srgb);
            assert_eq!(image.texture_descriptor.dimension, TextureDimension::D3);
            assert_eq!(image.texture_descriptor.format, format);
            assert_eq!(
                image.texture_descriptor.size,
                Extent3d {
                    width: 4,
                    height: 2,
                    depth_or_array_layers: 2,
                }
            );
            assert_eq!(image.texture_descriptor.mip_level_count, 3);
            assert_eq!(image.data.as_deref(), Some(expected.as_slice()));
            assert_eq!(
                image.texture_view_descriptor.unwrap().dimension,
                Some(bevy::render::render_resource::TextureViewDimension::D3)
            );
        }
    }

    fn picture(width: u32, height: u32, seed: u32) -> Picture {
        let mut state = seed;
        Picture {
            width,
            height,
            rgba: (0..width * height * 4)
                .map(|_| {
                    state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                    (state >> 24) as u8
                })
                .collect(),
        }
    }

    #[test]
    fn mip_chains_match_separate_level_reference() {
        for format in [TextureFormat::Rgba8Unorm, TextureFormat::Rgba8UnormSrgb] {
            for linear_mips in [false, true] {
                for (width, height) in [(1, 1), (1, 17), (19, 1), (7, 5), (32, 16), (2, 2)] {
                    let picture = picture(width, height, 12345);
                    for correct in [false, true] {
                        let fix = |pixels: &mut [u8]| {
                            if correct {
                                // Make the next level depend on the corrected preceding level, including its alpha.
                                for pixel in pixels.as_chunks_mut::<4>().0 {
                                    pixel[0] = 255 - pixel[0];
                                    pixel[3] /= 2;
                                }
                            }
                        };
                        let mut expected = picture.rgba.clone();
                        let (mut w, mut h, mut level) = (width, height, picture.rgba.clone());
                        let mut count = 1;
                        while w > 1 || h > 1 {
                            let (nw, nh, mut next) = halve_reference(w, h, &level, linear_mips);
                            fix(&mut next);
                            expected.extend_from_slice(&next);
                            (w, h, level) = (nw, nh, next);
                            count += 1;
                        }
                        let actual = with_mips(&picture, format, linear_mips, fix);
                        assert_eq!(actual.texture_descriptor.format, format);
                        assert_eq!(actual.texture_descriptor.mip_level_count, count);
                        assert_eq!(
                            actual.data.unwrap(),
                            expected,
                            "{width}x{height}, format={format:?}, linear_mips={linear_mips}, corrected={correct}"
                        );
                        let actual = mip_image(
                            width,
                            height,
                            Cow::Owned(picture.rgba.clone()),
                            format,
                            linear_mips,
                            fix,
                        );
                        assert_eq!(actual.texture_descriptor.format, format);
                        assert_eq!(actual.texture_descriptor.mip_level_count, count);
                        let data = actual.data.unwrap();
                        assert_eq!(
                            data, expected,
                            "{width}x{height}, format={format:?}, linear_mips={linear_mips}, corrected={correct}"
                        );
                    }
                }
            }
        }
    }

    /// shaders.erf Face0.psh uses the mask's RGB for dye and alpha for skin. Age changes
    /// the base RGBA, tattoo modulates RGB, and full facial hair suppresses the highlight.
    #[test]
    fn face_layers_sample_the_pixel_centre_and_preserve_highlight_strength() {
        const OFF: [u8; 4] = [0; 4];
        const RED: [u8; 4] = [255, 0, 0, 0];
        const BASE: [u8; 4] = [80, 120, 160, 200];
        let mut tint = [Vec4::ONE; 10];
        tint[2] = Vec4::Y;
        tint[4] = Vec4::Z;
        tint[6] = Vec4::X;
        tint[8] = Vec4::splat(0.5);
        let look = FaceLook {
            tint,
            facial_hair_colour: Vec3::Y,
            facial_hair_weights: [Vec4::X, Vec4::Y],
            age: [Vec4::X, Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::ZERO, Vec4::ZERO],
            tattoo: [Vec4::ONE, Vec4::X, Vec4::ZERO, Vec4::ZERO, Vec4::ZERO],
        };
        // Four mask channels, age, tattoo, brow, beard, untouched skin.
        let mask = [
            RED,
            [0, 255, 0, 0],
            [0, 0, 255, 0],
            [0, 0, 0, 255],
            OFF,
            OFF,
            OFF,
            OFF,
            OFF,
        ];
        let mut expected = [
            [0, 255, 0, 200],
            [0, 0, 255, 200],
            [255, 0, 0, 200],
            [40, 60, 80, 200],
            BASE,
            BASE,
            BASE,
            BASE,
            BASE,
        ];
        for overlays in [false, true] {
            if overlays {
                expected[4..8].copy_from_slice(&[[30, 40, 50, 60], [80, 0, 0, 200], [0, 255, 0, 0], [0, 255, 0, 0]]);
            }
            for (width, height) in [(1, 1), (1, 17), (19, 1), (7, 5), (32, 16), (257, 3)] {
                let count = (width * height) as usize;
                for scale in [1, 3] {
                    // Only the centre of each enlarged block contains its sample.
                    let layer = |scale, pixels: &[[u8; 4]]| {
                        let mut image = picture(width * scale, height * scale, 99);
                        for i in 0..count {
                            let x = i as u32 % width * scale + scale / 2;
                            let y = i as u32 / width * scale + scale / 2;
                            let at = ((x + y * image.width) * 4) as usize;
                            image.rgba[at..at + 4].copy_from_slice(&pixels[i % pixels.len()]);
                        }
                        image
                    };
                    let layers = FaceLayers {
                        mask: layer(scale, &mask),
                        age: overlays.then(|| layer(scale, &[[30, 40, 50, 60]])),
                        stubble: overlays.then(|| layer(1, &[OFF, OFF, OFF, OFF, OFF, OFF, RED, [0, 255, 0, 0], OFF])),
                        tattoo: overlays.then(|| layer(scale, &[OFF, OFF, OFF, OFF, OFF, RED, OFF, OFF, OFF])),
                        emotions: [
                            overlays.then(|| layer(1, &[OFF, OFF, OFF, OFF, RED, OFF, OFF, OFF, OFF])),
                            overlays.then(|| layer(scale, &[OFF, OFF, OFF, OFF, OFF, OFF, RED, OFF, OFF])),
                        ],
                    };
                    let mut face = layer(1, &[BASE]);
                    bake_face(&mut face, &layers, &look);
                    for (i, pixel) in face.rgba.as_chunks::<4>().0.iter().enumerate() {
                        assert_eq!(
                            pixel,
                            &expected[i % 9],
                            "{width}x{height} pixel {i}, scale={scale}, overlays={overlays}"
                        );
                    }
                }
            }
        }
    }

    /// CAppearance::LoadTint (0x00749600) supplies the diffuse colours used in tattoo channel order
    /// (0x006AB170) and interleaved with specular colours by AnimBase::SetTintMaskColors (0x00A604A0).
    #[test]
    fn tint_file_supplies_the_face_and_tattoo_shader_colours() {
        use paragon_formats::gff4_writer::{FieldSpec, Writer};
        let mut file = Writer::new("TNT ", "V1.0");
        let labels = [14000, 14001, 14002, 14006];
        let root = file.root(
            "TINT",
            &labels.map(|label| FieldSpec::scalar(label, gff4::Type::Vector4)),
        );
        let colours = [Vec4::X, Vec4::Y, Vec4::Z, Vec4::W];
        for (label, colour) in labels.into_iter().zip(colours) {
            file.vector4(root, label, colour.to_array());
        }
        let values = tint(&file.save()).unwrap();
        assert_eq!(
            values,
            [
                Vec4::ZERO,
                Vec4::ZERO,
                Vec4::X,
                Vec4::ONE,
                Vec4::Y,
                Vec4::ONE,
                Vec4::Z,
                Vec4::ONE,
                Vec4::W,
                Vec4::ONE,
            ]
        );
        assert_eq!(labels.map(|label| tint_label(&values, label)), colours.map(Some));
        assert_eq!(tint_label(&values, 13999), None);
    }

    /// Face0.psh's tattoo: no intensity leaves the skin, a full green channel takes the second colour times the skin
    /// (`c30`), a half weight weighs the colour by a half and goes half way, and the share is capped at 1 where
    /// channels overlap.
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
        assert!((over - Vec3::new(2.8, 1.8, 1.2)).abs().max_element() < 1e-6);
    }

    /// Exact continuous-interval box-filter reference (area overlap of `[x*sw/dw, (x+1)*sw/dw]`).
    fn halve_reference(width: u32, height: u32, rgba: &[u8], srgb: bool) -> (u32, u32, Vec<u8>) {
        let (w, h) = ((width / 2).max(1), (height / 2).max(1));
        let mut out = vec![0u8; (w * h * 4) as usize];
        let (sw, sh, dw, dh) = (f64::from(width), f64::from(height), f64::from(w), f64::from(h));
        for y in 0..h {
            let (y0, y1) = (f64::from(y) * sh / dh, f64::from(y + 1) * sh / dh);
            for x in 0..w {
                let (x0, x1) = (f64::from(x) * sw / dw, f64::from(x + 1) * sw / dw);
                let mut rgb = [0.0f64; 3];
                let mut a = 0.0f64;
                let mut area = 0.0f64;
                for sy in 0..height {
                    let oy = (f64::from(sy + 1).min(y1) - f64::from(sy).max(y0)).max(0.0);
                    if oy == 0.0 {
                        continue;
                    }
                    for sx in 0..width {
                        let ox = (f64::from(sx + 1).min(x1) - f64::from(sx).max(x0)).max(0.0);
                        if ox == 0.0 {
                            continue;
                        }
                        let weight = ox * oy;
                        area += weight;
                        let idx = ((sy * width + sx) * 4) as usize;
                        for (c, acc) in rgb.iter_mut().enumerate() {
                            let sample = if srgb {
                                f64::from(Srgba::gamma_function(f32::from(rgba[idx + c]) / 255.0))
                            } else {
                                f64::from(rgba[idx + c])
                            };
                            *acc += sample * weight;
                        }
                        a += f64::from(rgba[idx + 3]) * weight;
                    }
                }
                let o = ((y * w + x) * 4) as usize;
                for c in 0..3 {
                    let avg = rgb[c] / area;
                    out[o + c] = if srgb {
                        (255.0 * Srgba::gamma_function_inverse(avg as f32)).round() as u8
                    } else {
                        avg.round() as u8
                    };
                }
                out[o + 3] = (a / area).round() as u8;
            }
        }
        (w, h, out)
    }

    #[test]
    fn halving_matches_continuous_area_coverage_reference() {
        let mut seed = 12345u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 24) as u8
        };
        for srgb in [false, true] {
            for (width, height) in [(8, 8), (7, 5), (1, 9), (9, 1), (1, 1), (2, 1), (16, 4), (3, 3)] {
                let rgba: Vec<u8> = (0..width * height * 4).map(|_| next()).collect();
                let (w, h, expected) = halve_reference(width, height, &rgba, srgb);
                let mut actual = vec![0; (w * h * 4) as usize];
                halve(width, height, &rgba, &mut actual, srgb);
                assert_eq!(actual, expected, "{width}x{height}, srgb={srgb}");
            }
        }
    }

    #[test]
    fn one_pixel_mips_include_trailing_edges_and_keep_alpha_linear() {
        // All 256 sRGB code values should survive a solid-colour mip.
        for byte in 0..=255u8 {
            let mut out = [0; 4];
            halve(2, 2, &[byte; 16], &mut out, true);
            assert_eq!(out, [byte; 4]);
        }

        let mut corner = vec![0; 3 * 3 * 4];
        corner[32..].fill(255);
        let checker = [[0; 4], [255; 4], [255; 4], [0; 4]].concat();
        // White covers 1/9 and 1/2 of the source. Only RGB is encoded back to sRGB.
        for (side, rgba, linear, srgb) in [
            (3, corner, [28; 4], [94, 94, 94, 28]),
            (2, checker, [128; 4], [188, 188, 188, 128]),
        ] {
            let picture = Picture {
                width: side,
                height: side,
                rgba,
            };
            for (format, linear_mips, expected) in [
                (TextureFormat::Rgba8Unorm, false, linear),
                (TextureFormat::Rgba8Unorm, true, srgb),
                (TextureFormat::Rgba8UnormSrgb, true, srgb),
            ] {
                let image = with_mips(&picture, format, linear_mips, |_| {});
                assert_eq!(image.texture_descriptor.format, format);
                assert_eq!(
                    &image.data.unwrap()[picture.rgba.len()..],
                    &expected,
                    "{side}x{side} {format:?} linear_mips={linear_mips}"
                );
            }
            let baked = baked_face_image(picture.clone(), 0, 0);
            assert_eq!(baked.texture_descriptor.format, TextureFormat::Rgba8Unorm);
            assert_eq!(&baked.data.unwrap()[picture.rgba.len()..], &srgb);
        }
    }

    #[test]
    fn with_mips_skipped_matches_tail_of_full_chain_and_stops_at_four_texels() {
        let pic = picture(16, 16, 42);
        let full = with_mips(&pic, TextureFormat::Rgba8Unorm, true, |_| {});
        let skip1 = with_mips_skipped(&pic, TextureFormat::Rgba8Unorm, true, 1, |_| {});
        assert_eq!(
            (
                skip1.texture_descriptor.size.width,
                skip1.texture_descriptor.size.height
            ),
            (8, 8)
        );
        assert_eq!(skip1.texture_descriptor.mip_level_count, 4);
        let full_data = full.data.as_deref().unwrap();
        let skip1_data = skip1.data.as_deref().unwrap();
        assert_eq!(skip1_data, &full_data[16 * 16 * 4..]);

        // Skip 2 halves to 4x4; skip 3 stops at the 4x4 floor.
        let skip2 = with_mips_skipped(&pic, TextureFormat::Rgba8Unorm, true, 2, |_| {});
        let skip3 = with_mips_skipped(&pic, TextureFormat::Rgba8Unorm, true, 3, |_| {});
        assert_eq!(
            (
                skip2.texture_descriptor.size.width,
                skip2.texture_descriptor.size.height
            ),
            (4, 4)
        );
        assert_eq!(skip2.texture_descriptor.mip_level_count, 3);
        assert_eq!(skip2.data, skip3.data);
        assert_eq!(skip2.data.as_deref().unwrap(), &full_data[(16 * 16 + 8 * 8) * 4..]);

        // Baked face respects mip_skip and max_side cap identically.
        let baked_full = baked_face_image(pic.clone(), 0, 0);
        let baked_skip1 = baked_face_image(pic.clone(), 1, 0);
        assert_eq!(baked_skip1.texture_descriptor.size.width, 8);
        assert_eq!(
            baked_skip1.data.as_deref().unwrap(),
            &baked_full.data.as_deref().unwrap()[16 * 16 * 4..]
        );

        let baked_capped = baked_face_image(pic, 0, 8);
        assert_eq!(baked_capped.texture_descriptor.size.width, 8);
        assert_eq!(baked_capped.data, baked_skip1.data);
        assert_eq!(extra_mip_skip_for_max_side(512, 512, 1024), 0);
        assert_eq!(extra_mip_skip_for_max_side(2048, 2048, 1024), 1);
        assert_eq!(extra_mip_skip_for_max_side(4096, 4096, 1024), 2);
        assert_eq!(extra_mip_skip_for_max_side(4096, 4096, 2048), 1);
    }
}
