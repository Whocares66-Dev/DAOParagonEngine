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
use std::cell::RefCell;
use std::sync::{Arc, Mutex};

pub(super) struct CreateView<'a> {
    pub(super) lend: &'a Lend,
    pub(super) tree: &'a SharedTree,
    pub(super) shared: &'a Shared,
    pub(super) sounds: &'a InterfaceSounds,
    pub(super) scaleform: Option<&'a ModScaleform>,
    pub(super) view: (u32, u32),
    pub(super) scale_factor: f64,
    pub(super) smooth_bitmaps: bool,
}

impl CreateView<'_> {
    pub(super) fn make(&self, movie: &mut Movie, i: usize, device: Device) -> bool {
        let Self {
            lend,
            tree,
            shared,
            sounds,
            scaleform,
            view,
            scale_factor,
            smooth_bitmaps,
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
        let stem = movie
            .name
            .strip_suffix(".gfx")
            .or_else(|| movie.name.strip_suffix(".swf"))
            .unwrap_or(&movie.name);
        let file = format!("{stem}.swf");
        let mut movie_size = view;
        // A new movie's scale is real speed (`GuiMovie::GuiMovie` 0x0051A040).
        let time_scale = Arc::new(Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE));
        let scale_mode = match movie.mod_movie.as_ref().map(|m| m.scale_mode) {
            Some(ScaleformScaleMode::ShowAll) => MovieScaleMode::ShowAll,
            _ => MovieScaleMode::NoScale,
        };
        let result = (|| {
            let swf: Arc<Vec<u8>> = if let Some(mod_movie) = &movie.mod_movie {
                let unpacked = paragon_gui::patch::unpack(&mod_movie.swf).unwrap_or_else(|| mod_movie.swf.clone());
                let inlined = paragon_gui::inline_imports::inline_imported_assets(&unpacked, &mut |url| {
                    let lib_file = url.rsplit('/').next().unwrap_or(url);
                    if let Some(sf) = scaleform
                        && let Some(child) = sf.child_swf(lib_file)
                    {
                        return Some(paragon_gui::patch::unpack(&child).unwrap_or_else(|| child.as_ref().clone()));
                    }
                    cache
                        .converted_patched(&index, lib_file, scaleform, false)
                        .ok()
                        .map(|s| s.as_ref().clone())
                });
                let patched = match scaleform {
                    Some(sf) => sf.apply_movie_patches(&movie.name, inlined),
                    None => inlined,
                };
                Arc::new(if smooth_bitmaps && scale_mode == MovieScaleMode::NoScale {
                    paragon_gui::smooth::smooth_bitmap_fills(&patched)
                } else {
                    patched
                })
            } else {
                cache.converted_patched(&index, &file, scaleform, smooth_bitmaps)?
            };
            // What a movie loads: other movies (the fonts, child mod SWFs), and pictures by `img://`.
            let pictures = RefCell::new(cache.fresh_atlases(&index).with_registered(registered));
            let install = index.clone();
            let files_cache = cache.clone();
            let files_scaleform = scaleform.cloned();
            let movie_name_lower = movie.name.to_ascii_lowercase();
            // Ruffle's `MovieClip.loadMovie` unloads synchronously and resolves asynchronously, so
            // Scaleform's `LoadImageFixedSize(mc, img, mc._width, mc._height)` reads `0×0` on rapid
            // reloads (e.g. a party action icon oscillating) and drops `?Width=&Height=`. Remember
            // fixed icon stage sizes per movie so async reloads keep their authored stage bounds
            // instead of ratcheting to native 64×64 DDS dimensions.
            let fixed_sizes = std::cell::RefCell::new((
                std::collections::HashMap::<String, (u32, u32)>::new(),
                None::<(u32, u32)>,
            ));
            let files = Box::new(move |url: &str| {
                let rest = if url.get(..6).is_some_and(|p| p.eq_ignore_ascii_case("img://")) {
                    Some(&url[6..])
                } else if url.get(..8).is_some_and(|p| p.eq_ignore_ascii_case("imgps://")) {
                    Some(&url[8..])
                } else {
                    None
                };
                if let Some(name) = rest {
                    // A file's picture (`FILE:<path>`, the bridge having escaped it into a path).
                    let named;
                    let name = if name.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file/")) {
                        named = format!("FILE:{}", unescape(&name[5..]));
                        named.as_str()
                    } else {
                        name
                    };
                    let trimmed = name.trim_end_matches('/');
                    if movie_name_lower == "guicommunityfeatures"
                        && trimmed.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("file:"))
                    {
                        return crate::ui::profile_gallery::picture(&trimmed[5..]);
                    }
                    debug!("gui: {url}");
                    if let Some(sf) = &files_scaleform
                        && let Some(img) = sf.resolve_image(trimmed)
                    {
                        return Some(gfx::encode_png_uncompressed(&img));
                    }
                    let bare = trimmed.split('?').next().unwrap_or(trimmed).to_ascii_lowercase();
                    let fallback_stage = if let Some((w, h)) = paragon_assets::atlas::query_size(trimmed) {
                        if w > 0 && h > 0 {
                            let mut sizes = fixed_sizes.borrow_mut();
                            sizes.0.insert(bare, (w, h));
                            // In `portraits.gfx`, portrait frames (e.g. 76x76) must not overwrite the small
                            // status-effect icon fallback (23x23) used when an icon reloads at 0x0.
                            if movie_name_lower != "portraits" || (w <= 32 && h <= 32) {
                                sizes.1 = Some((w, h));
                            }
                        }
                        None
                    } else {
                        let sizes = fixed_sizes.borrow();
                        sizes
                            .0
                            .get(&bare)
                            .copied()
                            .or_else(|| (movie_name_lower == "portraits").then(|| sizes.1.unwrap_or((23, 23))))
                    };
                    let portrait_stage = (
                        paragon_core::gui::portrait::PORTRAIT_SIZE,
                        paragon_core::gui::portrait::PORTRAIT_SIZE,
                    );
                    return pictures
                        .borrow_mut()
                        .picture_for_stage_with_fallback(trimmed, Some(portrait_stage), fallback_stage)
                        .map(|(p, stage)| match stage {
                            Some((w, h)) => paragon_gui::smooth::image_as_swf(&p, w, h),
                            None => gfx::encode_png_uncompressed(&p),
                        });
                }
                let file = url.rsplit('/').next().unwrap_or("");
                if let Some(sf) = &files_scaleform
                    && let Some(child) = sf.child_swf(file)
                {
                    return Some(paragon_gui::patch::unpack(&child).unwrap_or_else(|| child.as_ref().clone()));
                }
                // A movie loaded into a movie (the fonts' or a mod SWF override): `.swf` checked before `.gfx`.
                files_cache
                    .converted_patched(&install, file, files_scaleform.as_ref(), false)
                    .ok()
                    .map(|s| s.as_ref().clone())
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
                tags: crate::conversation::dialogue::talks::dialog_tags(&index),
                lend: lend.clone(),
                scaleform: scaleform.cloned(),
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
            gui.set_record_commands(false);
            // `minimap.gfx`'s `CameraIcon` sprite uses `Overlay` strictly inside the opaque circular minimap disc,
            // blending only with the minimap's own map texture and never with the 3D scene behind it. Keeping its own
            // texture avoids re-rendering and re-submitting `minimap` on every frame.
            if movie.name == "minimap" {
                gui.set_keep_own_blends(true);
            }
            // The game's two fonts, as its GFxFontMap names them (cached once per overlay generation).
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
