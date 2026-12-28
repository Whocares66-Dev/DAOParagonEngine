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

/// Material slots whose RGB channels carry authored sRGB color. `dao_*` shaders sample these as
/// authored `Unorm` textures (decoding once into working γ=2.2 linear light in shader space),
/// while Bevy's `StandardMaterial` fallback uses `*Srgb` formats on these slots.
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

use crate::ui::stats_overlay::{GpuMemory, query_active_gpu_memory};

const MIN_TEXTURE_CACHE_BYTES: usize = 256 * 1024 * 1024;
const DEFAULT_TEXTURE_CACHE_BYTES: usize = 1024 * 1024 * 1024;
const MAX_TEXTURE_CACHE_BYTES: usize = 8 * 1024 * 1024 * 1024;
/// Dedicated GPUs at or below 4 GiB disable cross-load texture retention so previous-area textures
/// never compete with the active area or shadow maps for scarce VRAM (`#657`, `#658`).
const MIN_DEDICATED_VRAM_FOR_CACHE: u64 = 4 * 1024 * 1024 * 1024;
/// Dedicated GPUs up to 8 GiB (where Windows 11 DWM + background apps typically leave ~5.5–6.5 GiB
/// usable) use a conservative 12.5% cross-load cache (`<= 1 GiB`) instead of 25% (`2 GiB`) so stale
/// previous-area textures do not pin Vulkan slabs during heavy transitions like Denerim (`#657`).
const MID_DEDICATED_VRAM_CAP: u64 = 8 * 1024 * 1024 * 1024;
/// Unified-memory systems at or below 8 GiB total RAM likewise disable cross-load texture retention.
const MIN_UNIFIED_RAM_FOR_CACHE: u64 = 8 * 1024 * 1024 * 1024;
/// Unified-memory threshold above which uncompressed baked faces allow up to 2048px.
const HIGH_UNIFIED_RAM_FOR_2K_FACES: u64 = 16 * 1024 * 1024 * 1024;

/// Maximum side for uncompressed `Rgba8Unorm` baked character faces on `<= 8 GiB` dedicated /
/// `<= 16 GiB` unified GPUs (`1024×1024` ≈ 5.3 MiB, leaving vanilla `512×512` faces untouched while
/// reducing 2K/4K face mods by 4×–16×).
const MAX_BAKED_FACE_SIDE_STANDARD: u32 = 1024;
/// Maximum side for uncompressed baked faces on higher-VRAM GPUs (preserves 2K face mods while
/// capping 85 MiB 4K uncompressed bakes).
const MAX_BAKED_FACE_SIDE_HIGH_VRAM: u32 = 2048;

/// VRAM usage thresholds (percentage of OS/driver budget) for proactive cross-load cache eviction.
/// At area teardown (`despawn_level`), a full clear above `65%` releases entire `gpu-allocator`
/// slabs before the next area loads; during live streaming, `70%` halves and `80%` clears with
/// headroom for `wgpu`'s 1–2 frame deferred destruction lag.
const VRAM_PRESSURE_TEARDOWN_CLEAR_PCT: u128 = 65;
const VRAM_PRESSURE_TRIM_PCT: u128 = 70;
const VRAM_PRESSURE_CLEAR_PCT: u128 = 80;

/// Computes the GPU texture cache budget from detected GPU memory:
/// - Dedicated VRAM `<= 4 GiB`: `0` (disabled — active area materials still own their handles).
/// - Dedicated VRAM `<= 8 GiB`: `12.5%` (`vram / 8`), e.g. 6 GiB → 768 MiB, 8 GiB → 1 GiB.
/// - Dedicated VRAM `> 8 GiB`: `25%` (`vram / 4`), e.g. 12 GiB → 3 GiB, 24 GiB → 6 GiB, 32+ GiB → 8 GiB.
/// - Unified RAM `<= 8 GiB`: `0` (disabled).
/// - Unified RAM `> 8 GiB`: `12.5%` (`ram / 8`), e.g. 16 GiB → 2 GiB, 64 GiB → 8 GiB.
///
/// Non-zero budgets are clamped to `[256 MiB, 8 GiB]`, falling back to `1 GiB` if memory cannot be queried.
fn budget_for_gpu_memory(memory: Option<GpuMemory>) -> usize {
    let (bytes, divisor) = match memory {
        Some(GpuMemory::Dedicated(v)) if v <= MIN_DEDICATED_VRAM_FOR_CACHE => return 0,
        Some(GpuMemory::Dedicated(v)) if v <= MID_DEDICATED_VRAM_CAP => (Some(v), 8),
        Some(GpuMemory::Unified(v)) if v <= MIN_UNIFIED_RAM_FOR_CACHE => return 0,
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

/// Maximum side for uncompressed `Rgba8Unorm` baked character faces for the active GPU's memory.
fn max_baked_face_side_for_gpu(memory: Option<GpuMemory>) -> u32 {
    match memory {
        Some(GpuMemory::Dedicated(v)) if v > MID_DEDICATED_VRAM_CAP => MAX_BAKED_FACE_SIDE_HIGH_VRAM,
        Some(GpuMemory::Unified(v)) if v > HIGH_UNIFIED_RAM_FOR_2K_FACES => MAX_BAKED_FACE_SIDE_HIGH_VRAM,
        _ => MAX_BAKED_FACE_SIDE_STANDARD,
    }
}

/// Target cross-load cache byte size under live VRAM pressure (`None` when VRAM is healthy):
/// - `>= 80%` of budget: evict all (`Some(0)`), dropping unused previous-area textures immediately.
/// - `>= 70%` of budget: trim oldest half (`Some(cache_bytes / 2)`).
fn pressure_target_bytes(used_vram: u64, budget_vram: u64, cache_bytes: usize) -> Option<usize> {
    if budget_vram == 0 || cache_bytes == 0 {
        return None;
    }
    let used_pct_num = u128::from(used_vram) * 100;
    let budget = u128::from(budget_vram);
    if used_pct_num >= budget * VRAM_PRESSURE_CLEAR_PCT {
        Some(0)
    } else if used_pct_num >= budget * VRAM_PRESSURE_TRIM_PCT {
        Some(cache_bytes / 2)
    } else {
        None
    }
}

/// Whether area teardown (`despawn_level`) should clear the entire cross-load cache before loading
/// the next area (`>= 65%` of OS/driver budget) so whole `gpu-allocator` slabs can be freed back
/// to Vulkan rather than remaining pinned by partially evicted entries.
fn teardown_should_clear(used_vram: u64, budget_vram: u64, cache_bytes: usize) -> bool {
    if budget_vram == 0 || cache_bytes == 0 {
        return false;
    }
    u128::from(used_vram) * 100 >= u128::from(budget_vram) * VRAM_PRESSURE_TEARDOWN_CLEAR_PCT
}
/// Cache key for immutable level/figure textures retained across area loads.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum TextureKey {
    File(String, bool, Sampler, u32),
    Cube(String),
    Bake(String, u32),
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
    /// Keeps recording `reused_bakes` until the first-frame profile report drains it.
    pub record_reused_bakes: bool,
    /// Completed pictures and their hash sum, recorded when each load puts work into assets.
    /// Independent of which first-frame systems ran before the profile report.
    made: (usize, u64),
    load_sync: bool,
    budget_override: bool,
    max_baked_face_side: u32,
    cache: paragon_assets::cache::LruCache<TextureKey, Handle<Image>>,
}

impl Default for PictureStats {
    fn default() -> Self {
        Self::new(None, false)
    }
}

impl PictureStats {
    pub(crate) fn new(texture_cache_mb: Option<usize>, load_sync: bool) -> Self {
        let (budget, budget_override) = match texture_cache_mb {
            Some(mb) => {
                let bytes = mb.saturating_mul(1024 * 1024);
                info!("texture cache budget: {} MiB (override)", bytes / (1024 * 1024));
                (bytes, true)
            }
            None => (DEFAULT_TEXTURE_CACHE_BYTES, false),
        };
        Self {
            reused_bakes: Vec::new(),
            record_reused_bakes: true,
            made: (0, 0),
            load_sync,
            budget_override,
            max_baked_face_side: MAX_BAKED_FACE_SIDE_STANDARD,
            cache: paragon_assets::cache::LruCache::with_budget(usize::MAX, budget),
        }
    }

    /// Sizes the cross-load texture cache budget and baked-face cap for `memory`.
    /// Returns the applied cache budget, or `None` when an explicit `texture_cache_mb` override is active.
    fn apply_gpu_memory_budget(&mut self, memory: Option<GpuMemory>) -> Option<usize> {
        self.max_baked_face_side = max_baked_face_side_for_gpu(memory);
        if self.budget_override {
            return None;
        }
        let budget = budget_for_gpu_memory(memory);
        self.cache.set_max_bytes(budget);
        Some(budget)
    }

    /// Aligns the cross-load texture cache budget with the actual GPU chosen by `wgpu` (`#675`).
    pub(crate) fn configure_for_gpu(
        &mut self,
        render_device: Option<&bevy::render::renderer::RenderDevice>,
        render_adapter: Option<&bevy::render::renderer::RenderAdapter>,
    ) {
        let memory = query_active_gpu_memory(render_device, render_adapter);
        let Some(budget) = self.apply_gpu_memory_budget(memory) else {
            return;
        };
        if let Some(adapter) = render_adapter {
            let info = adapter.get_info();
            if let Some(mem) = memory {
                info!(
                    "texture cache budget: {} MiB (adapter {:?}, {:?}, {mem})",
                    budget / (1024 * 1024),
                    info.name,
                    info.device_type,
                );
            } else {
                info!(
                    "texture cache budget: {} MiB (adapter {:?}, {:?}, memory unknown)",
                    budget / (1024 * 1024),
                    info.name,
                    info.device_type,
                );
            }
        } else {
            info!("texture cache budget: {} MiB", budget / (1024 * 1024));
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

    /// Drops all cached GPU texture handles (e.g. on mod reload or texture-quality change).
    pub(crate) fn clear(&mut self) {
        self.cache.clear();
    }

    /// Evicts least-recently-used cross-load texture handles down to `target_bytes`, returning freed bytes.
    /// Active area materials hold their own strong `Handle<Image>` references, so only unreferenced
    /// textures from previous areas are released from `Assets<Image>` / VRAM.
    pub(crate) fn trim_to(&mut self, target_bytes: usize) -> usize {
        self.cache.trim_to(target_bytes)
    }

    /// Queries live OS/driver VRAM budget and evicts stale cached textures if usage is high (`>= 70%`
    /// halves the cache; `>= 80%` clears it completely). Returns the number of cached bytes evicted.
    pub(crate) fn evict_under_pressure(
        &mut self,
        render_device: Option<&bevy::render::renderer::RenderDevice>,
        render_adapter: Option<&bevy::render::renderer::RenderAdapter>,
    ) -> usize {
        if self.cache.is_empty() {
            return 0;
        }
        let Some((used, budget)) = crate::ui::stats_overlay::query_vram_budget(render_device, render_adapter) else {
            return 0;
        };
        let Some(target) = pressure_target_bytes(used, budget, self.cache.bytes()) else {
            return 0;
        };
        let evicted = self.trim_to(target);
        if evicted > 0 {
            const MIB: u64 = 1024 * 1024;
            info!(
                "evicted {} MiB from texture cache under VRAM pressure ({} / {} MiB)",
                evicted / (MIB as usize),
                used / MIB,
                budget / MIB,
            );
        }
        evicted
    }

    /// Clears the cross-load texture cache during level teardown (`despawn_level`) whenever live
    /// OS/driver VRAM usage is `>= 65%` of budget so whole `gpu-allocator` slabs can go empty and
    /// return to Vulkan before the incoming area uploads (`#657`).
    pub(crate) fn evict_for_level_teardown(
        &mut self,
        render_device: Option<&bevy::render::renderer::RenderDevice>,
        render_adapter: Option<&bevy::render::renderer::RenderAdapter>,
    ) -> usize {
        if self.cache.is_empty() {
            return 0;
        }
        let Some((used, budget)) = crate::ui::stats_overlay::query_vram_budget(render_device, render_adapter) else {
            return 0;
        };
        if !teardown_should_clear(used, budget, self.cache.bytes()) {
            return 0;
        }
        let evicted = self.trim_to(0);
        if evicted > 0 {
            const MIB: u64 = 1024 * 1024;
            info!(
                "cleared {} MiB texture cache on area teardown under VRAM pressure ({} / {} MiB)",
                evicted / (MIB as usize),
                used / MIB,
                budget / MIB,
            );
        }
        evicted
    }

    /// Reads and caches a texture synchronously in the cross-load LRU cache.
    pub(crate) fn load_image(
        &mut self,
        install: &Index,
        images: &mut Assets<Image>,
        file: &str,
        srgb: bool,
        sampler: Sampler,
    ) -> Result<Handle<Image>, String> {
        let mip_skip = paragon_assets::mip_skip();
        let key = TextureKey::File(file.to_ascii_lowercase(), srgb, sampler, mip_skip);
        if let Some(hit) = self.cache.get(&key).cloned() {
            return Ok(hit);
        }
        let img = read_image_sampled(install, file, srgb, sampler, mip_skip)?;
        let bytes = image_bytes(&img);
        let handle = images.add(img);
        self.cache.insert(key, handle.clone(), bytes);
        Ok(handle)
    }

    /// Current GPU texture cache usage `(used_bytes, budget_bytes)`.
    pub(crate) fn cache_usage(&self) -> (usize, usize) {
        (self.cache.bytes(), self.cache.max_bytes())
    }

    pub(super) fn load_sync(&self) -> bool {
        self.load_sync
    }
}

/// `PreStartup` system that aligns [`PictureStats`]'s cross-load texture cache budget with the
/// actual GPU selected by `wgpu` once `RenderPlugin` has inserted `RenderAdapter`/`RenderDevice`.
pub(crate) fn configure_texture_cache_budget(
    mut picture_stats: Option<ResMut<PictureStats>>,
    render_device: Option<Res<bevy::render::renderer::RenderDevice>>,
    render_adapter: Option<Res<bevy::render::renderer::RenderAdapter>>,
) {
    let Some(picture_stats) = picture_stats.as_deref_mut() else {
        return;
    };
    picture_stats.configure_for_gpu(render_device.as_deref(), render_adapter.as_deref());
}

/// What a figure's face is baked from: the files of its textures.
#[derive(Clone, Debug)]
pub(super) struct FaceBake {
    pub(super) diffuse: String,
    pub(super) mask: String,
    pub(super) age: Option<String>,
    pub(super) stubble: Option<String>,
    pub(super) emotions: [Option<String>; 2],
    pub(super) tattoo: Option<String>,
}

impl FaceBake {
    /// Drop inputs that cannot affect the baked diffuse before caching, reading or decoding them.
    /// Live expressions and age normals bind their own maps independently in `tinted_material`.
    pub(super) fn skip_unused_layers(&mut self, look: &convert::FaceLook) {
        if look.age[0] == Vec4::ZERO && look.age[1] == Vec4::ZERO && look.age[2].w == 0.0 {
            self.age = None;
        }
        if look.facial_hair_weights == [Vec4::ZERO; 2] {
            self.stubble = None;
        }
        if look.tattoo[0] == Vec4::ZERO {
            self.tattoo = None;
        }
        if self.age.is_none() || look.age[0] == Vec4::ZERO {
            self.emotions[0] = None;
        }
        // The second mask also selects brows versus beard.
        if self.stubble.is_none() && (self.age.is_none() || look.age[1] == Vec4::ZERO) {
            self.emotions[1] = None;
        }
    }
}

/// A figure's tinted bake (convert.rs), in sRGB.
fn baked(
    install: &Index,
    face: FaceBake,
    look: &convert::FaceLook,
    mip_skip: u32,
    max_side: u32,
) -> Result<Image, String> {
    let _phase = paragon_assets::profile::phase("tinted bake (pool)");
    let read = |file: &str| install.read(file).map_err(|e| e.to_string());
    let optional = |f: Option<String>| f.and_then(|f| read(&f).ok());
    let (age, stubble, tattoo) = (optional(face.age), optional(face.stubble), optional(face.tattoo));
    let emotions = face.emotions.map(optional);
    let (diffuse, mask) = (read(&face.diffuse)?, read(&face.mask)?);
    convert::tinted_face_with_mip_skip(
        &convert::FaceTextures {
            diffuse: &diffuse,
            mask: &mask,
            age: age.as_deref(),
            stubble: stubble.as_deref(),
            emotions: [emotions[0].as_deref(), emotions[1].as_deref()],
            tattoo: tattoo.as_deref(),
        },
        look,
        mip_skip,
        max_side,
    )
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

    /// Non-blocking poll: returns `Some(result)` when finished, `None` while still running on the pool.
    pub(super) fn try_take(&mut self) -> Option<Result<Vec<Image>, String>> {
        match self {
            Self::Pool(task) => match task.try_take() {
                crate::world::pool::Poll::Ready(result) => Some(result),
                crate::world::pool::Poll::Disconnected => Some(Err("its work failed".into())),
                crate::world::pool::Poll::Pending => None,
            },
            Self::Done(_) => {
                let Self::Done(result) = std::mem::replace(self, Self::Done(Err(String::new()))) else {
                    unreachable!()
                };
                Some(result)
            }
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
) -> usize {
    let mut total_bytes = 0usize;
    match made {
        Ok(made) if made.len() == handles.len() => {
            let mut cache_key = cache_key;
            for (handle, image) in handles.iter().zip(made) {
                if paragon_assets::profile::enabled() {
                    stats.record(&image);
                }
                let bytes = image_bytes(&image);
                total_bytes = total_bytes.saturating_add(bytes);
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
                total_bytes = total_bytes.saturating_add(image_bytes(&black));
                let _ = images.insert(handle.id(), black);
            }
        }
    }
    total_bytes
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
        self.find_image(name, srgb, Sampler::LINEAR_WRAP)
    }

    /// The texture `name` a material object binds to its parameter `slot`, with the sampler its pass gives that
    /// parameter ([`MaterialObject::sampler`]). All `dao_*` shaders sample authored bytes directly from `Unorm`
    /// textures and decode once into working γ=2.2 linear light.
    pub(super) fn object_image(&mut self, object: &MaterialObject, slot: &str, name: &str) -> Option<Handle<Image>> {
        self.find_image(name, false, object.sampler(slot))
    }

    /// Like [`Self::object_image`], but requests hardware `*Srgb` decoding on color slots for Bevy's
    /// `StandardMaterial` fallback.
    pub(super) fn standard_object_image(
        &mut self,
        object: &MaterialObject,
        slot: &str,
        name: &str,
    ) -> Option<Handle<Image>> {
        self.find_image(name, slot_is_color_texture(slot), object.sampler(slot))
    }

    /// TextureManager::Load 0x00845D80: core's `texture_manager_load` over the install, kept under core's
    /// `texture_cache_name` (with the decoding, sampler, and mip skip Bevy's Image holds). A name with no resource is
    /// the missing texture's own load (0x008461D4), kept under this name too (0x00846246). A blank texture (an empty
    /// name) is none here: no picture to bind.
    ///
    /// Not here, as Paragon's Loader is the one owner of its cache and reads every texture on its task pool: the
    /// loading mode (`flags`, 0x00845DC0; `allowAsync` and the queue's tests, 0x0084635F), which gives the same
    /// texture either way; the lock on the cache (0x00845E77) and the two threads' loading names (0x00845EBD); and the
    /// blank texture's own fields (0x00846032).
    fn find_image(&mut self, name: &str, srgb: bool, sampler: Sampler) -> Option<Handle<Image>> {
        let mip_skip = paragon_assets::mip_skip();
        let key = (texture_cache_name(name), srgb, sampler, mip_skip);
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        let image = match texture_manager_load(name, |f| self.install.has(f)) {
            TextureLoad::File(file) => Some(self.read_image_later(file, srgb, sampler, mip_skip)),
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
        let mip_skip = paragon_assets::mip_skip();
        let key = (Self::dds(name), srgb, sampler, mip_skip);
        if let Some(found) = self.cache.images.get(&key) {
            return found.clone();
        }
        // A texture the install has no copy of is missing now, as it was.
        let image = if self.install.has(&key.0) {
            Some(self.read_image_later(key.0.clone(), srgb, sampler, mip_skip))
        } else {
            self.cache.missing.push(format!("{}: no resource {}", key.0, key.0));
            None
        };
        self.cache.images.insert(key, image.clone());
        image
    }

    /// The texture `file` of the install, reused from the cross-load cache or read and decoded on the pool.
    fn read_image_later(&mut self, file: String, srgb: bool, sampler: Sampler, mip_skip: u32) -> Handle<Image> {
        let key = TextureKey::File(file.clone(), srgb, sampler, mip_skip);
        if let Some(hit) = self.picture_stats.get_cached(&key) {
            return hit;
        }
        self.later(Some(key), move |install| {
            read_image_sampled(install, &file, srgb, sampler, mip_skip)
        })
    }

    /// A texture `name` bound to a material object's (`material`, a .mao's name) parameter `slot`, under the sampler
    /// its pass gives that parameter ([`Self::object_image`]); DefaultState.sta's where the object does not load.
    pub(super) fn material_texture(&mut self, material: &str, slot: &str, name: &str) -> Option<Handle<Image>> {
        let lower = material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower);
        match self.object(key) {
            Some(object) => self.object_image(&object, slot, name),
            None => self.image(name, false),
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
        if !self.install.has(&file) {
            self.cache.missing.push(format!("{file}: no resource {file}"));
            self.cache.cubes.insert(file, None);
            return self.defaults.black_cube.clone();
        }
        let file_for_pool = file.clone();
        let handle = self.later(Some(cache_key), move |install| {
            let decoded = install
                .read(&file_for_pool)
                .and_then(|b| paragon_assets::Cube::decode(&b))
                .map(|cube| convert::cube_image(&cube, false));
            match decoded {
                Ok(img) => Ok(img),
                Err(e) => {
                    warn!("probe cube {file_for_pool}: {e}");
                    let mut fallback = Image::new_fill(
                        bevy::render::render_resource::Extent3d {
                            width: 1,
                            height: 1,
                            depth_or_array_layers: 6,
                        },
                        bevy::render::render_resource::TextureDimension::D2,
                        &[0, 0, 0, 255],
                        bevy::render::render_resource::TextureFormat::Rgba8Unorm,
                        RenderAssetUsages::RENDER_WORLD,
                    );
                    fallback.texture_view_descriptor = Some(bevy::render::render_resource::TextureViewDescriptor {
                        dimension: Some(bevy::render::render_resource::TextureViewDimension::Cube),
                        ..default()
                    });
                    Ok(fallback)
                }
            }
        });
        self.cache.cubes.insert(file, Some(handle.clone()));
        handle
    }

    /// A tinted sRGB bake made on the pool and retained in the bounded cross-load texture cache under `cache_key`.
    pub(super) fn bake(&mut self, cache_key: String, face: FaceBake, look: &convert::FaceLook) -> Handle<Image> {
        let mip_skip = paragon_assets::mip_skip();
        let max_side = self.picture_stats.max_baked_face_side;
        let key = TextureKey::Bake(cache_key, mip_skip);
        if let Some(hit) = self.picture_stats.get_cached(&key) {
            return hit;
        }
        let look = look.clone();
        self.later(Some(key), move |install| {
            baked(install, face, &look, mip_skip, max_side)
        })
    }
}

/// The sampler of a picture as Bevy's `Image` holds it (render/state.rs's [`Sampler`]: in Bevy the sampler belongs to
/// the `Image`, so it is part of the loader's key for a picture).
fn picture_sampler(sampler: Sampler) -> ImageSampler {
    ImageSampler::Descriptor(sampler.descriptor())
}

/// A texture of the game's (`<name>.dds`), with optional sRGB decoding and DefaultState.sta's linear tiling sampler.
pub fn read_image(install: &Index, file: &str, srgb: bool) -> Result<Image, String> {
    read_image_sampled(install, file, srgb, Sampler::LINEAR_WRAP, paragon_assets::mip_skip())
}

/// [`read_image`] with the sampler a material object's pass gives its texture unit (`MaterialObject::sampler`).
pub(crate) fn read_image_with_sampler(
    install: &Index,
    file: &str,
    srgb: bool,
    sampler: Sampler,
) -> Result<Image, String> {
    read_image_sampled(install, file, srgb, sampler, paragon_assets::mip_skip())
}

/// [`read_image`] with the sampler its pass gives it and the texture quality's mip skip.
fn read_image_sampled(
    install: &Index,
    file: &str,
    srgb: bool,
    sampler: Sampler,
    mip_skip: u32,
) -> Result<Image, String> {
    let _phase = paragon_assets::profile::phase("read_image (Bevy dds decode)");
    let bytes = install.read(file).map_err(|e| e.to_string())?;
    if (file.contains("_pbr_normal.") || file.contains("_pbr_normal_")) && lacks_alpha(&bytes) {
        warn!("{file} has no X in its alpha: a standard normal map is named _pbr_normalgl or _pbr_normaldx");
    }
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
        let mut image = convert::with_mips_skipped(&picture, format, srgb, mip_skip, |_| {});
        image.sampler = picture_sampler(sampler);
        return Ok(image);
    }
    // By the file's own extension: TextureManager::Load 0x00845D80 takes a .tga, .png or .jpg where there is no .dds.
    let extension = file.rsplit_once('.').map_or("dds", |(_, extension)| extension);
    let mut image = Image::from_buffer(
        &bytes,
        ImageType::Extension(extension),
        CompressedImageFormats::BC,
        srgb,
        // The pass's sampler: most of the game's textures tile (a wall's coordinates run from -4.9 to 3.75), as its
        // states' samplers wrap; Bevy's linear sampler clamps at the edge, which smears the last texel across.
        picture_sampler(sampler),
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|e| e.to_string())?;
    if mip_skip > 0 {
        trim_bc_mips(&mut image, mip_skip);
    }
    Ok(image)
}

/// Whether a DDS file is a two-channel BC5, or its alpha is solid. A BC7 file, which core does not decode, passes.
fn lacks_alpha(dds: &[u8]) -> bool {
    /// The side of the picture looked at: enough to tell a solid alpha from a normal map's X.
    const SIDE: u32 = 64;
    /// Where the extended header of a `DX10` file starts, with its DXGI_FORMAT.
    const DXGI_FORMAT: std::ops::Range<usize> = 128..132;
    /// DXGI_FORMAT_BC5_TYPELESS, _UNORM and _SNORM.
    const BC5: std::ops::RangeInclusive<u32> = 82..=84;
    let two_channel = paragon_formats::dds::describe(dds).is_some_and(|file| match file.format.as_str() {
        "BC5U" => true,
        "DX10" => dds
            .get(DXGI_FORMAT)
            .and_then(|format| format.try_into().ok())
            .is_some_and(|format| BC5.contains(&u32::from_le_bytes(format))),
        _ => false,
    });
    two_channel
        || paragon_formats::dds::decode(dds, SIDE)
            .is_some_and(|picture| picture.rgba.as_chunks::<4>().0.iter().all(|texel| texel[3] == u8::MAX))
}

/// Drops up to `mip_skip` top mip levels from a 2D single-layer block-compressed image in place while the halved
/// dimensions stay multiples of the block size (matching DAO's `0x0084BFA0` BC mip-skip loop).
fn trim_bc_mips(image: &mut Image, mip_skip: u32) {
    use bevy::render::render_resource::TextureDimension;

    let desc = &image.texture_descriptor;
    if mip_skip == 0
        || desc.dimension != TextureDimension::D2
        || desc.size.depth_or_array_layers != 1
        || !desc.format.is_bcn()
    {
        return;
    }
    let (bw, bh) = desc.format.block_dimensions();
    let Some(block_bytes) = desc.format.block_copy_size(None).map(|n| n as usize) else {
        return;
    };
    let Some(data) = image.data.as_mut() else {
        return;
    };
    let mut w = desc.size.width;
    let mut h = desc.size.height;
    let mut mips = desc.mip_level_count;
    let mut offset = 0usize;
    for _ in 0..mip_skip {
        if mips <= 1 {
            break;
        }
        let (nw, nh) = (w / 2, h / 2);
        if nw == 0 || nh == 0 || !nw.is_multiple_of(bw) || !nh.is_multiple_of(bh) {
            break;
        }
        let blocks_x = w.div_ceil(bw) as usize;
        let blocks_y = h.div_ceil(bh) as usize;
        let Some(mip_bytes) = blocks_x.checked_mul(blocks_y).and_then(|n| n.checked_mul(block_bytes)) else {
            break;
        };
        let Some(next_offset) = offset.checked_add(mip_bytes) else {
            break;
        };
        if next_offset >= data.len() {
            break;
        }
        offset = next_offset;
        w = nw;
        h = nh;
        mips -= 1;
    }
    if offset > 0 {
        data.drain(..offset);
        image.texture_descriptor.size.width = w;
        image.texture_descriptor.size.height = h;
        image.texture_descriptor.mip_level_count = mips;
    }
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
    let size = usize::try_from(width.checked_mul(height)?.checked_mul(depth)?).ok()?;
    let end = 128usize.checked_add(size)?;
    let data = bytes.get(128..end)?.to_vec();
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
    fn diffuse_bake_keeps_only_the_masks_used_by_age_and_facial_hair() {
        let all = super::FaceBake {
            diffuse: "skin".into(),
            mask: "tint".into(),
            age: Some("age".into()),
            stubble: Some("stubble".into()),
            emotions: [Some("first".into()), Some("second".into())],
            tattoo: Some("tattoo".into()),
        };
        let mut look = crate::convert::FaceLook {
            tint: [Vec4::ONE; 10],
            facial_hair_colour: Vec3::ONE,
            facial_hair_weights: [Vec4::ZERO; 2],
            age: [Vec4::ZERO; 6],
            tattoo: [Vec4::ZERO; 5],
        };
        look.age[3] = Vec4::ONE; // Normal map only.
        let mut face = all.clone();
        face.skip_unused_layers(&look);
        assert!(face.age.is_none() && face.stubble.is_none() && face.tattoo.is_none());
        assert_eq!(face.emotions, [None, None]);

        look.age[2].w = 0.5;
        look.facial_hair_weights[1] = Vec4::X;
        let mut face = all.clone();
        face.skip_unused_layers(&look);
        assert_eq!(face.age, all.age);
        assert_eq!(face.stubble, all.stubble);
        assert_eq!(face.emotions, [None, all.emotions[1].clone()]);

        look.age[0] = Vec4::X;
        look.age[1] = Vec4::W;
        look.facial_hair_weights = [Vec4::ZERO; 2];
        look.tattoo[0] = Vec4::Z;
        let mut face = all.clone();
        face.skip_unused_layers(&look);
        assert_eq!(face.emotions, all.emotions);
        assert_eq!(face.tattoo, all.tattoo);
    }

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
        use super::{GpuMemory, budget_for_gpu_memory, max_baked_face_side_for_gpu};
        const MIB: usize = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;
        assert_eq!(budget_for_gpu_memory(None), 1024 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(GIB))), 0);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(4 * GIB))), 0);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(6 * GIB))), 768 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(8 * GIB))), 1024 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(12 * GIB))), 3072 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(24 * GIB))), 6144 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Dedicated(48 * GIB))), 8192 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Unified(8 * GIB))), 0);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Unified(16 * GIB))), 2048 * MIB);
        assert_eq!(budget_for_gpu_memory(Some(GpuMemory::Unified(64 * GIB))), 8192 * MIB);

        assert_eq!(max_baked_face_side_for_gpu(None), 1024);
        assert_eq!(max_baked_face_side_for_gpu(Some(GpuMemory::Dedicated(8 * GIB))), 1024);
        assert_eq!(max_baked_face_side_for_gpu(Some(GpuMemory::Dedicated(12 * GIB))), 2048);
        assert_eq!(max_baked_face_side_for_gpu(Some(GpuMemory::Unified(16 * GIB))), 1024);
        assert_eq!(max_baked_face_side_for_gpu(Some(GpuMemory::Unified(32 * GIB))), 2048);
    }

    #[test]
    fn configure_for_gpu_updates_auto_budget_and_preserves_explicit_override() {
        use super::GpuMemory;
        const MIB: usize = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;

        let mut auto = PictureStats::new(None, false);
        assert_eq!(auto.cache_usage().1, 1024 * MIB);
        assert_eq!(
            auto.apply_gpu_memory_budget(Some(GpuMemory::Dedicated(8 * GIB))),
            Some(1024 * MIB)
        );
        assert_eq!(auto.cache_usage().1, 1024 * MIB);
        assert_eq!(auto.max_baked_face_side, 1024);
        assert_eq!(
            auto.apply_gpu_memory_budget(Some(GpuMemory::Dedicated(16 * GIB))),
            Some(4096 * MIB)
        );
        assert_eq!(auto.cache_usage().1, 4096 * MIB);
        assert_eq!(auto.max_baked_face_side, 2048);
        assert_eq!(
            auto.apply_gpu_memory_budget(Some(GpuMemory::Unified(16 * GIB))),
            Some(2048 * MIB)
        );
        assert_eq!(
            auto.apply_gpu_memory_budget(Some(GpuMemory::Dedicated(4 * GIB))),
            Some(0)
        );
        assert_eq!(auto.cache_usage().1, 0);

        let mut overridden = PictureStats::new(Some(384), false);
        assert_eq!(overridden.cache_usage().1, 384 * MIB);
        assert_eq!(
            overridden.apply_gpu_memory_budget(Some(GpuMemory::Dedicated(24 * GIB))),
            None
        );
        assert_eq!(overridden.cache_usage().1, 384 * MIB);
        assert_eq!(overridden.max_baked_face_side, 2048);

        let mut disabled = PictureStats::new(Some(0), true);
        assert_eq!(disabled.cache_usage().1, 0);
        assert_eq!(
            disabled.apply_gpu_memory_budget(Some(GpuMemory::Dedicated(24 * GIB))),
            None
        );
        assert_eq!(disabled.cache_usage().1, 0);
    }

    #[test]
    fn pre_startup_system_configures_auto_budget_and_leaves_override_alone() {
        const MIB: usize = 1024 * 1024;
        let mut app = App::new();
        app.insert_resource(PictureStats::new(None, false))
            .add_systems(PreStartup, super::configure_texture_cache_budget);
        app.world_mut().run_schedule(PreStartup);
        let budget = app.world().resource::<PictureStats>().cache_usage().1;
        assert!(
            budget == 0 || (256 * MIB..=8192 * MIB).contains(&budget),
            "auto-configured budget {budget} outside expected bounds"
        );

        let mut override_app = App::new();
        override_app
            .insert_resource(PictureStats::new(Some(128), false))
            .add_systems(PreStartup, super::configure_texture_cache_budget);
        override_app.world_mut().run_schedule(PreStartup);
        assert_eq!(
            override_app.world().resource::<PictureStats>().cache_usage().1,
            128 * MIB
        );
    }

    #[test]
    fn vram_pressure_thresholds_trim_half_at_70_pct_clear_at_80_pct_and_teardown_clears_at_65_pct() {
        use super::{pressure_target_bytes, teardown_should_clear};
        const GIB: u64 = 1024 * 1024 * 1024;
        let cache = 1000;
        assert_eq!(pressure_target_bytes(0, 0, cache), None);
        assert_eq!(pressure_target_bytes(8 * GIB, 8 * GIB, 0), None);
        assert_eq!(pressure_target_bytes(69, 100, cache), None);
        assert_eq!(pressure_target_bytes(70, 100, cache), Some(500));
        assert_eq!(pressure_target_bytes(79, 100, cache), Some(500));
        assert_eq!(pressure_target_bytes(80, 100, cache), Some(0));
        assert_eq!(pressure_target_bytes(100, 100, cache), Some(0));

        assert!(!teardown_should_clear(0, 0, cache));
        assert!(!teardown_should_clear(8 * GIB, 8 * GIB, 0));
        assert!(!teardown_should_clear(64, 100, cache));
        assert!(teardown_should_clear(65, 100, cache));
        assert!(teardown_should_clear(90, 100, cache));
    }

    #[test]
    fn put_pictures_caches_succeeded_textures_and_skips_errors() {
        use super::{TextureKey, put_pictures};
        let mut images = Assets::<Image>::default();
        let mut stats = PictureStats::default();
        let ok_handle = images.reserve_handle();
        let ok_key = TextureKey::File("test.dds".into(), true, crate::render::state::Sampler::LINEAR_WRAP, 0);
        put_pictures(
            &mut images,
            &mut stats,
            std::slice::from_ref(&ok_handle),
            Some(ok_key.clone()),
            Ok(vec![Image::default()]),
        );
        assert_eq!(stats.get_cached(&ok_key), Some(ok_handle));

        stats.clear();
        assert_eq!(stats.get_cached(&ok_key), None);

        let err_handle = images.reserve_handle();
        let err_key = TextureKey::File(
            "missing.dds".into(),
            true,
            crate::render::state::Sampler::LINEAR_WRAP,
            0,
        );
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
    fn trim_bc_mips_drops_top_mips_for_bc1_and_bc3_and_stops_at_block_limit() {
        use super::trim_bc_mips;
        use bevy::asset::RenderAssetUsages;
        use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

        let make_bc = |width: u32, height: u32, format: TextureFormat, mip_bytes: &[(usize, u8)]| {
            let mut data = Vec::new();
            for &(len, byte) in mip_bytes {
                data.extend(std::iter::repeat_n(byte, len));
            }
            let mut img = Image::new(
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                data,
                format,
                RenderAssetUsages::RENDER_WORLD,
            );
            img.texture_descriptor.mip_level_count = mip_bytes.len() as u32;
            img
        };

        // BC1 (8 bytes / 4x4 block): 16x16 (128 B) -> 8x8 (32 B) -> 4x4 (8 B).
        let mut bc1 = make_bc(
            16,
            16,
            TextureFormat::Bc1RgbaUnorm,
            &[(128, 0x11), (32, 0x22), (8, 0x33)],
        );
        trim_bc_mips(&mut bc1, 1);
        assert_eq!(
            (bc1.texture_descriptor.size.width, bc1.texture_descriptor.size.height),
            (8, 8)
        );
        assert_eq!(bc1.texture_descriptor.mip_level_count, 2);
        let data = bc1.data.as_deref().unwrap();
        assert_eq!(data.len(), 40);
        assert!(data[..32].iter().all(|&b| b == 0x22));
        assert!(data[32..].iter().all(|&b| b == 0x33));

        // Skipping again reaches 4x4 (1 mip); a further skip is a no-op.
        trim_bc_mips(&mut bc1, 2);
        assert_eq!(
            (bc1.texture_descriptor.size.width, bc1.texture_descriptor.size.height),
            (4, 4)
        );
        assert_eq!(bc1.texture_descriptor.mip_level_count, 1);
        assert_eq!(bc1.data.as_deref(), Some([0x33; 8].as_slice()));

        // BC3 (16 bytes / 4x4 block): 16x16 (256 B) -> 8x8 (64 B) -> 4x4 (16 B).
        let mut bc3 = make_bc(
            16,
            16,
            TextureFormat::Bc3RgbaUnormSrgb,
            &[(256, 0xAA), (64, 0xBB), (16, 0xCC)],
        );
        trim_bc_mips(&mut bc3, 1);
        assert_eq!(
            (bc3.texture_descriptor.size.width, bc3.texture_descriptor.size.height),
            (8, 8)
        );
        assert_eq!(bc3.texture_descriptor.mip_level_count, 2);
        let data = bc3.data.as_deref().unwrap();
        assert_eq!(data.len(), 80);
        assert!(data[..64].iter().all(|&b| b == 0xBB));
        assert!(data[64..].iter().all(|&b| b == 0xCC));

        // 8x4 BC3: halving height gives 2 (not a multiple of 4), so trimming stops immediately.
        let mut small = make_bc(8, 4, TextureFormat::Bc3RgbaUnorm, &[(32, 0x55), (16, 0x66)]);
        trim_bc_mips(&mut small, 1);
        assert_eq!(
            (
                small.texture_descriptor.size.width,
                small.texture_descriptor.size.height
            ),
            (8, 4)
        );
        assert_eq!(small.texture_descriptor.mip_level_count, 2);
        assert_eq!(small.data.as_deref().unwrap().len(), 48);

        // Uncompressed 2D image is untouched.
        let mut plain = Image::new_fill(
            Extent3d {
                width: 16,
                height: 16,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[1, 2, 3, 4],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::RENDER_WORLD,
        );
        plain.texture_descriptor.mip_level_count = 2;
        let orig_len = plain.data.as_ref().unwrap().len();
        trim_bc_mips(&mut plain, 1);
        assert_eq!(plain.texture_descriptor.size.width, 16);
        assert_eq!(plain.texture_descriptor.mip_level_count, 2);
        assert_eq!(plain.data.as_ref().unwrap().len(), orig_len);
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
        let mut clamp_states = [None; paragon_assets::SAMPLER_STATE_COUNT];
        // SAMP_ADDRESS_U/V/W = TEXADD_CLAMP (2); MAG/MIN/MIP = TEXFILT_LINEAR (7).
        clamp_states[0] = Some(2);
        clamp_states[1] = Some(2);
        clamp_states[2] = Some(2);
        clamp_states[3] = Some(7);
        clamp_states[4] = Some(7);
        clamp_states[5] = Some(7);
        for (sampler, mode) in [
            (Sampler::LINEAR_WRAP, ImageAddressMode::Repeat),
            (Sampler::of(&clamp_states), ImageAddressMode::ClampToEdge),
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

#[cfg(test)]
mod pbr_normal_tests {
    use super::lacks_alpha;

    const BC5_UNORM: u32 = 83;
    const BC7_UNORM: u32 = 98;

    /// A DDS header with its fields set by their offsets, then `pixels`.
    fn dds(fields: &[(usize, u32)], pixels: &[u8]) -> Vec<u8> {
        let mut file = vec![0; 128];
        file[..4].copy_from_slice(b"DDS ");
        for &(at, value) in fields {
            file[at..at + 4].copy_from_slice(&value.to_le_bytes());
        }
        file.extend_from_slice(pixels);
        file
    }

    #[test]
    fn a_standard_normal_map_under_the_game_layouts_name_is_noticed() {
        let plain = |alphas: [u8; 2]| {
            let [a, b] = alphas;
            let masks = [(92, 0xFF_0000), (96, 0xFF00), (100, 0xFF), (104, 0xFF00_0000)];
            // The size, height, width, and a 32-bit pixel format with alpha.
            let size = [(4, 124), (12, 1), (16, 2), (76, 32), (80, 0x41), (88, 32)];
            dds(&[&size[..], &masks[..]].concat(), &[255, 128, 128, a, 255, 128, 128, b])
        };
        assert!(lacks_alpha(&plain([255, 255])));
        assert!(!lacks_alpha(&plain([255, 128])));

        let packed = |code: &[u8; 4], format: u32| {
            let code = u32::from_le_bytes(*code);
            let size = [(4, 124), (12, 4), (16, 4), (76, 32), (80, 4), (84, code)];
            dds(&size, &[&format.to_le_bytes()[..], &[0; 32]].concat())
        };
        assert!(lacks_alpha(&packed(b"ATI2", 0)));
        assert!(lacks_alpha(&packed(b"DX10", BC5_UNORM)));
        assert!(!lacks_alpha(&packed(b"DX10", BC7_UNORM)));
    }
}
