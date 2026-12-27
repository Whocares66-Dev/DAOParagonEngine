//! Construct a movie player with its resources and synchronous game hooks.

use crate::audio::gamesound::InterfaceSounds;
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::hook::Hook;
use crate::ui::gui::lend::Lend;
use crate::ui::gui::movies::{Movie, MovieCache, gui_movie};
use crate::ui::gui::{GuiCalls, Messages, Shared, SharedTree};
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::system::unescape;
use paragon_gui::gfx;
use paragon_gui::player::{Device, Gui, MovieScaleMode};
use paragon_plugin::gui::{ModScaleform, ScaleformScaleMode};
use std::borrow::Cow;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

fn strip_img_scheme(url: &str) -> Option<Cow<'_, str>> {
    let rest = if url.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("img://")) {
        &url[6..]
    } else if url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imgps://")) {
        &url[8..]
    } else {
        return None;
    };
    if rest.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file/")) {
        let mut named = format!("FILE:{}", unescape(&rest[5..]));
        while named.ends_with('/') {
            named.pop();
        }
        Some(Cow::Owned(named))
    } else {
        Some(Cow::Borrowed(rest.trim_end_matches('/')))
    }
}

struct LiveMovieAssets {
    talks: Talks,
    cache: MovieCache,
    registered: Arc<Mutex<std::collections::HashMap<String, paragon_assets::atlas::Image>>>,
    index: Arc<paragon_assets::Index>,
    atlases: paragon_assets::atlas::Atlases,
    /// The movie's file, without its extension: a console movie's pictures are the console's first.
    stem: String,
}

impl LiveMovieAssets {
    fn new(
        talks: Talks,
        cache: MovieCache,
        registered: Arc<Mutex<std::collections::HashMap<String, paragon_assets::atlas::Image>>>,
        index: Arc<paragon_assets::Index>,
        stem: &str,
    ) -> Self {
        let atlases = cache.movie_atlases(&index, stem).with_registered(registered.clone());
        Self {
            talks,
            cache,
            registered,
            index,
            atlases,
            stem: stem.to_owned(),
        }
    }

    /// Rebinds `index` and `atlases` whenever `Talks::reload` mounted a different campaign's `Index` (e.g.
    /// loading an Awakening or DLC save while `popuplayer` / `gp_popuplayer` / `tooltips` remained open from
    /// the Start Menu) so expansion icons resolve immediately without rebuilding the movie.
    fn sync(&mut self) {
        if let Some(live) = self.talks.index()
            && !Arc::ptr_eq(&live, &self.index)
        {
            self.atlases = self
                .cache
                .movie_atlases(&live, &self.stem)
                .with_registered(self.registered.clone());
            self.index = live;
        }
    }
}

pub(super) struct CreateView<'a> {
    pub(super) lend: &'a Lend,
    pub(super) tree: &'a SharedTree,
    pub(super) shared: &'a Shared,
    pub(super) sounds: &'a InterfaceSounds,
    pub(super) scaleform: Option<&'a ModScaleform>,
    pub(super) gamepad: Option<&'a crate::input::controller::GamepadGuiBridge>,
    pub(super) view: (u32, u32),
    pub(super) ui_scale: paragon_plugin::gui::UiScale,
    pub(super) smooth_bitmaps: bool,
    pub(super) font_scale: u16,
}

impl CreateView<'_> {
    pub(super) fn make(&self, movie: &mut Movie, i: usize, device: Device) -> bool {
        let Self {
            lend,
            tree,
            shared,
            sounds,
            scaleform,
            gamepad,
            view,
            ui_scale,
            smooth_bitmaps,
            font_scale,
        } = *self;
        let (index, cache, registered, talks, calls, messages, contexts) = lend
            .with(|lent| {
                let ecs = lent.world.ecs();
                (
                    ecs.resource::<Install>().0.clone(),
                    ecs.resource::<MovieCache>().clone(),
                    ecs.resource::<crate::ui::portrait::Registered>().0.clone(),
                    ecs.resource::<Talks>().clone(),
                    ecs.resource::<GuiCalls>().0.clone(),
                    ecs.resource::<Messages>().0.clone(),
                    ecs.resource::<crate::input::contexts::ContextCommands>().clone(),
                )
            })
            .expect("movie creation runs with the world lent");
        let logical_stem = movie
            .name
            .strip_suffix(".gfx")
            .or_else(|| movie.name.strip_suffix(".swf"))
            .unwrap_or(&movie.name);
        let (use_console, variant, platform_name) = {
            let t = tree.lock();
            (
                t.controller.console_ui_active(),
                paragon_core::gui::controller::ConsoleVariant::of(&t),
                t.controller.platform_name(),
            )
        };
        let resolved_stem =
            paragon_core::gui::controller::resolve_movie_stem(logical_stem, use_console, variant, |candidate| {
                index.has(&format!("{candidate}.swf")) || index.has(&format!("{candidate}.gfx"))
            });
        let file = format!("{resolved_stem}.swf");
        let scale_factor = crate::ui::gui::movies::movie_scale(resolved_stem, ui_scale, view);
        let effective_font_scale = if crate::ui::gui::movies::is_console_movie_stem(resolved_stem) {
            paragon_plugin::gui::UiFontScale::DEFAULT
        } else {
            font_scale
        };
        let mut movie_size = view;
        // A new movie's scale is real speed (`GuiMovie::GuiMovie` 0x0051A040).
        let time_scale = Arc::new(Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE));
        let scale_mode = match movie.mod_movie.as_ref().map(|m| m.scale_mode) {
            Some(ScaleformScaleMode::ShowAll) => MovieScaleMode::ShowAll,
            Some(ScaleformScaleMode::NoScale) => MovieScaleMode::NoScaleScriptAlign,
            None => MovieScaleMode::NoScale,
        };
        let result = (|| {
            let swf: Arc<[u8]> = if let Some(mod_movie) = &movie.mod_movie {
                let smooth = smooth_bitmaps
                    && matches!(scale_mode, MovieScaleMode::NoScale | MovieScaleMode::NoScaleScriptAlign);
                cache.converted_mod_movie(&index, &movie.name, &mod_movie.swf, scaleform, smooth)
            } else {
                cache.converted_patched(&index, &file, scaleform, smooth_bitmaps, effective_font_scale)?
            };
            // What a movie loads: other movies (the fonts, child mod SWFs), and pictures by `img://`.
            // Track the live `Install` index via `Talks` so long-lived movies (`popuplayer`, `gp_popuplayer`,
            // `tooltips`) pick up newly mounted campaign atlases (e.g. Awakening/DLC icons) after a campaign switch.
            let live_assets = Rc::new(RefCell::new(LiveMovieAssets::new(
                talks.clone(),
                cache.clone(),
                registered,
                index.clone(),
                resolved_stem,
            )));
            let console_pictures = crate::ui::gui::movies::is_console_movie_stem(resolved_stem);
            let files_cache = cache.clone();
            let files_scaleform = scaleform.cloned();
            let movie_name_lower = movie.name.to_ascii_lowercase();
            let files_tree = tree.clone();
            let html_assets = live_assets.clone();
            let html_scaleform = scaleform.cloned();
            let html_movie_name = movie_name_lower.clone();
            let files: paragon_gui::player::Files = Box::new(move |url: &str| {
                let mut assets = live_assets.borrow_mut();
                assets.sync();
                if let Some(trimmed) = strip_img_scheme(url) {
                    let smoothed_swf = |(p, stage): (paragon_assets::atlas::Image, Option<(u32, u32)>)| {
                        let (w, h) = stage.unwrap_or((p.width, p.height));
                        Arc::from(paragon_gui::smooth::image_as_swf(&p, w, h))
                    };
                    if movie_name_lower == "guicommunityfeatures"
                        && trimmed.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"))
                    {
                        return crate::ui::profile_gallery::picture_for_stage(&trimmed[5..]).map(smoothed_swf);
                    }
                    debug!("gui: {url}");
                    // The console's save screens load the picture of the entry highlighted by the name of its memory.
                    let trimmed = match trimmed.strip_prefix("imgmem/savegame_screenshot.dds") {
                        Some(size) => {
                            let picture = files_tree.lock().saves.highlighted.as_ref()?.picture.clone();
                            Cow::Owned(format!("FILE:{picture}{size}"))
                        }
                        None => trimmed,
                    };
                    // Wrap every `img://` load in a bilinear-smoothed SWF (`is_smoothed: true`) so Ruffle uses
                    // linear filtering like Scaleform GFx rather than its raw-PNG `Bitmap(smoothing = false)` path.
                    if let Some(sf) = &files_scaleform
                        && let Some(img) = sf.resolve_image(&trimmed)
                    {
                        return Some(smoothed_swf((img, None)));
                    }
                    let portrait_stage = (
                        paragon_core::gui::portrait::PORTRAIT_SIZE,
                        paragon_core::gui::portrait::PORTRAIT_SIZE,
                    );
                    let is_dynamic = trimmed.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"))
                        || assets.atlases.is_registered(&trimmed);
                    if is_dynamic {
                        return assets
                            .atlases
                            .picture_for_stage(&trimmed, Some(portrait_stage))
                            .map(smoothed_swf);
                    }
                    let install = assets.index.clone();
                    // The console's pictures share names with the PC's.
                    let key = if console_pictures {
                        Cow::Owned(format!("console:{trimmed}"))
                    } else {
                        Cow::Borrowed(&*trimmed)
                    };
                    return files_cache.cached_img_swf(&install, &key, || {
                        assets
                            .atlases
                            .picture_for_stage(&trimmed, Some(portrait_stage))
                            .map(smoothed_swf)
                    });
                }
                let file = url.rsplit('/').next().unwrap_or("");
                if let Some(sf) = &files_scaleform
                    && let Some(child) = sf.child_swf(file)
                {
                    return Some(Arc::from(
                        paragon_gui::patch::unpack(&child).unwrap_or_else(|| child.as_ref().clone()),
                    ));
                }
                // A movie loaded into a movie (the fonts' or a mod SWF override): `.swf` checked before `.gfx`.
                // Returns the cached `Arc<[u8]>` directly without cloning `gfxfontlib.swf` on every movie load.
                let install = assets.index.clone();
                files_cache
                    .converted_patched(&install, file, files_scaleform.as_ref(), false, effective_font_scale)
                    .ok()
            });
            // Direct decoded-RGBA path for HTML `<img src="img://...">`: bypasses PNG encode→decode
            // round-trips and skips building/discarding a stage-sized `image_as_swf` wrapper.
            let html_images: paragon_gui::player::HtmlImages = Box::new(move |url: &str| {
                let trimmed = strip_img_scheme(url)?;
                if html_movie_name == "guicommunityfeatures"
                    && trimmed.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"))
                {
                    return None;
                }
                debug!("gui html img: {url}");
                let base = trimmed.split('?').next().unwrap_or(&trimmed);
                if let Some(sf) = &html_scaleform
                    && let Some(img) = sf
                        .resolve_image(base)
                        .or_else(|| (base != trimmed.as_ref()).then(|| sf.resolve_image(&trimmed)).flatten())
                {
                    return Some(img);
                }
                let mut assets = html_assets.borrow_mut();
                assets.sync();
                assets.atlases.picture(base)
            });
            let hook = Hook {
                time_scale: time_scale.clone(),
                install: index.clone(),
                talks,
                tree: tree.clone(),
                calls,
                messages,
                sounds: sounds.clone(),
                contexts,
                movie: movie.name.clone(),
                tags: cache.dialog_tags(&index),
                lend: lend.clone(),
                scaleform: scaleform.cloned(),
                gamepad: gamepad.cloned().unwrap_or_default(),
            };
            // As the engine makes a view (lib-agent-2): the view is the window's, NoScale, centred; the movie
            // is told its authored size (`_root.OriginalStageWidth`, from its header); the layouts are made
            // against the window.
            let own = gfx::stage_size(&swf).unwrap_or((1024, 768));
            movie_size = own;
            // `gui_movie` (0x0051A040) gives it its own name too (the engine's record name, which a message
            // box's callbacks name the movie by) and starts its cursor again.
            let init = gui_movie(&mut tree.lock(), &movie.name, own);
            let _device_phase = paragon_assets::profile::phase("gui Gui::on_device");
            let mut gui = Gui::on_device_with_scale_factor(
                device,
                &swf,
                &file,
                view,
                files,
                Some(Box::new(hook)),
                &init,
                (shared.0.layers.clone(), i),
                scale_mode,
                scale_factor,
            )?;
            gui.set_html_images(html_images);
            gui.set_record_commands(false);
            // `minimap.gfx`'s `CameraIcon` sprite uses `Overlay` strictly inside the opaque circular minimap disc,
            // blending only with the minimap's own map texture and never with the 3D scene behind it. Keeping its own
            // texture avoids re-rendering and re-submitting `minimap` on every frame.
            if movie.name == "minimap" {
                gui.set_keep_own_blends(true);
            }
            gui.set_language(index.language());
            // Localized embedded vector fonts (`fonts_<locale>.gfx` -> fallback `fonts_en-us.gfx`) registered in
            // Ruffle's `global_fonts` so both `gfxfontlib.swf` imports and inline ASCII-only `DefineFont3` subsets
            // resolve full Cyrillic and Latin-Extended glyphs (issue #622).
            if let Some(font_lib) = cache.font_library(&index, effective_font_scale) {
                gui.register_global_font_library(&font_lib);
            }
            // The game's two TTF device fonts, as its GFxFontMap names them (cached once per overlay generation).
            if let Some((text, title)) = cache.fonts(&index) {
                gui.register_font_shared(&["$BodyFont", "Dragon Text"], text);
                gui.register_font_shared(&["$TitleFont", "Nogard"], title);
            }
            Ok::<_, String>(gui)
        })();
        match result {
            Ok(gui) => {
                movie.gui = Some(gui);
                movie.time_scale = time_scale;
                movie.size = view;
                movie.scale = scale_factor;
                movie.own = movie_size;
                movie.last_hit = None;
                movie.loaded_stem = resolved_stem.to_owned();
                movie.loaded_platform = platform_name;
                movie.loaded_overlay_generation = index.overlay_generation();
                movie.loaded_font_scale = effective_font_scale;
            }
            Err(e) => {
                error!("gui {}: {e}", movie.name);
                movie.started = true;
                if movie.name == "worldmap" {
                    tree.lock().map_movie = false;
                }
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_movie_assets_rebinds_to_new_campaign_index_after_talks_reload() {
        let base_dir = std::env::temp_dir().join(format!("paragon_live_assets_base_{}", std::process::id()));
        let exp_dir = std::env::temp_dir().join(format!("paragon_live_assets_exp_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base_dir);
        let _ = std::fs::remove_dir_all(&exp_dir);
        std::fs::create_dir_all(&base_dir).unwrap();
        std::fs::create_dir_all(&exp_dir).unwrap();

        let base_index = Arc::new(paragon_assets::Index::build(&base_dir, None, None).unwrap());
        let exp_index = Arc::new(paragon_assets::Index::build(&exp_dir, None, None).unwrap());
        // Minimal 1x1 uncompressed RGBA8 DDS icon present only in the expansion campaign index.
        let mut dds = vec![0u8; 128 + 4];
        dds[0..4].copy_from_slice(b"DDS ");
        dds[4..8].copy_from_slice(&124u32.to_le_bytes());
        dds[8..12].copy_from_slice(&0x1007u32.to_le_bytes());
        dds[12..16].copy_from_slice(&1u32.to_le_bytes());
        dds[16..20].copy_from_slice(&1u32.to_le_bytes());
        dds[76..80].copy_from_slice(&32u32.to_le_bytes());
        dds[80..84].copy_from_slice(&0x41u32.to_le_bytes()); // DDPF_RGB | DDPF_ALPHAPIXELS
        dds[88..92].copy_from_slice(&32u32.to_le_bytes());
        dds[92..96].copy_from_slice(&0x00FF_0000u32.to_le_bytes());
        dds[96..100].copy_from_slice(&0x0000_FF00u32.to_le_bytes());
        dds[100..104].copy_from_slice(&0x0000_00FFu32.to_le_bytes());
        dds[104..108].copy_from_slice(&0xFF00_0000u32.to_le_bytes());
        dds[128..132].copy_from_slice(&[0x10, 0x20, 0x30, 0xFF]);
        exp_index.add_virtual_file("ep1", "ico_poultice_master.dds", dds);

        let talks = Talks::new(base_index.clone());
        let cache = MovieCache::default();
        let registered = Arc::new(Mutex::new(std::collections::HashMap::new()));
        let mut live = LiveMovieAssets::new(talks.clone(), cache.clone(), registered, base_index, "popuplayer");

        // Before campaign switch, the expansion icon is absent.
        live.sync();
        assert!(live.atlases.picture("ico_poultice_master.dds").is_none());

        // Campaign switch reloads `Talks` and resets `MovieCache` in place; long-lived movies resolve the new icon.
        talks.reload(exp_index);
        cache.reset();
        live.sync();
        let img = live
            .atlases
            .picture("ico_poultice_master.dds")
            .expect("long-lived movie must resolve expansion icon after campaign switch");
        assert_eq!((img.width, img.height), (1, 1));

        let _ = std::fs::remove_dir_all(&base_dir);
        let _ = std::fs::remove_dir_all(&exp_dir);
    }
}
