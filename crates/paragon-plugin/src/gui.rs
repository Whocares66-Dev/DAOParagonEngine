//! Direct engine ECS resources and first-class Scaleform GUI modding API.
//!
//! Exposes Paragon's live engine resources (`Install`, `SharedTree`, `RegisteredPortraits`, `PortraitNames`,
//! `PointerOverGui`, `GuiTaken`) directly to Bevy mod systems without proxy copies, and provides [`ModScaleform`]
//! for hosting custom `.swf` movies, loading child `.swf` clips into vanilla movies, patching `.gfx`/`.swf` bytecode
//! on load, and handling `ExternalInterface` / `fscommand` / `img://` callbacks.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};

use bevy_ecs::resource::Resource;
use bevy_ecs::world::World;
use bevy_input::mouse::MouseButton;
use paragon_assets::Index;
use paragon_assets::atlas::Image as GuiImage;
use paragon_core::gui::tree::Tree;

/// Live asset index over the Dragon Age install, override folders, and ERFs.
#[derive(Resource, Clone)]
pub struct Install(pub Arc<Index>);

impl Install {
    /// The install a world holds, shared; none before it is read.
    pub fn of(world: &World) -> Option<Arc<Index>> {
        world.get_resource::<Self>().map(|i| i.0.clone())
    }
}

/// Shared Scaleform GUI data tree (`SharedTree`), holding all movie tokens, open screens, options, key lists, and
/// pending movie invokes.
#[derive(Resource, Clone, Default)]
pub struct SharedTree(pub Arc<Mutex<Tree>>);

impl SharedTree {
    pub fn lock(&self) -> MutexGuard<'_, Tree> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

/// Live dynamic `img://` picture registry (portraits and mod-registered textures, lowercase key without extension).
#[derive(Resource, Clone, Default)]
pub struct RegisteredPortraits(pub Arc<Mutex<HashMap<String, GuiImage>>>);

use bevy_ecs::reflect::ReflectResource;

/// Map from creature object ID to its active `Portrait` token name (rendered or static override).
#[derive(Resource, Default, Debug, bevy_reflect::Reflect)]
#[reflect(Resource)]
pub struct PortraitNames(pub HashMap<u32, String>);

/// The pointer and the game's interface this frame: whether the pointer rests over any visible Scaleform movie or
/// interactive mod overlay, plus the creature hovered on the party portrait bar and cursor requests.
#[derive(Resource)]
pub struct PointerOverGui {
    pub over: bool,
    pub targeted_player: Option<u32>,
    pub cursor: String,
    pub asked: Vec<String>,
}

impl Default for PointerOverGui {
    fn default() -> Self {
        Self {
            over: false,
            targeted_player: None,
            cursor: paragon_core::input::cursor::STANDARD.to_owned(),
            asked: Vec::new(),
        }
    }
}

/// Whether the game's interface consumed this frame's click or holds a mouse button press.
#[derive(Resource, Default, PartialEq, Eq)]
pub struct GuiTaken(pub bool, pub [bool; 3]);

/// Global resolution-independent UI scaling settings shared across Scaleform movies and mod HUDs.
///
/// When `auto` is enabled (the default), every `NoScale` Scaleform movie scales automatically with
/// the viewport so the HUD and menus keep the same visual proportion across 720p, 1080p, 1440p, 4K,
/// 5K, and ultrawide displays. Setting `auto = false` restores the original 2009 `1:1` pixel sizing.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct UiScale {
    /// Automatic resolution-independent scaling (keeps virtual stage height constant across resolutions).
    pub auto: bool,
    /// Additional user scale multiplier applied on top of automatic scaling (`1.0` = default 100%).
    pub user_scale: f64,
}

impl Default for UiScale {
    fn default() -> Self {
        Self {
            auto: true,
            user_scale: 1.0,
        }
    }
}

impl UiScale {
    /// Reads an optional `PARAGON_UI_SCALE` environment override (`"original"` / `"legacy"` / `"off"`
    /// disables automatic scaling; a number such as `"1.15"` or percentage such as `"85%"` sets
    /// `user_scale`), falling back to [`Self::default`].
    pub fn from_env() -> Self {
        Self::parse_env(std::env::var("PARAGON_UI_SCALE").ok().as_deref()).unwrap_or_default()
    }

    /// Parses a `PARAGON_UI_SCALE` value string, returning `None` if absent or invalid.
    pub fn parse_env(raw: Option<&str>) -> Option<Self> {
        let trimmed = raw?.trim();
        if trimmed.is_empty() {
            return None;
        }
        if trimmed.eq_ignore_ascii_case("legacy")
            || trimmed.eq_ignore_ascii_case("original")
            || trimmed.eq_ignore_ascii_case("off")
            || trimmed.eq_ignore_ascii_case("none")
        {
            return Some(Self {
                auto: false,
                user_scale: 1.0,
            });
        }
        let scale = if let Some(pct) = trimmed.strip_suffix('%') {
            pct.trim().parse::<f64>().ok().map(|p| p / 100.0)
        } else {
            trimmed.parse::<f64>().ok()
        }?;
        if !scale.is_finite() || scale <= 0.0 {
            return None;
        }
        Some(Self {
            auto: true,
            user_scale: scale.clamp(0.5, 2.0),
        })
    }

    /// Computes Ruffle's `ViewportDimensions::scale_factor` for a physical `viewport`.
    pub fn factor_for(&self, viewport: (u32, u32)) -> f64 {
        if self.auto {
            paragon_gui::scale::auto_ui_scale(viewport, self.user_scale)
        } else {
            paragon_gui::scale::legacy_view_scale(viewport)
        }
    }

    /// Computes the effective virtual stage size (`Stage.width`, `Stage.height`) for a physical `viewport`.
    pub fn stage_size_for(&self, viewport: (u32, u32)) -> (u32, u32) {
        paragon_gui::scale::ui_stage_size(viewport, self.factor_for(viewport))
    }
}

/// Independent PC Scaleform font scale multiplier in percent (`85..=150`, default `100` = `1.0x`), layered on top
/// of [`UiScale`].
///
/// Scales all embedded vector fonts (`$BodyFont` / `"Dragon Text"`, `$TitleFont` / `"Nogard"`, and inline movie
/// `DefineFont2`/`DefineFont3` subsets) on PC movies independently of resolution-independent UI scaling, while
/// leaving console (`gp_*` / `radialquickbar`) movies at their authored `1.0x` TV font size.
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub struct UiFontScale(pub u16);

impl UiFontScale {
    pub const MIN: u16 = 85;
    pub const DEFAULT: u16 = 100;
    pub const MAX: u16 = 150;

    /// Returns the font scale percentage clamped to [`Self::MIN`]..=[`Self::MAX`].
    #[must_use]
    pub const fn clamped(self) -> u16 {
        if self.0 < Self::MIN {
            Self::MIN
        } else if self.0 > Self::MAX {
            Self::MAX
        } else {
            self.0
        }
    }

    /// Floating-point multiplier (`1.0` at [`Self::DEFAULT`], `1.25` at `125`, `1.5` at `150`).
    #[must_use]
    pub fn scale_factor(self) -> f64 {
        f64::from(self.clamped()) / f64::from(Self::DEFAULT)
    }
}

impl Default for UiFontScale {
    fn default() -> Self {
        Self(Self::DEFAULT)
    }
}

impl GuiTaken {
    /// Whether the interface took the press of this mouse button that is held, or was released this frame.
    pub fn took_press(&self, button: MouseButton) -> bool {
        match button {
            MouseButton::Left => self.1[0],
            MouseButton::Right => self.1[1],
            MouseButton::Middle => self.1[2],
            _ => false,
        }
    }
}

/// ActionScript 2 value passed across `ExternalInterface` and `fscommand` without requiring Ruffle types in mod crates.
#[derive(Clone, Debug, PartialEq)]
pub enum ScaleformValue {
    Undefined,
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<Self>),
}

impl ScaleformValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::String(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Number(n) => Some(*n),
            Self::String(s) => s.trim().parse().ok(),
            _ => None,
        }
    }
}

/// Optional `_root.fsc_retval` / `_root.fsc_retval2` reply from an `fscommand` handler.
#[derive(Clone, Debug, PartialEq)]
pub struct ScaleformReply(pub ScaleformValue, pub Option<ScaleformValue>);

impl From<ScaleformValue> for ScaleformReply {
    fn from(value: ScaleformValue) -> Self {
        Self(value, None)
    }
}

/// Stage scaling mode for a standalone mod SWF movie.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleformScaleMode {
    /// Vanilla DAO layout (`StageScaleMode::NoScale` with `view_scale`).
    #[default]
    NoScale,
    /// Aspect-preserving stage fit (`StageScaleMode::ShowAll`, as used by `DAOTurnBased`'s `turnorder.swf`).
    ShowAll,
}

/// Specification for a standalone mod-hosted `.swf` movie.
#[derive(Clone, Debug)]
pub struct ModMovieSpec {
    /// Unique movie name (e.g., `"turnorder"`).
    pub name: String,
    /// Uncompressed or compressed SWF 8 bytes (`FWS`/`CWS`/`GFX`/`CFX`).
    pub swf: Vec<u8>,
    /// Stage scaling mode.
    pub scale_mode: ScaleformScaleMode,
    /// Whether the movie starts visible.
    pub visible: bool,
    /// Whether this movie behaves as a non-modal HUD layer (does not steal keyboard focus from exploration/combat).
    pub is_hud: bool,
    /// When `true`, the movie is suppressed during screenshot capture frames (e.g., Photo Cam control panel).
    pub hide_in_screenshots: bool,
}

/// Child `.swf` clip automatically loaded into a host movie whenever that host movie starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModChildMovieLoad {
    /// Host movie name (e.g., `"tactics"`).
    pub parent_movie: String,
    /// Clip instance created on `_root` (e.g., `"TurnBasedTactics_mc"`).
    pub clip_name: String,
    /// Virtual SWF filename loaded via `loadMovie` (e.g., `"turnbased_tactics.swf"`).
    pub swf_name: String,
}

/// Queued ActionScript invocation against any open movie (vanilla or mod-hosted).
#[derive(Clone, Debug, PartialEq)]
pub struct ModMovieInvoke {
    pub movie: String,
    pub target: String,
    pub method: String,
    pub args: Vec<ScaleformValue>,
}

/// Queued interface sound request serviced by the host's `InterfaceSounds`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModSoundRequest {
    /// `sound_gui` table row + column (`"Click"`, `"MouseOver"`, etc.).
    GuiSound { row: i32, column: String },
    /// Raw FMOD event path (`PlaySound`).
    Event(String),
}

/// In-memory SWF bytecode transformer invoked on movie conversion `(movie_name, swf_bytes) -> swf_bytes`.
pub type MoviePatchFn = Arc<dyn Fn(&str, Vec<u8>) -> Vec<u8> + Send + Sync>;

/// `ExternalInterface.call` handler `(movie_name, call_name, args) -> Some(return_value)` if handled.
pub type ExternalHandlerFn = Arc<dyn Fn(&str, &str, &[ScaleformValue]) -> Option<ScaleformValue> + Send + Sync>;

/// `fscommand` handler `(movie_name, command, args) -> Some(reply)` if handled (`None` means not handled).
pub type FsCommandHandlerFn = Arc<dyn Fn(&str, &str, &str) -> Option<Option<ScaleformReply>> + Send + Sync>;

/// Dynamic `img://` picture provider `(name) -> Some(image)` if handled.
pub type ImageProviderFn = Arc<dyn Fn(&str) -> Option<GuiImage> + Send + Sync>;

struct KeyedEntry<T> {
    id: String,
    priority: i32,
    value: T,
}

fn insert_keyed<T>(entries: &mut Vec<KeyedEntry<T>>, id: String, priority: i32, value: T) {
    entries.retain(|e| e.id != id);
    entries.push(KeyedEntry { id, priority, value });
    entries.sort_by_key(|e| e.priority);
}

struct PatchEntry {
    id: String,
    target_movie: Option<String>,
    priority: i32,
    value: MoviePatchFn,
}

impl PatchEntry {
    fn applies_to(&self, movie_name: &str) -> bool {
        self.target_movie
            .as_deref()
            .is_none_or(|target| target.eq_ignore_ascii_case(movie_name))
    }
}

#[derive(Default)]
struct ModScaleformState {
    movies: Vec<ModMovieSpec>,
    movies_revision: u64,
    child_swfs: HashMap<String, Arc<Vec<u8>>>,
    child_loads: Vec<ModChildMovieLoad>,
    invokes: Vec<ModMovieInvoke>,
    sounds: Vec<ModSoundRequest>,
    patches: Vec<PatchEntry>,
    external_handlers: Vec<KeyedEntry<ExternalHandlerFn>>,
    fscommand_handlers: Vec<KeyedEntry<FsCommandHandlerFn>>,
    image_providers: Vec<KeyedEntry<ImageProviderFn>>,
    patch_generation: u64,
    screenshot_suppressed: bool,
}

/// Composable Scaleform movie hosting, SWF bytecode patching, `ExternalInterface`/`fscommand` dispatch, and `img://`
/// texture provider registry shared between mods and Paragon's Ruffle host.
#[derive(Resource, Clone, Default)]
pub struct ModScaleform(Arc<Mutex<ModScaleformState>>);

impl ModScaleform {
    fn lock(&self) -> MutexGuard<'_, ModScaleformState> {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Registers or replaces a standalone `.swf` movie hosted by Paragon's Ruffle layer.
    pub fn register_movie(&self, spec: ModMovieSpec) {
        let mut s = self.lock();
        if let Some(existing) = s.movies.iter_mut().find(|m| m.name == spec.name) {
            *existing = spec;
        } else {
            s.movies.push(spec);
        }
        s.movies_revision = s.movies_revision.wrapping_add(1);
    }

    /// Removes a previously registered standalone `.swf` movie (used for fault cleanup & hot-reload).
    pub fn unregister_movie(&self, name: &str) {
        let mut s = self.lock();
        let before = s.movies.len();
        s.movies.retain(|m| m.name != name);
        if s.movies.len() != before {
            s.movies_revision = s.movies_revision.wrapping_add(1);
        }
    }

    /// Monotonic revision bumped whenever standalone mod movie registrations or SWF bytes change.
    pub fn movies_revision(&self) -> u64 {
        self.lock().movies_revision
    }

    /// Sets visibility of a registered standalone mod movie.
    pub fn set_movie_visible(&self, name: &str, visible: bool) {
        let mut s = self.lock();
        if let Some(movie) = s.movies.iter_mut().find(|m| m.name == name) {
            movie.visible = visible;
        }
    }

    /// Returns whether a registered standalone mod movie is currently marked visible.
    pub fn is_movie_visible(&self, name: &str) -> bool {
        self.lock()
            .movies
            .iter()
            .find(|m| m.name == name)
            .is_some_and(|m| m.visible)
    }

    /// Snapshot of all registered standalone mod movie specs.
    pub fn movies_snapshot(&self) -> Vec<ModMovieSpec> {
        self.lock().movies.clone()
    }

    /// Replaces the SWF bytes of a registered standalone mod movie and bumps the patch generation for live-reload.
    pub fn reload_movie_swf(&self, name: &str, swf: Vec<u8>) -> bool {
        let mut s = self.lock();
        let Some(movie) = s.movies.iter_mut().find(|m| m.name == name) else {
            return false;
        };
        movie.swf = swf;
        s.movies_revision = s.movies_revision.wrapping_add(1);
        s.patch_generation = s.patch_generation.wrapping_add(1);
        true
    }

    /// Suppresses or restores mod movies flagged `hide_in_screenshots: true` during screenshot capture frames.
    pub fn set_screenshot_suppressed(&self, suppressed: bool) {
        self.lock().screenshot_suppressed = suppressed;
    }

    /// True while screenshot capture is suppressing `hide_in_screenshots` mod movies.
    pub fn is_screenshot_suppressed(&self) -> bool {
        self.lock().screenshot_suppressed
    }

    /// Inspection helpers for remote debugging (`paragon/mods`).
    pub fn patch_descriptors(&self) -> Vec<(String, i32)> {
        self.lock().patches.iter().map(|e| (e.id.clone(), e.priority)).collect()
    }

    pub fn external_handler_descriptors(&self) -> Vec<(String, i32)> {
        self.lock()
            .external_handlers
            .iter()
            .map(|e| (e.id.clone(), e.priority))
            .collect()
    }

    pub fn fscommand_handler_descriptors(&self) -> Vec<(String, i32)> {
        self.lock()
            .fscommand_handlers
            .iter()
            .map(|e| (e.id.clone(), e.priority))
            .collect()
    }

    /// Registers virtual SWF bytes served whenever any movie calls `loadMovie(filename)`.
    pub fn register_child_swf(&self, filename: impl Into<String>, swf: Vec<u8>) {
        let key = filename.into().to_ascii_lowercase();
        self.lock().child_swfs.insert(key, Arc::new(swf));
    }

    /// Removes a registered virtual child SWF by filename (case-insensitive).
    pub fn remove_child_swf(&self, filename: &str) {
        let key = filename.to_ascii_lowercase();
        self.lock().child_swfs.remove(&key);
    }

    /// Looks up virtual SWF bytes by filename (case-insensitive).
    pub fn child_swf(&self, filename: &str) -> Option<Arc<Vec<u8>>> {
        let key = filename.to_ascii_lowercase();
        self.lock().child_swfs.get(&key).cloned()
    }

    /// Declares that whenever `parent_movie` opens, the host should create `_root.<clip_name>` and load `swf_name`
    /// into it (matching `DAOLib::dao::gui::LoadInto`).
    pub fn load_into(
        &self,
        parent_movie: impl Into<String>,
        clip_name: impl Into<String>,
        swf_name: impl Into<String>,
    ) {
        let entry = ModChildMovieLoad {
            parent_movie: parent_movie.into(),
            clip_name: clip_name.into(),
            swf_name: swf_name.into(),
        };
        let mut s = self.lock();
        if !s
            .child_loads
            .iter()
            .any(|c| c.parent_movie == entry.parent_movie && c.clip_name == entry.clip_name)
        {
            s.child_loads.push(entry);
        }
    }

    /// Returns all child-movie loads configured for `parent_movie`.
    pub fn child_loads_for(&self, parent_movie: &str) -> Vec<ModChildMovieLoad> {
        self.lock()
            .child_loads
            .iter()
            .filter(|c| c.parent_movie.eq_ignore_ascii_case(parent_movie))
            .cloned()
            .collect()
    }

    /// Removes a child-movie load entry matching `(parent_movie, clip_name)`.
    pub fn remove_child_load(&self, parent_movie: &str, clip_name: &str) {
        self.lock()
            .child_loads
            .retain(|c| !(c.parent_movie.eq_ignore_ascii_case(parent_movie) && c.clip_name == clip_name));
    }

    /// Queues an ActionScript call `target.method(args...)` on `movie` (vanilla or mod-hosted).
    pub fn queue_invoke(
        &self,
        movie: impl Into<String>,
        target: impl Into<String>,
        method: impl Into<String>,
        args: Vec<ScaleformValue>,
    ) {
        self.lock().invokes.push(ModMovieInvoke {
            movie: movie.into(),
            target: target.into(),
            method: method.into(),
            args,
        });
    }

    /// Drains queued movie invokes for the GUI host.
    pub fn drain_invokes(&self) -> Vec<ModMovieInvoke> {
        std::mem::take(&mut self.lock().invokes)
    }

    /// Queues a DAO `sound_gui` interface sound (`row`, `column` such as `"Click"`).
    pub fn play_gui_sound(&self, row: i32, column: impl Into<String>) {
        self.lock().sounds.push(ModSoundRequest::GuiSound {
            row,
            column: column.into(),
        });
    }

    /// Queues a raw FMOD 2D interface sound event.
    pub fn play_sound_event(&self, path: impl Into<String>) {
        self.lock().sounds.push(ModSoundRequest::Event(path.into()));
    }

    /// Drains queued sound requests for the audio host.
    pub fn drain_sounds(&self) -> Vec<ModSoundRequest> {
        std::mem::take(&mut self.lock().sounds)
    }

    /// Registers a composable SWF bytecode patcher run whenever a movie is loaded/converted.
    pub fn add_movie_patch(&self, id: impl Into<String>, priority: i32, patch: MoviePatchFn) {
        self.insert_movie_patch(id.into(), None, priority, patch);
    }

    /// Registers a composable SWF bytecode patcher scoped to `target_movie` (case-insensitive) so other movies skip
    /// cloning their base SWF bytes.
    pub fn add_movie_patch_for(
        &self,
        id: impl Into<String>,
        target_movie: impl Into<String>,
        priority: i32,
        patch: MoviePatchFn,
    ) {
        self.insert_movie_patch(id.into(), Some(target_movie.into()), priority, patch);
    }

    fn insert_movie_patch(&self, id: String, target_movie: Option<String>, priority: i32, patch: MoviePatchFn) {
        let mut s = self.lock();
        s.patches.retain(|e| e.id != id);
        s.patches.push(PatchEntry {
            id,
            target_movie,
            priority,
            value: patch,
        });
        s.patches.sort_by_key(|e| e.priority);
        s.patch_generation = s.patch_generation.wrapping_add(1);
    }

    /// Bumps the patch generation counter so cached movies (e.g. `optionsmenu`) are re-patched on next open.
    pub fn bump_patch_generation(&self) {
        let mut s = self.lock();
        s.patch_generation = s.patch_generation.wrapping_add(1);
    }

    pub fn patch_generation(&self) -> u64 {
        self.lock().patch_generation
    }

    /// Returns whether any registered SWF patcher applies to `movie_name`.
    pub fn has_patches_for(&self, movie_name: &str) -> bool {
        self.lock().patches.iter().any(|e| e.applies_to(movie_name))
    }

    fn matching_patches(&self, movie_name: &str) -> Vec<MoviePatchFn> {
        self.lock()
            .patches
            .iter()
            .filter(|e| e.applies_to(movie_name))
            .map(|e| e.value.clone())
            .collect()
    }

    /// Applies all registered SWF bytecode patchers matching `movie_name` in priority order.
    pub fn apply_movie_patches(&self, movie_name: &str, mut swf: Vec<u8>) -> Vec<u8> {
        for patch in self.matching_patches(movie_name) {
            swf = patch(movie_name, swf);
        }
        swf
    }

    /// Applies matching SWF patchers to `base`, returning `Arc::clone(base)` without cloning bytes when no patch
    /// targets `movie_name`.
    pub fn apply_movie_patches_shared(&self, movie_name: &str, base: &Arc<Vec<u8>>) -> Arc<Vec<u8>> {
        let patches = self.matching_patches(movie_name);
        if patches.is_empty() {
            return Arc::clone(base);
        }
        let mut swf = base.as_ref().clone();
        for patch in patches {
            swf = patch(movie_name, swf);
        }
        Arc::new(swf)
    }

    /// Registers a composable `ExternalInterface.call` handler.
    pub fn add_external_handler(&self, id: impl Into<String>, priority: i32, handler: ExternalHandlerFn) {
        let id = id.into();
        insert_keyed(&mut self.lock().external_handlers, id, priority, handler);
    }

    /// Removes a composable `ExternalInterface.call` handler by ID.
    pub fn remove_external_handler(&self, id: &str) {
        self.lock().external_handlers.retain(|e| e.id != id);
    }

    /// Evaluates registered `ExternalInterface.call` handlers in priority order.
    pub fn handle_external(&self, movie: &str, name: &str, args: &[ScaleformValue]) -> Option<ScaleformValue> {
        let handlers: Vec<ExternalHandlerFn> = self.lock().external_handlers.iter().map(|e| e.value.clone()).collect();
        handlers.into_iter().find_map(|handler| handler(movie, name, args))
    }

    /// Registers a composable `fscommand` handler.
    pub fn add_fscommand_handler(&self, id: impl Into<String>, priority: i32, handler: FsCommandHandlerFn) {
        let id = id.into();
        insert_keyed(&mut self.lock().fscommand_handlers, id, priority, handler);
    }

    /// Removes a composable `fscommand` handler by ID.
    pub fn remove_fscommand_handler(&self, id: &str) {
        self.lock().fscommand_handlers.retain(|e| e.id != id);
    }

    /// Evaluates registered `fscommand` handlers in priority order.
    pub fn handle_fscommand(&self, movie: &str, name: &str, args: &str) -> Option<Option<ScaleformReply>> {
        let handlers: Vec<FsCommandHandlerFn> =
            self.lock().fscommand_handlers.iter().map(|e| e.value.clone()).collect();
        handlers.into_iter().find_map(|handler| handler(movie, name, args))
    }

    /// Registers a composable `img://` texture provider.
    pub fn add_image_provider(&self, id: impl Into<String>, priority: i32, provider: ImageProviderFn) {
        let id = id.into();
        insert_keyed(&mut self.lock().image_providers, id, priority, provider);
    }

    /// Resolves an `img://` picture name across registered mod providers.
    pub fn resolve_image(&self, name: &str) -> Option<GuiImage> {
        let providers: Vec<ImageProviderFn> = self.lock().image_providers.iter().map(|e| e.value.clone()).collect();
        providers.into_iter().find_map(|provider| provider(name))
    }
}
