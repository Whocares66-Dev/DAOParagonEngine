//! Ruffle playing one of the game's movies (issue #19): the navigator that gives it other movies from the install, the
//! engine's side of `fscommand` and `ExternalInterface`, and the pointer.

mod backend;
mod events;
mod key_map;
mod observers;
mod script;

#[cfg(test)]
pub(crate) mod bitmap_tests;
#[cfg(test)]
mod floaty_tests;
#[cfg(test)]
mod hit_tests;
#[cfg(test)]
mod observer_tests;
#[cfg(test)]
mod tests;

use self::backend::{External, Fs, Log, Navigator, Shared, Ui};
use crate::bridge::{self, Init};
use crate::ime::Imm;
use crate::layers::{Layers, MovieTarget};
use ruffle_core::backend::navigator::NullExecutor;
use ruffle_core::backend::ui::{FontDefinition, MouseCursor};
use ruffle_core::external::Value;
use ruffle_core::font::FontFileData;
use ruffle_core::tag_utils::SwfMovieData;
use ruffle_core::{Player, PlayerBuilder, StageAlign, StageScaleMode, ViewportDimensions};
use ruffle_render::backend::RenderBackend;
use ruffle_render_wgpu::backend::WgpuRenderBackend;
use ruffle_render_wgpu::descriptors::Descriptors;
use std::rc::Rc;
use std::sync::{Arc, Mutex, OnceLock};

fn debug_enabled() -> bool {
    static DEBUG: OnceLock<bool> = OnceLock::new();
    *DEBUG.get_or_init(|| std::env::var_os("PARAGON_GUI_DEBUG").is_some())
}

pub use crate::bridge::Init as InitValue;
pub use ruffle_core::external::Value as ExternalValue;
pub use wgpu;

/// The GPU a movie is drawn on: Bevy's own (its wgpu is Ruffle's, 30), so a frame is a texture on the same device.
#[derive(Clone)]
pub struct Device {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// Ruffle's descriptors of a device (its shaders, bind group layouts, samplers and its pipelines by target format),
/// made once and shared by the movies drawn on it, as its backends are made to share them (an `Arc`): each movie made
/// its own, the shaders compiled again for each (issue #93). Made again for another device.
fn descriptors(device: Device) -> Arc<Descriptors> {
    static MADE: Mutex<Option<(wgpu::Device, Arc<Descriptors>)>> = Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((on, descriptors)) = &*made
        && *on == device.device
    {
        return descriptors.clone();
    }
    let _phase = paragon_assets::profile::phase("gui Descriptors::new");
    let descriptors = Arc::new(Descriptors::new(
        device.instance,
        device.adapter,
        device.device.clone(),
        device.queue,
    ));
    *made = Some((device.device, descriptors.clone()));
    descriptors
}

/// What the engine does when a movie calls it: `fscommand(name, args)`, or `ExternalInterface.call(name, ...)`.
pub trait Host {
    /// An `fscommand`. The answer is what the game puts in `_root.fsc_retval` (a number, a string or an array) for the
    /// script to read right after; none leaves what the script set there itself.
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply>;
    /// An `ExternalInterface.call`, answered with the value it returns.
    fn external(&mut self, name: &str, args: &[Value]) -> Value;
}

/// What an fscommand answers: `_root.fsc_retval`, and `_root.fsc_retval2` (the tactics' ids).
pub struct Reply(pub Value, pub Option<Value>);

impl From<Value> for Reply {
    fn from(value: Value) -> Self {
        Self(value, None)
    }
}

/// The movie's other files by their URL as the movie gives it: `gfxfontlib.swf` as shared SWF bytes,
/// or `img://name.dds` as PNG/SWF bytes.
pub type Files = Box<dyn Fn(&str) -> Option<Arc<[u8]>>>;

/// Direct decoded RGBA image provider for HTML `<img src="img://...">` tags, bypassing PNG encode→decode
/// round-trips and stage-sized SWF wrappers.
pub type HtmlImages = Box<dyn Fn(&str) -> Option<paragon_assets::atlas::Image>>;

/// How a movie's stage scales to its viewport.
///
/// The game's built-in `.gfx` movies run in `NoScale` with the engine's `view_scale` and forced centered alignment
/// (matching `SetViewScaleMode(0)` + `SetViewAlignment(0)`). Standalone `NoScale` mod SWFs run in
/// `NoScaleScriptAlign` so they inherit UI scaling while still allowing ActionScript to set `Stage.align = "TL"`
/// as Scaleform GFx permits. Standalone mod SWFs such as `turnorder.swf` run in `ShowAll`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MovieScaleMode {
    #[default]
    NoScale,
    NoScaleScriptAlign,
    ShowAll,
}

/// A movie, playing.
pub struct Gui {
    player: Arc<Mutex<Player>>,
    executor: NullExecutor,
    shared: Rc<Shared>,
    scale_mode: MovieScaleMode,
    preloaded: bool,
    army_control: bool,
    /// The movie root's IMM32 block (`ime.rs`).
    imm: Imm,
    /// Host-side dirty flag set whenever bridge/input calls mutate the movie outside Ruffle's 30 Hz `run_frame()`,
    /// ensuring `needs_render()` catches every update at 60–144 Hz until `render()` runs.
    dirty: bool,
    /// Last pointer position passed to [`Self::mouse_move`], avoiding spurious dirtying on identical coords.
    last_mouse: Option<(f64, f64)>,
}

impl Drop for Gui {
    /// The actions the movie has queued (a call's from the engine that has not been ticked since, such as character
    /// creation's FinishSceneFromGame) run while the player can still be reached: Ruffle's own drop of the player runs
    /// them in its last update, where a script that loads a clip (MovieClipLoader.loadClip) asks for the player's
    /// handle and panics, the player being gone (#193: a clip event's handler, queued by the last update, loading a
    /// clip as the movie was closed). What that update queues after its actions (the clip and button events of its
    /// mouse step) is dropped unrun, so the player's own drop has nothing of the movie's to run.
    ///
    /// Then the movie's token observers are reset, as `GuiMovie::Reset` 0x0051A2F0 does for a movie about to be
    /// destroyed: labels and ids are let go, those the last actions added too.
    fn drop(&mut self) {
        if let Ok(mut player) = self.player.lock() {
            player.update(|_| ());
            player.mutate_with_update_context(|context| while context.action_queue.pop_action().is_some() {});
        }
        self.shared.observers.borrow_mut().reset();
    }
}

/// The scale the engine gives a movie's view, as Ruffle's `scale_factor` (stage = viewport / factor, drawn at the
/// factor): 1 from 1024 by 768 up, and on a smaller view the one that makes the stage at least 1024 by 768, the
/// interface drawn smaller. `FUN_005111B0` (GOG; address library ID 6589, unnamed), run when a view is made and on each
/// resize, sets NoScale (view slot 0x58, 0) and a viewport (slot 0x50) over the window carrying a scale s: with the
/// width under 1024 or the height under 768, 1024 / width when width / height <= 4/3 (the float at 0x00BF6154), else
/// 768 / height; otherwise 1. The viewport's scale divides what is drawn: seen in the game at 1280 by 720 (s = 1.0667),
/// the inventory's book 878 pixels wide against 938 at 1280 by 800, 0.9375 = 1 / s. So the factor is 1 / s. The
/// viewport's AspectRatio, the display's pixel aspect (`[0x184]` of the driver manager), is 1 in a window: inferred for
/// a full screen.
pub fn view_scale(size: (u32, u32)) -> f64 {
    crate::scale::legacy_view_scale(size)
}

/// The stage quality the movies are drawn at: 16x16 (as many samples as the adapter gives the texture, 8 here),
/// PARAGON_GUI_QUALITY (low, medium, high, best, 8x8, 16x16) for comparing. Ruffle draws text as shapes, smoothed only
/// by multisampling, where the game's Scaleform drew it from smoothed glyph textures; at Ruffle's default (high, 4
/// samples) the menus' text was visibly coarser than the game's at the same size, at 16x16 it is close (the user,
/// 2026-10-21: the font looked pixelated).
fn quality() -> ruffle_render::quality::StageQuality {
    use ruffle_render::quality::StageQuality;
    match std::env::var("PARAGON_GUI_QUALITY").as_deref().map(str::trim) {
        Ok("low") => StageQuality::Low,
        Ok("medium") => StageQuality::Medium,
        Ok("best") => StageQuality::Best,
        Ok("8x8") => StageQuality::High8x8,
        Ok("high") => StageQuality::High,
        _ => StageQuality::High16x16,
    }
}

impl Gui {
    /// Plays `swf` (a movie made by `gfx::to_swf`) into `renderer`, `size` pixels. `files` serves its other movies.
    pub fn new(
        renderer: Box<dyn RenderBackend>,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
    ) -> Result<Self, String> {
        Self::new_with_scale(renderer, swf, name, size, files, host, init, MovieScaleMode::NoScale)
    }

    /// Plays `swf` into `renderer` using an explicit [`MovieScaleMode`] and `view_scale(size)`.
    pub fn new_with_scale(
        renderer: Box<dyn RenderBackend>,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
        scale_mode: MovieScaleMode,
    ) -> Result<Self, String> {
        Self::new_with_scale_factor(
            renderer,
            swf,
            name,
            size,
            files,
            host,
            init,
            scale_mode,
            view_scale(size),
        )
    }

    /// Plays `swf` into `renderer` using an explicit [`MovieScaleMode`] and `NoScale` stage `scale_factor`.
    pub fn new_with_scale_factor(
        renderer: Box<dyn RenderBackend>,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
        scale_mode: MovieScaleMode,
        no_scale_factor: f64,
    ) -> Result<Self, String> {
        let swf = bridge::inject(swf, init)?;
        let shared = Rc::new(Shared::default());
        *shared.host.borrow_mut() = host;
        let executor = NullExecutor::new();
        let movie = SwfMovieData::from_data(&swf, format!("game:///{name}"), None, None).map_err(|e| e.to_string())?;
        let (stage_mode, force_scale, force_align, scale_factor) = match scale_mode {
            MovieScaleMode::NoScale => (StageScaleMode::NoScale, true, true, no_scale_factor.max(0.1)),
            MovieScaleMode::NoScaleScriptAlign => (StageScaleMode::NoScale, true, false, no_scale_factor.max(0.1)),
            MovieScaleMode::ShowAll => (StageScaleMode::ShowAll, false, false, 1.0),
        };
        let files = Rc::new(files);
        let player = PlayerBuilder::new()
            .with_boxed_renderer(renderer)
            .with_ui(Ui::new(shared.clone(), files.clone()))
            .with_log(Log(shared.clone()))
            .with_navigator(Navigator {
                spawner: executor.spawner(),
                files,
            })
            .with_fs_commands(Box::new(Fs(shared.clone())))
            .with_external_interface(Box::new(External(shared.clone())))
            .with_preserve_empty_external_strings(true)
            .with_viewport_dimensions(size.0, size.1, scale_factor)
            // The engine's: the view is the window, NoScale, centred (SetViewScaleMode(0), SetViewAlignment(0)), at
            // `view_scale`; the movies lay themselves out against Stage.width and Stage.height.
            .with_scale_mode(stage_mode, force_scale)
            .with_align(StageAlign::empty(), force_align)
            .with_movie(movie)
            .with_autoplay(true)
            .with_quality(quality())
            .build();
        if debug_enabled() {
            eprintln!(
                "gui {name}: {}",
                player.lock().unwrap().renderer_mut().debug_info().replace('\n', "; ")
            );
        }
        {
            let mut guard = player.lock().unwrap();
            // The movies' own stage colour (grey) is not part of the interface: over the game, only what they draw
            // shows.
            guard.set_background_color(Some(ruffle_core::Color::TRANSPARENT));
            // A new movie has no pointer until it is told of one (`mouse_move`, `mouse_button`): Ruffle's would be at
            // the stage's corner, and what the movie's frames make there would be rolled over.
            guard.set_mouse_in_stage(false);
        }
        Ok(Self {
            player,
            executor,
            shared,
            scale_mode,
            preloaded: false,
            army_control: name.eq_ignore_ascii_case("armycontrol.swf"),
            imm: Imm::present(),
            dirty: true,
            last_mouse: None,
        })
    }

    /// Plays `swf` on `device`, `size` pixels: into a texture of its own (`texture`), or over the game's frame with the
    /// other movies while `layers` says so, in `place` among them.
    pub fn on_device(
        device: Device,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
        (layers, place): (Layers, usize),
    ) -> Result<Self, String> {
        Self::on_device_with_scale(
            device,
            swf,
            name,
            size,
            files,
            host,
            init,
            (layers, place),
            MovieScaleMode::NoScale,
        )
    }

    /// Plays `swf` on `device` with an explicit [`MovieScaleMode`] and `view_scale(size)`.
    pub fn on_device_with_scale(
        device: Device,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
        (layers, place): (Layers, usize),
        scale_mode: MovieScaleMode,
    ) -> Result<Self, String> {
        Self::on_device_with_scale_factor(
            device,
            swf,
            name,
            size,
            files,
            host,
            init,
            (layers, place),
            scale_mode,
            view_scale(size),
        )
    }

    /// Plays `swf` on `device` with an explicit [`MovieScaleMode`] and `NoScale` stage `scale_factor`.
    pub fn on_device_with_scale_factor(
        device: Device,
        swf: &[u8],
        name: &str,
        size: (u32, u32),
        files: Files,
        host: Option<Box<dyn Host>>,
        init: &[(String, Init)],
        (layers, place): (Layers, usize),
        scale_mode: MovieScaleMode,
        scale_factor: f64,
    ) -> Result<Self, String> {
        let descriptors = descriptors(device);
        let target = MovieTarget::new(&descriptors.device, size, layers, place);
        let backend = {
            let _phase = paragon_assets::profile::phase("gui WgpuRenderBackend::new");
            WgpuRenderBackend::new(descriptors, target).map_err(|e| e.to_string())?
        };
        let _phase = paragon_assets::profile::phase("gui Gui::new");
        Self::new_with_scale_factor(
            Box::new(backend),
            swf,
            name,
            size,
            files,
            host,
            init,
            scale_mode,
            scale_factor,
        )
    }

    fn backend_mut(player: &mut Player) -> Option<&mut WgpuRenderBackend<MovieTarget>> {
        let renderer: &mut dyn std::any::Any = player.renderer_mut();
        renderer.downcast_mut::<WgpuRenderBackend<MovieTarget>>()
    }

    fn with_backend<R>(&mut self, f: impl FnOnce(&mut WgpuRenderBackend<MovieTarget>) -> R) -> Option<R> {
        self.with_player(|player| Self::backend_mut(player).map(f))
    }

    fn with_player_and_backend<T, R>(
        &mut self,
        from_backend: impl FnOnce(&mut WgpuRenderBackend<MovieTarget>) -> T,
        with_player: impl FnOnce(&mut Player, T) -> R,
    ) -> Option<R> {
        self.with_player(|player| {
            let value = Self::backend_mut(player).map(from_backend)?;
            Some(with_player(player, value))
        })
    }

    /// The texture the movie is drawn in when it is not drawn over the frame (Rgba8Unorm). It is a new one after a
    /// `resize`.
    pub fn texture(&mut self) -> Option<wgpu::Texture> {
        self.with_backend(|b| b.target().texture())
    }

    /// Advances by `ms` milliseconds: runs the movie's frames and the loads it waits for.
    /// A zero-millisecond step after preload delegates to [`Self::advance_zero`] so queued actions,
    /// hover/roll-out transitions, and completed loads still execute (matching `GFxMovieView::Advance(0.0)`).
    pub fn tick(&mut self, ms: f64) {
        let mut player = self.player.lock().unwrap();
        if !self.preloaded {
            self.preloaded = player.preload(&mut ruffle_core::limits::ExecutionLimit::none());
            if self.preloaded {
                // As CreateMovieView does (Advance(0)): the first frame's scripts run before the engine calls in.
                player.run_frame();
                self.shared.advance_frame_count.set(0);
            }
            drop(player);
            self.executor.run();
            return;
        }
        if ms <= 0.0 {
            drop(player);
            self.advance_zero();
            return;
        }
        player.tick(ruffle_core::FloatDuration::from_millis(ms));
        self.shared.advance_frame_count.set(0);
        drop(player);
        self.executor.run();
        self.sync_mouse_cursor();
    }

    /// Flushes queued ActionScript actions, hover/drag state, and completed async loads without advancing the
    /// timeline clock: the `GuiMovie::Step(0, 0, false)` (0x0051ADA0) of `HideMovie` and `StartDragging`, whose
    /// `GFxMovieView::Advance(0.0)` is followed, as every step's is, by the movie's `AdvanceFrame` count set to 0.
    pub fn advance_zero(&mut self) {
        if !self.preloaded {
            self.tick(0.0);
            return;
        }
        {
            let mut player = self.player.lock().unwrap();
            player.advance_zero();
            self.shared.advance_frame_count.set(0);
        }
        self.executor.run();
        self.player.lock().unwrap().advance_zero();
        self.sync_mouse_cursor();
    }

    /// Forwards Ruffle's `UiBackend::set_mouse_cursor` transitions to Scaleform's `Mouse.setCursorType`
    /// (`0` = `Mouse.ARROW`, `1` = `Mouse.HAND`, `2` = `Mouse.IBEAM`), matching GFx's cursor notifications so
    /// movies like `chargen.gfx` reset custom rollover cursors (e.g. `panning1_h`) when leaving a drag area.
    pub(super) fn sync_mouse_cursor(&mut self) {
        if !self.preloaded {
            return;
        }
        let Some(cursor) = self.shared.mouse_cursor.take() else {
            return;
        };
        let code = match cursor {
            MouseCursor::Arrow => 0.0,
            MouseCursor::Hand | MouseCursor::Grab => 1.0,
            MouseCursor::IBeam => 2.0,
        };
        self.invoke("Mouse", "setCursorType", &[Value::Number(code)]);
    }

    /// A font for text that names it (the game's `$BodyFont` is "Dragon Text", `$TitleFont` is "Nogard"): the TTF
    /// registered under `names`, in each style, as `GFxFontMap` maps them.
    pub fn register_font(&mut self, names: &[&str], ttf: &[u8]) {
        self.register_font_shared(names, Arc::from(ttf));
    }

    /// Registers a shared TTF byte buffer under `names` in each bold/italic style without cloning the font bytes.
    pub fn register_font_shared(&mut self, names: &[&str], ttf: Arc<[u8]>) {
        struct SharedBytes(Arc<[u8]>);
        impl AsRef<[u8]> for SharedBytes {
            fn as_ref(&self) -> &[u8] {
                &self.0
            }
        }
        let data: Arc<dyn AsRef<[u8]>> = Arc::new(SharedBytes(ttf));
        let mut player = self.player.lock().unwrap();
        for name in names {
            for (is_bold, is_italic) in [(false, false), (true, false), (false, true), (true, true)] {
                player.register_device_font(FontDefinition::FontFile {
                    name: (*name).to_owned(),
                    is_bold,
                    is_italic,
                    data: FontFileData::new_shared(data.clone()),
                    index: 0,
                });
            }
        }
    }

    /// Registers every embedded `DefineFont2`/`DefineFont3` from a localized font library SWF (such as converted
    /// `fonts_ru-ru.gfx` or `fonts_en-us.gfx`) into Ruffle's `Library::global_fonts`, along with `$TitleFont` and
    /// `$BodyFont` aliases, mirroring Scaleform's `GFxFontLib` + `GFxFontMap` so embedded-font text fields (including
    /// movies with inline ASCII-only font subsets) resolve full locale glyphs.
    pub fn register_global_font_library(&mut self, swf: &[u8]) -> usize {
        let mut player = self.player.lock().unwrap();
        crate::fonts::register_global_fonts(&mut player, swf)
    }

    /// Sets the locale reported by `UiBackend::language` (e.g. `"ru-ru"` -> `"ru-RU"`).
    pub fn set_language(&mut self, locale: &str) {
        if let Ok(lang) = locale.parse::<ruffle_core::backend::ui::LanguageIdentifier>() {
            *self.shared.language.borrow_mut() = Some(lang);
        }
    }

    /// Gives the movie's picture exported as `name` the texture `texture` (Rgba8Unorm, on the movie's device) in place
    /// of its own, as the engine gives a movie's image resource a render target of its own (0x0051A5D0): the movie's
    /// shapes draw whatever is drawn into the texture, stretched over the picture's own size. Once the movie is loaded
    /// (`is_ready`) and before its first frame is drawn: false when the movie has no such picture or has drawn it.
    pub fn bind_bitmap(&mut self, name: &str, texture: wgpu::Texture) -> bool {
        let bound = self
            .with_player_and_backend(
                |backend| backend.register_texture(texture),
                |player, handle| player.set_bitmap_handle(name, handle),
            )
            .unwrap_or(false);
        if bound {
            self.dirty = true;
        }
        bound
    }

    /// Gives the pictures the movie loads from `url` (`img://name`, up to its query) the texture `texture` (Rgba8Unorm,
    /// on the movie's device) in place of their own, as the engine resolves an image URL to a texture of its own (a
    /// portrait's render target, `PortraitRenderer::Setup` 0x007F3E20): what is drawn into the texture shows at once,
    /// with no reload. For the loads after the call; false on a renderer that is not the device's.
    pub fn bind_url_bitmap(&mut self, url: &str, texture: wgpu::Texture) -> bool {
        let bound = self
            .with_player_and_backend(
                |backend| backend.register_texture(texture),
                |player, handle| {
                    // MovieUtils.GetImageUrl appends .dds to a bare portrait token. The game looks up the texture
                    // before the first dot (0x00845E15), but Ruffle strips only the query. Bind both spellings to
                    // the same target so LoadImageFixedSize shows later draws, including changes of head preset.
                    let path = url.split_once('?').map_or(url, |(path, _)| path);
                    if path.starts_with("img://") && !path.contains('.') {
                        player.set_url_bitmap_handle(&format!("{path}.dds"), handle.clone());
                    }
                    player.set_url_bitmap_handle(url, handle);
                    true
                },
            )
            .unwrap_or(false);
        if bound {
            self.dirty = true;
        }
        bound
    }

    /// Removes a host texture previously bound to `url` (and its `.dds` alias when `url` is a bare `img://` name)
    /// via [`Self::bind_url_bitmap`], releasing Ruffle's handle so the underlying GPU texture can be dropped.
    pub fn unbind_url_bitmap(&mut self, url: &str) -> bool {
        let removed = self.with_player(|player| {
            let path = url.split_once('?').map_or(url, |(path, _)| path);
            let mut removed = player.remove_url_bitmap_handle(url);
            if path.starts_with("img://") && !path.contains('.') {
                removed |= player.remove_url_bitmap_handle(&format!("{path}.dds"));
            }
            removed
        });
        if removed {
            self.dirty = true;
        }
        removed
    }

    /// Marks host-owned GPU textures (portraits, paperdoll) as updated so the next [`Self::render`] redraws
    /// even when the movie's display list fingerprint is unchanged.
    pub fn mark_bitmaps_changed(&mut self) {
        self.dirty = true;
        self.with_backend(|b| b.mark_bitmaps_changed());
    }

    /// Installs a direct decoded-RGBA image loader for HTML `<img src="img://...">` tags so decoded DDS/atlas
    /// textures bypass PNG encode→decode round-trips and stage-sized SWF wrappers.
    pub fn set_html_images(&mut self, loader: HtmlImages) {
        *self.shared.html_images.borrow_mut() = Some(loader);
    }

    /// The engine's side, after the player is made.
    pub fn set_host(&mut self, host: Box<dyn Host>) {
        *self.shared.host.borrow_mut() = Some(host);
    }

    /// Finish the movie's in-memory `ImportAssets` tags without advancing its clock. Ruffle pauses
    /// preloading at each `ImportAssets` tag even without a time limit, and each preload tick runs the
    /// local executor so the next tag is already available. Shipped HUD and full-screen movies import
    /// `gfxfontlib.swf` once or twice; yielding a game frame per import adds 1–2 frames of blank open
    /// latency on every screen.
    pub fn preload_imports(&mut self) {
        let mut previous = 0;
        while !self.is_ready() {
            self.tick(0.0);
            if self.is_ready() {
                break;
            }
            let loaded = self.with_player(|player| {
                player.mutate_with_update_context(|context| {
                    let Some(root) = context.stage.root_clip() else {
                        return 0;
                    };
                    let Some(movie) = root.as_movie_clip() else { return 0 };
                    movie.loaded_bytes()
                })
            });
            // A blocked import gets another chance on the next game frame. Only a strictly
            // increasing byte offset into the finite root movie permits another pass here.
            if loaded <= previous {
                break;
            }
            previous = loaded;
        }
    }

    pub fn is_ready(&self) -> bool {
        self.preloaded
    }

    /// Whether the movie has changed since it was last drawn (a frame run, host bridge/input mutation, or view resize).
    pub fn needs_render(&self) -> bool {
        self.dirty || self.player.lock().unwrap().needs_render()
    }

    /// Keep the movie's own texture even when it uses non-normal blend modes that only blend over the movie's own art.
    pub fn set_keep_own_blends(&mut self, keep: bool) {
        self.with_backend(|b| b.target().set_keep_own_blends(keep));
    }

    /// Updates this movie's over-the-frame layer order index when another movie is inserted ahead of it.
    pub fn set_layer_place(&mut self, place: usize) {
        self.with_backend(|b| b.target().set_place(place));
    }

    /// Returns this movie's current over-the-frame layer order index when backed by a device [`MovieTarget`].
    pub fn layer_place(&mut self) -> Option<usize> {
        self.with_backend(|b| b.target().place())
    }

    /// While the movies are drawn over the frame: the last frame was drawn to be replayed each frame (its blend modes
    /// act on the scene), so it must be drawn again for each.
    pub fn replays(&mut self) -> bool {
        self.with_backend(|b| b.target().replays()).unwrap_or(false)
    }

    /// While the movies are drawn over the frame: the movie's kept picture is laid over this frame (layers.rs), drawn
    /// again or not. False when the last frame was not drawn to be kept.
    pub fn show_kept(&mut self) -> bool {
        self.with_backend(|b| b.target().show_kept()).unwrap_or(false)
    }

    pub fn render(&mut self) {
        self.dirty = false;
        // The staging belts of the frames the render world has submitted since, free again (layers.rs).
        self.with_player(|player| {
            if let Some(backend) = Self::backend_mut(player) {
                let done = backend.target().take_done();
                backend.recall_staging(done);
            }
            player.render();
        });
    }

    /// The renderer, for what a target gives (`capture_frame` on the offscreen one).
    pub fn with_player<R>(&mut self, f: impl FnOnce(&mut Player) -> R) -> R {
        f(&mut self.player.lock().unwrap())
    }

    pub fn resize(&mut self, size: (u32, u32)) {
        self.resize_with_scale(size, view_scale(size));
    }

    pub fn resize_with_scale(&mut self, size: (u32, u32), no_scale_factor: f64) {
        self.dirty = true;
        let scale_factor = match self.scale_mode {
            MovieScaleMode::NoScale | MovieScaleMode::NoScaleScriptAlign => no_scale_factor.max(0.1),
            MovieScaleMode::ShowAll => 1.0,
        };
        self.player.lock().unwrap().set_viewport_dimensions(ViewportDimensions {
            width: size.0,
            height: size.1,
            scale_factor,
        });
    }

    /// What the movie traced (`trace()`, and the player's warnings), taken.
    pub fn take_traces(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.traces.borrow_mut())
    }

    /// The fscommands the movie sent, taken.
    pub fn take_commands(&self) -> Vec<String> {
        std::mem::take(&mut self.shared.commands.borrow_mut())
    }

    /// Enables or disables recording fscommands for [`Self::take_commands`]. When disabled, any buffered commands are
    /// dropped and future fscommands are not retained in memory.
    pub fn set_record_commands(&self, enabled: bool) {
        self.shared.record_commands.set(enabled);
        if !enabled {
            self.shared.commands.borrow_mut().clear();
        }
    }
}
