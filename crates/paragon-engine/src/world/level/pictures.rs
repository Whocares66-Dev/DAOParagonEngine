//! The load's pictures: the textures read and decoded, the figures' bakes, made on the task pool or at once,
//! and their samplers.

use crate::convert;
use crate::render::state::Sampler;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, ImageAddressMode, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::rendering::texture_manager::{
    MISSING_TEXTURE, TextureLoad, texture_cache_name, texture_manager_load,
};

/// Material slots whose RGB channels carry authored sRGB color. Hardware `*Srgb` formats decode RGB
/// to linear while keeping alpha linear (preserving `mml_tSpecularMask`'s alpha gloss exponent).
pub(crate) fn slot_is_color_texture(slot: &str) -> bool {
    [
        "mml_tdiffuse",
        "mml_tdiffusemap",
        "mml_tcolormap",
        "mml_tcolortexture",
        "mml_tdecal",
        "mml_trmpdecal",
        "mml_theraldrymap",
        "mml_tspecularmask",
        "mml_temissive",
        "mml_temissivemap",
        "mml_temissivemask",
        "mml_tlightmap",
        "palette",
        "lowlodmap",
        "celestialbody",
    ]
    .iter()
    .any(|color_slot| slot.eq_ignore_ascii_case(color_slot))
}

const MIN_TEXTURE_CACHE_BYTES: usize = 256 * 1024 * 1024;
const DEFAULT_TEXTURE_CACHE_BYTES: usize = 1024 * 1024 * 1024;
const MAX_TEXTURE_CACHE_BYTES: usize = 8 * 1024 * 1024 * 1024;

/// Whether the queried graphics memory is dedicated discrete VRAM (can use 25% of it) or unified system RAM shared
/// with CPU/OS (use 12.5% of it).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GpuMemory {
    Dedicated(u64),
    Unified(u64),
}

/// Computes the GPU texture cache budget from detected GPU memory:
/// - Dedicated VRAM: `25%` (`vram / 4`), e.g. 4 GiB → 1 GiB, 8 GiB → 2 GiB, 24 GiB → 6 GiB, 32+ GiB → 8 GiB.
/// - Unified RAM: `12.5%` (`ram / 8`), e.g. 8 GiB → 1 GiB, 16 GiB → 2 GiB, 64 GiB → 8 GiB.
///
/// Clamped to `[256 MiB, 8 GiB]`, falling back to `1 GiB` if memory cannot be queried.
fn budget_for_gpu_memory(memory: Option<GpuMemory>) -> usize {
    let (bytes, divisor) = match memory {
        Some(GpuMemory::Dedicated(v)) => (Some(v), 4),
        Some(GpuMemory::Unified(v)) => (Some(v), 8),
        None => (None, 4),
    };
    paragon_assets::cache::scaled_budget(
        bytes,
        divisor,
        MIN_TEXTURE_CACHE_BYTES,
        DEFAULT_TEXTURE_CACHE_BYTES,
        MAX_TEXTURE_CACHE_BYTES,
    )
}

#[cfg(target_os = "macos")]
fn detected_gpu_memory() -> Option<GpuMemory> {
    paragon_assets::cache::system_ram_bytes().map(GpuMemory::Unified)
}

#[cfg(target_os = "windows")]
fn detected_gpu_memory() -> Option<GpuMemory> {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1};
    // SAFETY: Standard DXGI factory creation and adapter enumeration on Windows.
    let factory: IDXGIFactory1 = unsafe { CreateDXGIFactory1().ok()? };
    let mut best_dedicated: u64 = 0;
    let mut best_shared: u64 = 0;
    let mut index = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(index) } {
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        best_dedicated = best_dedicated.max(desc.DedicatedVideoMemory as u64);
        best_shared = best_shared.max(desc.SharedSystemMemory as u64);
    }
    if best_dedicated > 0 {
        Some(GpuMemory::Dedicated(best_dedicated))
    } else if best_shared > 0 {
        Some(GpuMemory::Unified(best_shared))
    } else {
        paragon_assets::cache::system_ram_bytes().map(GpuMemory::Unified)
    }
}

#[cfg(target_os = "linux")]
fn detected_gpu_memory() -> Option<GpuMemory> {
    let mut best: u64 = 0;
    if let Ok(entries) = std::fs::read_dir("/sys/class/drm") {
        for entry in entries.flatten() {
            let path = entry.path().join("device/mem_info_vram_total");
            if let Ok(text) = std::fs::read_to_string(path)
                && let Ok(bytes) = text.trim().parse::<u64>()
            {
                best = best.max(bytes);
            }
        }
    }
    if best > 0 {
        return Some(GpuMemory::Dedicated(best));
    }
    paragon_assets::cache::system_ram_bytes().map(GpuMemory::Unified)
}

#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
fn detected_gpu_memory() -> Option<GpuMemory> {
    paragon_assets::cache::system_ram_bytes().map(GpuMemory::Unified)
}

/// Cache key for immutable level/figure textures retained across area loads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum TextureKey {
    File(String, bool, Sampler),
    Cube(String),
    Bake(String),
}

pub(super) fn image_bytes(image: &Image) -> usize {
    image.data.as_ref().map_or(0, Vec::len)
}

/// PARAGON_PROFILE: each bake reused, as often as it was (issue #93). The load's picture hash counts a reused picture
/// as many times as it is asked for, so that it stays the hash of the pictures the figures are drawn with, as before
/// the bakes were shared. Also holds the app's VRAM-scaled cross-load GPU texture LRU cache.
#[derive(Resource)]
pub struct PictureStats {
    pub reused_bakes: Vec<AssetId<Image>>,
    /// Completed pictures and their hash sum, recorded when each load puts work into assets.
    /// Independent of which first-frame systems ran before the profile report.
    made: (usize, u64),
    load_sync: bool,
    cache: paragon_assets::cache::LruCache<TextureKey, Handle<Image>>,
}

impl Default for PictureStats {
    fn default() -> Self {
        Self::new(None, false)
    }
}

impl PictureStats {
    pub(crate) fn new(texture_cache_mb: Option<usize>, load_sync: bool) -> Self {
        let budget = texture_cache_mb.map_or_else(
            || budget_for_gpu_memory(detected_gpu_memory()),
            |mb| mb.saturating_mul(1024 * 1024),
        );
        info!("texture cache budget: {} MiB", budget / (1024 * 1024));
        Self {
            reused_bakes: Vec::new(),
            made: (0, 0),
            load_sync,
            cache: paragon_assets::cache::LruCache::with_budget(usize::MAX, budget),
        }
    }

    fn record(&mut self, image: &Image) {
        self.made.0 += 1;
        self.made.1 = self.made.1.wrapping_add(picture_hash(image));
    }

    pub(super) fn get_cached(&mut self, key: &TextureKey) -> Option<Handle<Image>> {
        self.cache.get(key).cloned()
    }

    pub(super) fn insert_cached(&mut self, key: TextureKey, handle: Handle<Image>, bytes: usize) {
        self.cache.insert(key, handle, bytes);
    }

    /// Current GPU texture cache usage `(used_bytes, budget_bytes)`.
    pub(crate) fn cache_usage(&self) -> (usize, usize) {
        (self.cache.bytes(), self.cache.max_bytes())
    }

    /// Drops all cached GPU texture handles so a newly switched campaign reloads overridden textures cleanly.
    pub(crate) fn clear_cache(&mut self) {
        self.cache.clear();
    }
}

/// What a figure's face is baked from: the files of its textures.
#[derive(Clone, Debug)]
pub(super) enum Bake {
    Face {
        diffuse: String,
        mask: String,
        age: Option<String>,
        stubble: Option<String>,
        emotions: [Option<String>; 2],
        tattoo: Option<String>,
    },
}

/// A figure's tinted bake (convert.rs), in sRGB.
fn baked(install: &Index, kind: Bake, look: &convert::FaceLook) -> Result<Image, String> {
    let _phase = paragon_assets::profile::phase("tinted bake (pool)");
    let read = |file: &str| install.read(file).map_err(|e| e.to_string());
    match kind {
        Bake::Face {
            diffuse,
            mask,
            age,
            stubble,
            emotions,
            tattoo,
        } => {
            let optional = |f: Option<String>| f.and_then(|f| read(&f).ok());
            let (age, stubble, tattoo) = (optional(age), optional(stubble), optional(tattoo));
            let emotions = emotions.map(optional);
            let (diffuse, mask) = (read(&diffuse)?, read(&mask)?);
            convert::tinted_face(
                &convert::FaceTextures {
                    diffuse: &diffuse,
                    mask: &mask,
                    age: age.as_deref(),
                    stubble: stubble.as_deref(),
                    emotions: [emotions[0].as_deref(), emotions[1].as_deref()],
                    tattoo: tattoo.as_deref(),
                },
                look,
            )
        }
    }
    .map_err(|e| e.to_string())
}

/// Pictures being made on the task pool: their handles, reserved in `Assets<Image>`, and the work, which gives a
/// picture for each (issue #93).
pub(super) struct Pending {
    pub(super) handles: Vec<Handle<Image>>,
    pub(super) cache_key: Option<TextureKey>,
    pub(super) task: Work,
}

/// A picture's work, on the pool or (PARAGON_LOAD_SYNC, for comparing) done at once.
pub(super) enum Work {
    Pool(crate::world::pool::Waiting<Result<Vec<Image>, String>>),
    Done(Result<Vec<Image>, String>),
}

impl Work {
    /// The work begun: on the pool, or at once with PARAGON_LOAD_SYNC.
    fn start(sync: bool, work: impl FnOnce() -> Result<Vec<Image>, String> + Send + 'static) -> Self {
        if sync {
            Self::Done(work())
        } else {
            Self::Pool(crate::world::pool::spawn(move || {
                paragon_assets::profile::on_pool(work)
            }))
        }
    }

    /// What it made.
    pub(super) fn made(self) -> Result<Vec<Image>, String> {
        match self {
            Self::Pool(task) => task.wait().unwrap_or_else(|| Err("its work failed".into())),
            Self::Done(made) => made,
        }
    }
}

/// Puts what a picture's work made into the assets under its handles; a failed one leaves a black pixel and a warning.
/// PARAGON_PROFILE: a picture's size, format and bytes as one number, for the picture hashes.
pub fn picture_hash(image: &Image) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    (
        image.texture_descriptor.size,
        image.texture_descriptor.format,
        image.texture_descriptor.mip_level_count,
    )
        .hash(&mut hasher);
    image.data.hash(&mut hasher);
    hasher.finish()
}

/// PARAGON_PROFILE: logs this app's completed pictures.
pub fn report_pictures(stats: &PictureStats, when: &str) {
    if paragon_assets::profile::enabled() {
        let (count, sum) = stats.made;
        info!("pictures made by the loads {when}: {count}, hash {sum:016x}");
    }
}

pub(super) fn put_pictures(
    images: &mut Assets<Image>,
    stats: &mut PictureStats,
    handles: &[Handle<Image>],
    cache_key: Option<TextureKey>,
    made: Result<Vec<Image>, String>,
) {
    match made {
        Ok(made) if made.len() == handles.len() => {
            let mut cache_key = cache_key;
            for (handle, image) in handles.iter().zip(made) {
                if paragon_assets::profile::enabled() {
                    stats.record(&image);
                }
                let bytes = image_bytes(&image);
                let _ = images.insert(handle.id(), image);
                if let Some(key) = cache_key.take() {
                    stats.insert_cached(key, handle.clone(), bytes);
                }
            }
        }
        other => {
            warn!("a picture was not made: {}", other.err().unwrap_or_default());
            for handle in handles {
                let black = Image::new_fill(
                    bevy::render::render_resource::Extent3d::default(),
                    bevy::render::render_resource::TextureDimension::D2,
                    &[0, 0, 0, 255],
                    bevy::render::render_resource::TextureFormat::Rgba8Unorm,
                    RenderAssetUsages::RENDER_WORLD,
                );
                let _ = images.insert(handle.id(), black);
            }
        }
    }
}

impl Loader<'_> {
    /// A picture made by `work` on the task pool, under a handle reserved now and filled by [`Self::finish`].
    fn later(
        &mut self,
        cache_key: Option<TextureKey>,
        work: impl FnOnce(&Index) -> Result<Image, String> + Send + 'static,
    ) -> Handle<Image> {
        let handle = self.images.reserve_handle();
        let install = self.shared.clone();
        self.pending.push(Pending {
            handles: vec![handle.clone()],
            cache_key,
            task: Work::start(self.picture_stats.load_sync, move || {
                work(&install).map(|image| vec![image])
            }),
        });
        handle
    }

    /// A texture a material object names, with sRGB decoding when requested. TextureManager::Load (GOG 0x00845D80,
    /// ID 22934) answers a name it does not find with `default_missing.dds` (0x008461AE-0x008461FB: it
    /// loads again under "default_missing", the global 0x00C39DA0; DAOLib dev/GUI.md); a material object instance
    /// takes its textures through it (the call at 0x004F5D30). dirtrocks.mao names ter_dirtrock_*.dds, which no
    /// source of the install has: the game draws them so, a flat grey. Read with DefaultState.sta's sampler, for a
    /// picture no pass of the game's samples ([`Self::object_image`] takes a pass's).
    fn image(&mut self, name: &str, srgb: bool) -> Option<Handle<Image>> {
        self.image_sampled(name, srgb, Sampler::LINEAR_WRAP)
    }

    /// The texture `name` a material object binds to its parameter `slot`, with the sampler its pass gives that
    /// parameter ([`MaterialObject::sampler`]). The slot determines whether the RGB channels carry color.
    pub(super) fn object_image(&mut self, object: &MaterialObject, slot: &str, name: &str) -> Option<Handle<Image>> {
        self.image_sampled(name, slot_is_color_texture(slot), object.sampler(slot))
    }

    /// [`Self::image`] with a sampler: the Image holds the sampler in Bevy, so it is part of the cache's key.
    fn image_sampled(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        self.find_image(name, srgb, sampler)
    }

    /// TextureManager::Load 0x00845D80: core's `texture_manager_load` over the install, kept under core's
    /// `texture_cache_name` (with the decoding and sampler Bevy's Image holds). A name with no resource is the missing
    /// texture's own load (0x008461D4), kept under this name too (0x00846246). A blank texture (an empty name) is none
    /// here: no picture to bind.
    ///
    /// Not here, as Paragon's Loader is the one owner of its cache and reads every texture on its task pool: the
    /// loading mode (`flags`, 0x00845DC0; `allowAsync` and the queue's tests, 0x0084635F), which gives the same
    /// texture either way; the lock on the cache (0x00845E77) and the two threads' loading names (0x00845EBD); and the
    /// blank texture's own fields (0x00846032).
    fn find_image(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        let key = (texture_cache_name(name), srgb, sampler);
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        let image = match texture_manager_load(name, |f| self.install.has(f)) {
            TextureLoad::File(file) => Some(self.read_image_later(file, srgb, sampler)),
            TextureLoad::Missing => {
                self.cache
                    .missing
                    .push(format!("{name}: no resource {name} ({MISSING_TEXTURE} drawn)"));
                self.find_image(MISSING_TEXTURE, srgb, sampler)
            }
            TextureLoad::None => {
                self.cache.missing.push(format!("{name}: no resource {name}"));
                None
            }
            TextureLoad::Blank => None,
        };
        self.cache.images.insert(key, image.clone());
        image
    }

    /// A texture, or none where the install has no copy of it: what Paragon names itself (a room's lightmap atlas),
    /// whose absence it answers with its own default.
    pub(super) fn image_or_none(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        self.find_image_or_none(name, srgb, sampler)
    }

    fn find_image_or_none(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        let key = (Self::dds(name), srgb, sampler);
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        // A texture the install has no copy of is missing now, as it was.
        let image = if self.install.has(&key.0) {
            Some(self.read_image_later(key.0.clone(), srgb, sampler))
        } else {
            self.cache.missing.push(format!("{}: no resource {}", key.0, key.0));
            None
        };
        self.cache.images.insert(key, image.clone());
        image
    }

    /// The texture `file` of the install, reused from the cross-load cache or read and decoded on the pool.
    fn read_image_later(&mut self, file: String, srgb: bool, sampler: Sampler) -> Handle<Image> {
        let key = TextureKey::File(file.clone(), srgb, sampler);
        if let Some(hit) = self.picture_stats.get_cached(&key) {
            return hit;
        }
        self.later(Some(key), move |install| {
            read_image_sampled(install, &file, srgb, sampler)
        })
    }

    /// A texture `name` bound to a material object's (`material`, a .mao's name) parameter `slot`, under the sampler
    /// its pass gives that parameter ([`Self::object_image`]); DefaultState.sta's where the object does not load.
    pub(super) fn material_texture(&mut self, material: &str, slot: &str, name: &str) -> Option<Handle<Image>> {
        let lower = material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower);
        match self.object(key) {
            Some(object) => self.object_image(&object, slot, name),
            None => self.image(name, slot_is_color_texture(slot)),
        }
    }

    /// A texture's file name in lower case, with its extension.
    fn dds(name: &str) -> String {
        let mut file = name.to_ascii_lowercase();
        if !file.ends_with(".dds") {
            file.push_str(".dds");
        }
        file
    }

    /// `smpGore`: gore_default.dds, the volume the blood is read from (`creature/gore.rs`), as stored; the white volume
    /// where the install has none.
    pub(super) fn gore_map(&mut self) -> Handle<Image> {
        // The volume holds its own sampler (`read_volume`: smpGore's states), whatever the key's.
        self.image_or_none("gore_default", false, Sampler::LINEAR_WRAP)
            .unwrap_or_else(|| self.defaults.gore.clone())
    }

    /// The reflection cube of a figure's probe, as a cube image once a file; the black cube where
    /// there is none or it does not read.
    pub(super) fn probe_cube(&mut self, lighting: &ObjectLighting) -> Handle<Image> {
        let Some(name) = lighting
            .probe
            .map(|i| self.probes[i].cube.as_str())
            .filter(|c| !c.is_empty())
        else {
            return self.defaults.black_cube.clone();
        };
        let file = Self::dds(name);
        if let Some(found) = self.cache.cubes.get(&file) {
            return found.clone().unwrap_or_else(|| self.defaults.black_cube.clone());
        }
        let cache_key = TextureKey::Cube(file.clone());
        if let Some(hit) = self.picture_stats.get_cached(&cache_key) {
            self.cache.cubes.insert(file, Some(hit.clone()));
            return hit;
        }
        let made = self
            .install
            .read(&file)
            .and_then(|b| paragon_assets::Cube::decode(&b))
            .map(|cube| {
                let img = convert::cube_image(&cube, true);
                let bytes = image_bytes(&img);
                let handle = self.images.add(img);
                self.picture_stats.insert_cached(cache_key, handle.clone(), bytes);
                handle
            })
            .map_err(|e| self.cache.missing.push(format!("{file}: {e}")))
            .ok();
        self.cache.cubes.insert(file, made.clone());
        made.unwrap_or_else(|| self.defaults.black_cube.clone())
    }

    /// A tinted sRGB bake made on the pool and retained in the bounded cross-load texture cache under `cache_key`.
    pub(super) fn bake(&mut self, cache_key: String, kind: Bake, look: &convert::FaceLook) -> Handle<Image> {
        let key = TextureKey::Bake(cache_key);
        if let Some(hit) = self.picture_stats.get_cached(&key) {
            return hit;
        }
        let look = look.clone();
        self.later(Some(key), move |install| baked(install, kind, &look))
    }
}

/// The sampler of a picture as Bevy's `Image` holds it (render/state.rs's [`Sampler`]: in Bevy the sampler belongs to
/// the `Image`, so it is part of the loader's key for a picture).
fn picture_sampler(sampler: Sampler) -> ImageSampler {
    ImageSampler::Descriptor(sampler.descriptor())
}

/// A texture of the game's (`<name>.dds`), with optional sRGB decoding and DefaultState.sta's linear tiling sampler.
pub fn read_image(install: &Index, file: &str, srgb: bool) -> Result<Image, String> {
    read_image_sampled(install, file, srgb, Sampler::LINEAR_WRAP)
}

/// [`read_image`] with the sampler its pass gives it.
fn read_image_sampled(install: &Index, file: &str, srgb: bool, sampler: Sampler) -> Result<Image, String> {
    let _phase = paragon_assets::profile::phase("read_image (Bevy dds decode)");
    let bytes = install.read(file).map_err(|e| e.to_string())?;
    if let Some(volume) = read_volume(&bytes) {
        return Ok(volume);
    }
    if let Ok(volume) = paragon_assets::Volume::decode(&bytes) {
        let mut image = convert::volume_image(&volume, srgb);
        image.sampler = picture_sampler(sampler);
        return Ok(image);
    }
    // A plain 16 bits a pixel (A4R4G4B4: the creatures' tint masks, the hair cards'
    // packed texture; 10,606 of the install's) through core's decoder: Bevy's DDS reading of
    // it gives the channels in another order, which turned the hair's cover (its blue) to
    // nothing. So too a plain 24 (R8G8B8, 48 of them: default_gray50, water_bump_h), which wgpu
    // has no format for; the game widens it to 4 bytes (the table at 0x00B2B3E0).
    let plain_bits = (bytes.len() > 92).then(|| u32::from_le_bytes([bytes[88], bytes[89], bytes[90], bytes[91]]));
    let plain =
        matches!(plain_bits, Some(16 | 24)) && u32::from_le_bytes([bytes[84], bytes[85], bytes[86], bytes[87]]) == 0;
    if plain && let Ok(picture) = paragon_assets::Picture::decode(&bytes, false) {
        use bevy::render::render_resource::TextureFormat;
        let format = if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        };
        let mut image = convert::with_mips(&picture, format, |_| {});
        image.sampler = picture_sampler(sampler);
        return Ok(image);
    }
    // By the file's own extension: TextureManager::Load 0x00845D80 takes a .tga, .png or .jpg where there is no .dds.
    let extension = file.rsplit_once('.').map_or("dds", |(_, extension)| extension);
    Image::from_buffer(
        &bytes,
        ImageType::Extension(extension),
        CompressedImageFormats::BC,
        srgb,
        // The pass's sampler: most of the game's textures tile (a wall's coordinates run from -4.9 to 3.75), as its
        // states' samplers wrap; Bevy's linear sampler clamps at the edge, which smears the last texel across.
        picture_sampler(sampler),
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|e| e.to_string())
}

/// A volume texture (a DDS with the volume cap, `DDSCAPS2_VOLUME`) of one 8-bit channel with no mips, as
/// `gore_default.dds` is (512 x 512 x 4, L8): the slices one after the other, read as stored. Bevy's DDS reading has no
/// 8-bit luminance; none of the install's other volumes is read. Its sampler, smpGore, is named in the states of every
/// material that has it (49 of the install's states.erf `.sta`s, e.g. Weapon.sta, Character.sta): linear in min, mag
/// and mip, wrap in U and V, clamp in W.
fn read_volume(bytes: &[u8]) -> Option<Image> {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

    let word = |at: usize| {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    if bytes.get(..4)? != b"DDS " || word(112)? & 0x0020_0000 == 0 {
        return None;
    }
    let (height, width, depth) = (word(12)?, word(16)?, word(24)?);
    // The pixel format: luminance (0x20000), 8 bits.
    if word(80)? & 0x0002_0000 == 0 || word(88)? != 8 {
        return None;
    }
    let size = usize::try_from(width * height * depth).ok()?;
    let data = bytes.get(128..128 + size)?.to_vec();
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: depth,
        },
        TextureDimension::D3,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::ClampToEdge,
        ..ImageSamplerDescriptor::linear()
    });
    Some(image)
}

#[cfg(test)]
mod tests {
    use super::{PictureStats, picture_hash, read_volume, slot_is_color_texture};
    use bevy::image::{ImageAddressMode, ImageSampler};
    use bevy::prelude::*;

    #[test]
    fn authored_color_slots_use_srgb() {
        for slot in [
            "mml_tDiffuse",
            "mml_tDiffuseMap",
            "mml_tColorMap",
            "mml_tColorTexture",
            "mml_tDecal",
            "mml_tRMPDecal",
            "mml_tHeraldryMap",
            "mml_tSpecularMask",
            "mml_tEmissive",
            "mml_tEmissiveMap",
            "mml_tEmissiveMask",
            "mml_tLightmap",
            "Palette",
            "LowLodMap",
            "CelestialBody",
        ] {
            assert!(slot_is_color_texture(slot), "{slot}");
        }
    }

    #[test]
    fn material_data_and_unknown_slots_stay_linear() {
        for slot in [
            "mml_tNormalMap",
            "mml_tCorneaNormalMap",
            "mat_tNormalMap",
            "Normal",
            "mml_tRoughness",
            "mml_tGlossMap",
            "mml_tTintMask",
            "mml_tFresnelMask",
            "mml_tPackedTexture",
            "mml_tDistortion",
            "mml_tDistortionModifiers",
            "mml_tNoise",
            "mml_tTintNoise",
            "PerlinNoise",
            "SkyTextureA",
            "SkyTextureB",
            "mml_tBeckmann",
            "mml_tBRDFLut",
            "mml_tWaterMask",
            "gore_default",
            "mml_tAgeDiffuseMap",
            "mml_tAgeNormalMap",
            "mml_tBrowStubble",
            "mml_tBrowStubbleNormal",
            "mml_tEmotionsMask0",
            "mml_tEmotionsMask1",
            "mml_tEmotionsNormal",
            "mml_tTattooMask",
            "mml_tReliefMap",
            "mml_tHeightMap",
            "mml_tAlphaMap",
            "mml_tShadowMap",
            "MaskV",
            "MaskA",
            "MaskA2",
            "unknown",
            "",
        ] {
            assert!(!slot_is_color_texture(slot), "{slot}");
        }
    }

    #[test]
    fn texture_cache_budget_scales_with_vram_and_clamps() {
        use super::{GpuMemory, budget_for_gpu_memory};
        const MIB: usize = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;
        assert_eq!(budget_for_gpu_memory(None), 1024 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(GIB))), 256 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(4 * GIB))), 1024 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(8 * GIB))), 2048 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(24 * GIB))), 6144 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(48 * GIB))), 8192 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Unified(8 * GIB))), 1024 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Unified(64 * GIB))), 8192 * MIB);
    }

    #[test]
    fn put_pictures_caches_succeeded_textures_and_skips_errors() {
        use super::{TextureKey, put_pictures};
        let mut images = Assets::<Image>::default();
        let mut stats = PictureStats::default();
        let ok_handle = images.reserve_handle();
        let ok_key = TextureKey::File("test.dds".into(), true, crate::render::state::Sampler::LINEAR_WRAP);
        put_pictures(
            &mut images,
            &mut stats,
            std::slice::from_ref(&ok_handle),
            Some(ok_key.clone()),
            Ok(vec![Image::default()]),
        );
        assert_eq!(stats.get_cached(&ok_key), Some(ok_handle));

        let err_handle = images.reserve_handle();
        let err_key = TextureKey::File("missing.dds".into(), true, crate::render::state::Sampler::LINEAR_WRAP);
        put_pictures(
            &mut images,
            &mut stats,
            std::slice::from_ref(&err_handle),
            Some(err_key.clone()),
            Err("boom".into()),
        );
        assert_eq!(stats.get_cached(&err_key), None);
    }

    #[test]
    fn picture_statistics_belong_to_each_app() {
        let mut first = App::new();
        let mut second = App::new();
        first.init_resource::<PictureStats>().init_resource::<Assets<Image>>();
        second.init_resource::<PictureStats>();
        let image = Image::default();
        let id = first
            .world_mut()
            .resource_mut::<Assets<Image>>()
            .add(image.clone())
            .id();
        let mut stats = first.world_mut().resource_mut::<PictureStats>();
        stats.reused_bakes.push(id);
        stats.record(&image);
        stats.record(&image);
        assert_eq!(stats.made, (2, picture_hash(&image).wrapping_mul(2)));
        assert_eq!(std::mem::take(&mut stats.reused_bakes), vec![id]);
        let other = second.world().resource::<PictureStats>();
        assert!(other.reused_bakes.is_empty());
        assert_eq!(other.made, (0, 0));
        drop(first);
        let mut fresh = App::new();
        fresh.init_resource::<PictureStats>();
        assert_eq!(fresh.world().resource::<PictureStats>().made, (0, 0));
    }

    /// A DDS volume of one 8-bit luminance channel, 1 x 1 x 2, as `gore_default.dds` is made.
    fn volume() -> Vec<u8> {
        let mut bytes = vec![0u8; 128 + 2];
        bytes[..4].copy_from_slice(b"DDS ");
        bytes[12..16].copy_from_slice(&1u32.to_le_bytes());
        bytes[16..20].copy_from_slice(&1u32.to_le_bytes());
        bytes[24..28].copy_from_slice(&2u32.to_le_bytes());
        bytes[80..84].copy_from_slice(&0x0002_0000u32.to_le_bytes());
        bytes[88..92].copy_from_slice(&8u32.to_le_bytes());
        bytes[112..116].copy_from_slice(&0x0020_0000u32.to_le_bytes());
        bytes
    }

    /// smpGore in every `.sta` that has it (states.erf): wrap in U and V, clamp in W.
    #[test]
    fn the_gore_volume_wraps_in_u_and_v_and_clamps_in_w() {
        let image = read_volume(&volume()).expect("a luminance volume reads");
        let ImageSampler::Descriptor(sampler) = &image.sampler else {
            panic!("the volume has its own sampler");
        };
        assert_eq!(sampler.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(sampler.address_mode_v, ImageAddressMode::Repeat);
        assert_eq!(sampler.address_mode_w, ImageAddressMode::ClampToEdge);
    }
}

#[cfg(test)]
mod picture_sampler_tests {
    use super::{Sampler, picture_sampler};
    use bevy::image::{ImageAddressMode, ImageSampler};

    #[test]
    fn default_picture_samplers_keep_their_address_modes_and_anisotropy_of_one() {
        for (sampler, mode) in [
            (Sampler::LINEAR_WRAP, ImageAddressMode::Repeat),
            (Sampler::LINEAR_CLAMP, ImageAddressMode::ClampToEdge),
        ] {
            let ImageSampler::Descriptor(sampler) = picture_sampler(sampler) else {
                panic!("a picture has its own sampler");
            };
            assert_eq!(sampler.anisotropy_clamp, 1);
            assert_eq!(sampler.address_mode_u, mode);
            assert_eq!(sampler.address_mode_v, mode);
        }
    }
}
