//! The Ruffle host's movies: each converted to plain SWF once, its view and record made, its node and picture,
//! its stop.

use crate::ui::gui::InterfaceFrame;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use paragon_assets::atlas::Atlases;
use paragon_core::gui::pointer::{self, StopCall};
use paragon_core::gui::tree::Tree;
use paragon_gui::gfx;
use paragon_gui::player::{ExternalValue, Gui, InitValue};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// Returns `true` for interactive light-parchment ability/level-up movies that use the dark-ink parchment Detailed
/// Stats theme, export `parchment_linebreak`, and support formula hover tooltips on their description text fields.
pub(super) fn is_parchment_ability_movie(name: &str) -> bool {
    name.eq_ignore_ascii_case("abilities")
        || name.eq_ignore_ascii_case("levelup")
        || name.eq_ignore_ascii_case("chargen")
        || name.eq_ignore_ascii_case("skills")
        || name.eq_ignore_ascii_case("crafting")
}

/// A movie made plain SWF, or why it could not be.
type Converted = Result<Arc<[u8]>, String>;

fn hash_swf_bytes(bytes: &[u8]) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    hasher.finish()
}

/// App-owned cache of converted SWF movie definitions (`ScaleformManager` +0x18, `GetMovieDef` 0x005146E0) and GUI
/// atlas tables, shared with background pre-conversion (`convert_ahead`) and movie file loaders via `Arc`.
///
/// Each movie is made plain SWF once per app (issue #93: every open converted it again, about 0.15 s a movie and 6 s
/// for the crafting screen's, #216, on the main thread), by its file name. The conversion is a function of the
/// install's files alone (the movie and the atlases' pictures its tags name), so the copy is the same as a conversion
/// at the open.
///
/// Left unported, for that reason, is the exe's choice of when one goes: `GUIScene::OnNotified` 0x00A55A70, on a
/// change of the scene's "Cached" attribute (scene +0xA8), asks the GUI system for the scene's id by its name (slot
/// 0x30, `SceneIdByName` 0x00523ED0) and has it `CacheScene` (slot 0x50, 0x00524140: the id joins the list at system
/// +0x6C and the definition is loaded ahead) when the attribute is set, or `UncacheScene` (slot 0x54, 0x00524070: the
/// id leaves the list and the definition is erased unless the movie is up) when it is clear; the list's one reader,
/// `CloseScreen` 0x00523FF0, erases a closed scene's definition unless its id is listed (`RemoveMovie` 0x005151C0). A
/// scene opened makes its view anew from the definition either way (`CreateMovieView` 0x00514940), and a definition
/// erased is read again from the same file, so the attribute decides only when the file is read: here every definition
/// is held, as though every scene were cached, and no scene has the attribute.
#[derive(Resource, Clone, Default)]
pub(crate) struct MovieCache(Arc<MovieCacheInner>);

#[derive(Default)]
struct MovieCacheState {
    reset_generation: u64,
    overlay_generation: Option<u64>,
    patch_generation: Option<u64>,
    converted: HashMap<String, Arc<OnceLock<Converted>>>,
    /// Patched/smoothed vanilla movies for the active `(overlay_generation, patch_generation)`,
    /// keyed by `(resolved_lower, smooth_bitmaps, font_scale_pct)`.
    final_swf: HashMap<(String, bool, u16), Arc<OnceLock<Converted>>>,
    /// Processed standalone mod movies for the active `(overlay_generation, patch_generation)`,
    /// keyed by `(movie_name_lower, swf_hash, swf_len, smooth)`.
    mod_swf: HashMap<(String, u64, usize, bool), Arc<OnceLock<Arc<[u8]>>>>,
    /// Cached bilinear-smoothed 1-frame SWFs for static `img://` icons (cleared on reset / overlay generation change).
    img_swf: Option<paragon_assets::cache::LruCache<String, Arc<[u8]>>>,
    atlases: Option<Atlases>,
    fonts: Option<Option<(Arc<[u8]>, Arc<[u8]>)>>,
    /// Cached localized Scaleform font library (`fonts_<locale>.gfx` -> fallback `fonts_en-us.gfx`) converted to SWF
    /// with `$TitleFont` / `$BodyFont` `ExportAssets`, scaled for `(locale, font_scale_pct)` and invalidated on overlay reload.
    font_lib: Option<(String, u16, Option<Arc<[u8]>>)>,
    dialog_tags: Option<Arc<[(String, String)]>>,
}

#[derive(Default)]
struct MovieCacheInner {
    state: Mutex<MovieCacheState>,
}

impl MovieCache {
    /// Clears all cached movie conversions, atlases, icon SWFs, fonts, and dialog tags in place (used on campaign
    /// switches so long-lived movies such as `popuplayer` and `tooltips` sharing this `MovieCache` immediately see the
    /// newly mounted campaign's atlases and icons).
    pub(crate) fn reset(&self) {
        let mut state = self.0.state.lock().unwrap();
        let next_gen = state.reset_generation.wrapping_add(1);
        *state = MovieCacheState {
            reset_generation: next_gen,
            ..MovieCacheState::default()
        };
    }
    fn sync_overlay(index: &paragon_assets::Index, state: &mut MovieCacheState) {
        let generation = index.overlay_generation();
        if state.overlay_generation != Some(generation) {
            state.overlay_generation = Some(generation);
            state.converted.clear();
            state.final_swf.clear();
            state.mod_swf.clear();
            state.img_swf = None;
            state.atlases = None;
            state.fonts = None;
            state.font_lib = None;
            state.dialog_tags = None;
        }
    }

    fn sync_generations(index: &paragon_assets::Index, patch_generation: u64, state: &mut MovieCacheState) {
        Self::sync_overlay(index, state);
        if state.patch_generation != Some(patch_generation) {
            state.patch_generation = Some(patch_generation);
            state.final_swf.clear();
            state.mod_swf.clear();
        }
    }

    pub(super) fn fresh_atlases(&self, index: &Arc<paragon_assets::Index>) -> Atlases {
        let mut state = self.0.state.lock().unwrap();
        Self::sync_overlay(index, &mut state);
        state.atlases.get_or_insert_with(|| Atlases::new(index.clone())).fresh()
    }

    /// Returns a cached bilinear-smoothed SWF for a static `img://` icon (or builds and caches it under the active
    /// overlay generation) so reopening Inventory/Store/Abilities/Radial skips ERF reads, DDS decodes, and SWF builds.
    pub(super) fn cached_img_swf(
        &self,
        index: &paragon_assets::Index,
        key: &str,
        make: impl FnOnce() -> Option<Arc<[u8]>>,
    ) -> Option<Arc<[u8]>> {
        const MAX_ENTRIES: usize = 512;
        const MAX_BYTES: usize = 32 * 1024 * 1024;
        let generation = index.overlay_generation();
        let reset_gen = {
            let mut state = self.0.state.lock().unwrap();
            Self::sync_overlay(index, &mut state);
            if let Some(hit) = state.img_swf.as_mut().and_then(|c| c.get(key).cloned()) {
                return Some(hit);
            }
            state.reset_generation
        };
        let built = make()?;
        let mut state = self.0.state.lock().unwrap();
        if state.reset_generation == reset_gen && state.overlay_generation == Some(generation) {
            let cache = state
                .img_swf
                .get_or_insert_with(|| paragon_assets::cache::LruCache::with_budget(MAX_ENTRIES, MAX_BYTES));
            cache.insert(key.to_owned(), built.clone(), built.len());
        }
        Some(built)
    }

    /// Reads and caches `nogard_text.ttf` and `nogard.ttf` once per overlay generation as shared `Arc<[u8]>`.
    pub(super) fn fonts(&self, index: &Arc<paragon_assets::Index>) -> Option<(Arc<[u8]>, Arc<[u8]>)> {
        let (reset_gen, generation) = {
            let mut state = self.0.state.lock().unwrap();
            Self::sync_overlay(index, &mut state);
            if let Some(cached) = &state.fonts {
                return cached.clone();
            }
            (state.reset_generation, index.overlay_generation())
        };
        let loaded = match (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
            (Ok(text), Ok(title)) => Some((Arc::from(text), Arc::from(title))),
            _ => None,
        };
        let mut state = self.0.state.lock().unwrap();
        if state.reset_generation == reset_gen && state.overlay_generation == Some(generation) {
            state.fonts = Some(loaded.clone());
        }
        loaded
    }

    /// Reads, converts, and caches the active locale's Scaleform font library (`fonts_<locale>.gfx`, falling back to
    /// `fonts_en-us.gfx`, matching `ScaleformManager::Initialize` 0x00515FE0) with `$TitleFont` and `$BodyFont`
    /// `ExportAssets` synthesized and all embedded fonts scaled to `font_scale_pct` (`85..=200`, default `100` = `1.0x`).
    pub(super) fn font_library(&self, index: &Arc<paragon_assets::Index>, font_scale_pct: u16) -> Option<Arc<[u8]>> {
        let font_scale_pct = paragon_plugin::gui::UiFontScale(font_scale_pct).clamped();
        let locale = index.language().to_ascii_lowercase();
        let (reset_gen, generation) = {
            let mut state = self.0.state.lock().unwrap();
            Self::sync_overlay(index, &mut state);
            if let Some((cached_locale, cached_scale, cached)) = &state.font_lib
                && *cached_locale == locale
                && *cached_scale == font_scale_pct
            {
                return cached.clone();
            }
            (state.reset_generation, index.overlay_generation())
        };
        let font_scale = paragon_plugin::gui::UiFontScale(font_scale_pct).scale_factor();
        let candidates = [format!("fonts_{locale}.gfx"), "fonts_en-us.gfx".to_owned()];
        let loaded: Option<Arc<[u8]>> = candidates.iter().find_map(|candidate| {
            let resolved = Self::resolve_movie_file(index, candidate);
            let bytes = index.read(&resolved).ok()?;
            let (swf, _) = gfx::to_swf(&bytes, &mut |_| None).ok()?;
            let exported = paragon_gui::fonts::with_font_lib_exports(&swf)?;
            let scaled = paragon_gui::fonts::scale_fonts_in_swf(&exported, font_scale).unwrap_or(exported);
            info!(
                "gui: loaded localized font library {resolved} ({} bytes, font_scale={font_scale_pct}%)",
                scaled.len()
            );
            Some(Arc::from(scaled))
        });
        let mut state = self.0.state.lock().unwrap();
        if state.reset_generation == reset_gen && state.overlay_generation == Some(generation) {
            state.font_lib = Some((locale, font_scale_pct, loaded.clone()));
        }
        loaded
    }

    /// Reads and caches 2DA table 143 (`dialog_tags`) once per overlay generation as a shared slice so opening
    /// any GUI movie skips scanning the worksheet.
    pub(super) fn dialog_tags(&self, index: &paragon_assets::Index) -> Arc<[(String, String)]> {
        let (reset_gen, generation) = {
            let mut state = self.0.state.lock().unwrap();
            Self::sync_overlay(index, &mut state);
            if let Some(cached) = &state.dialog_tags {
                return cached.clone();
            }
            (state.reset_generation, index.overlay_generation())
        };
        let loaded: Arc<[(String, String)]> = crate::conversation::dialogue::talks::dialog_tags(index).into();
        let mut state = self.0.state.lock().unwrap();
        if state.reset_generation == reset_gen && state.overlay_generation == Some(generation) {
            state.dialog_tags = Some(loaded.clone());
        }
        loaded
    }

    /// Resolves a Scaleform movie filename (`ScaleformResourceFile` 0x00523220): tries `<stem>.swf` before
    /// `<stem>.gfx` so `.swf` mod overrides replace shipped `.gfx` files.
    pub(super) fn resolve_movie_file(index: &paragon_assets::Index, file: &str) -> String {
        let Some((stem, ext)) = file.rsplit_once('.') else {
            return file.to_owned();
        };
        if !ext.eq_ignore_ascii_case("swf") && !ext.eq_ignore_ascii_case("gfx") {
            return file.to_owned();
        }
        let swf = format!("{stem}.swf");
        if index.has(&swf) { swf } else { format!("{stem}.gfx") }
    }

    /// The movie `file` (`quickbar.swf` / `quickbar.gfx`) as plain SWF, converted the first time it is asked for; a
    /// second asker while it is being converted waits for that conversion. Prefers `<stem>.swf` over `<stem>.gfx`
    /// (`ScaleformResourceFile` 0x00523220).
    pub(super) fn converted(&self, index: &Arc<paragon_assets::Index>, file: &str) -> Converted {
        let resolved = Self::resolve_movie_file(index, file);
        self.kept_movie_for(Some(index), &resolved, || {
            let _phase = paragon_assets::profile::phase("gui to_swf");
            let mut at = self.fresh_atlases(index);
            let bytes = index.read(&resolved).map_err(|e| e.to_string())?;
            let (mut swf, report) = gfx::to_swf(&bytes, &mut |n| at.image(n))?;
            let stem = resolved.rsplit_once('.').map_or(resolved.as_str(), |(s, _)| s);
            // Inline non-font `ImportAssets` libraries (e.g. `gp_abilities.gfx` importing `BM_ButtonSet` from
            // `BattleMenu.swf`): Ruffle's `load_import_assets` only preloads one pass and aborts before `ExportAssets`
            // if the imported library itself has an `ImportAssets` tag (`gfxfontlib.swf`), leaving imported IDs
            // unregistered. Keep `gfxfontlib.swf` external so fonts stay shared across movies.
            swf = paragon_gui::inline_imports::inline_imported_assets(&swf, &mut |url| {
                let lib_file = url.rsplit('/').next().unwrap_or(url);
                let lib_stem = lib_file.rsplit_once('.').map_or(lib_file, |(s, _)| s);
                if lib_stem.eq_ignore_ascii_case("gfxfontlib") || lib_stem.eq_ignore_ascii_case(stem) {
                    return None;
                }
                self.converted(index, lib_file).ok().map(|s| s.to_vec())
            });
            if (stem.eq_ignore_ascii_case("minimap") || stem.eq_ignore_ascii_case("map"))
                && let Some(patched) = paragon_gui::patch::skip_empty_map_note_image(&swf)
            {
                swf = patched;
            }
            if stem.eq_ignore_ascii_case("radialquickbar")
                && let Some(patched) = paragon_gui::patch::guard_floating_tooltip_background_init(&swf)
            {
                swf = patched;
            }
            if stem.eq_ignore_ascii_case("gp_inventory") {
                if let Some(patched) = paragon_gui::patch::disable_stagger_initial_load(&swf) {
                    swf = patched;
                }
                if let Some(patched) = paragon_gui::patch::fix_gp_inventory_category_icons(&swf) {
                    swf = patched;
                }
            }
            // Console `gp_abilities`/`gp_levelup` dim unlearned icons with a 75% black quad (`#000000`) that visibly
            // darkens during fade-in; PC `abilities`/`levelup` use a 60% parchment wash (`#D7C58C`) and must keep it.
            if (stem.eq_ignore_ascii_case("gp_abilities") || stem.eq_ignore_ascii_case("gp_levelup"))
                && let Some(patched) = paragon_gui::patch::dim_book_ability_icons_via_color_transform(&swf)
            {
                swf = patched;
            }
            if stem.eq_ignore_ascii_case("gp_saveload")
                && let Some(patched) = paragon_gui::patch::guard_element_double_init(&swf)
            {
                swf = patched;
            }
            if stem.eq_ignore_ascii_case("gp_floatylayer")
                && let Some(patched) = paragon_gui::patch::attach_console_pause_indicator(&swf)
            {
                swf = patched;
            }
            // Export a parchment-colored horizontal rule for Detailed Stats section dividers on light-parchment screens.
            if is_parchment_ability_movie(stem)
                && let Some(patched) = paragon_gui::patch::inject_horizontal_rule_export(
                    &swf,
                    "parchment_linebreak",
                    280,
                    [0x4A, 0x33, 0x1C],
                )
            {
                swf = patched;
            }
            // Export a gold horizontal rule for Detailed Stats `Set Bonus` dividers on `itemexamine.gfx` and hook
            // `ItemExamine.GetExamineText` / `ItemUtils.SetupEquipableTooltip` so `Set Bonus` renders in its own
            // section after requirements, stats, properties, and runes.
            if stem.eq_ignore_ascii_case("itemexamine")
                && let Some(patched) = paragon_gui::patch::inject_horizontal_rule_export(
                    &swf,
                    "itemexamine_linebreak",
                    300,
                    [0xCE, 0xB8, 0x74],
                )
            {
                swf = patched;
            }
            if (stem.eq_ignore_ascii_case("itemexamine")
                || stem.eq_ignore_ascii_case("inventory")
                || stem.eq_ignore_ascii_case("store")
                || stem.eq_ignore_ascii_case("itemupgrade")
                || stem.eq_ignore_ascii_case("quickbar"))
                && let Some(patched) = paragon_gui::patch::append_item_set_bonus_hook(&swf)
            {
                swf = patched;
            }
            // Strip the dead online "Logged Out" widget from every screen (startmenu2, mainmenu/Esc, optionsmenu,
            // chargen, prccontentmanager, guicommunityfeatures): no BioWare online servers exist.
            for instance in ["LoginWidgetContainer_mc", "LoginWidget_mc"] {
                if let Some(patched) = paragon_gui::patch::remove_timeline_instance(&swf, instance) {
                    swf = patched;
                }
            }
            // Replace the dead EA store & download progress tabs in Downloadable Content with `Installed Content` + `Paragon Mods`.
            if stem.eq_ignore_ascii_case("prccontentmanager") || stem.eq_ignore_ascii_case("gp_prccontentmanager") {
                let tab_lbl = paragon_core::i18n::tr("Paragon Mods");
                let ver_lbl = paragon_core::i18n::tr("Version:");
                let link_lbl = paragon_core::i18n::tr("Link:");
                let labels = paragon_gui::content_movie::ContentLabels {
                    paragon_tab: &tab_lbl,
                    version: &ver_lbl,
                    link: &link_lbl,
                };
                let patched = if stem.eq_ignore_ascii_case("prccontentmanager") {
                    paragon_gui::content_movie::patch_content_manager_with_labels(&swf, labels)
                } else {
                    paragon_gui::content_movie::patch_console_content_manager_with_labels(&swf, labels)
                };
                if let Some(patched) = patched {
                    swf = patched;
                }
            }
            if stem.eq_ignore_ascii_case("journal")
                && let Some(patched) = paragon_gui::content_movie::strip_journal_bioware_points(&swf)
            {
                swf = patched;
            }
            // Enable HTML on Crafting's `Description_mc` (`gp_crafting.gfx` and `crafting.gfx`) so Detailed Stats
            // annotations on potions, poisons, traps, and runes render formatted instead of raw HTML tags.
            if (stem.eq_ignore_ascii_case("gp_crafting") || stem.eq_ignore_ascii_case("crafting"))
                && let Some(patched) = paragon_gui::patch::enable_edit_text_html(&swf, "Description_mc")
            {
                swf = patched;
            }
            // `SharedLibrary.SimplePortrait.UpdatePortraitPicture` sets `PortraitPicture_mc.blendMode = "overlay"`.
            // In `DAOrigins.exe`, `Eclipse::ScaleformRenderer::ApplyBlendMode` (0x00A1FC20, table 0x00C1C840) maps
            // `Blend_Overlay` (13) to `(ADD, SRCALPHA, INVSRCALPHA)` (normal alpha blending), whereas Ruffle runs
            // Flash 8's Overlay shader and washes the hero's face out with `PortraitBg_mc` (#653).
            if (stem.eq_ignore_ascii_case("chargen") || stem.eq_ignore_ascii_case("gp_chargen"))
                && let Some(patched) = paragon_gui::patch::fix_simple_portrait_blend_mode(&swf)
            {
                swf = patched;
            }
            info!(
                "gui: {resolved}: {} tags, {}/{} pictures from the atlases, {} missing",
                report.tags,
                report.resolved,
                report.external,
                report.missing.len()
            );
            Ok(Arc::from(swf))
        })
    }

    /// Converts `file` via [`Self::converted`], applies matching mod SWF patchers, and optionally applies
    /// bitmap-fill smoothing, caching the final `Arc<[u8]>` for the active `(overlay_generation, patch_generation)`
    /// and evicting stale entries whenever either generation advances.
    pub(super) fn converted_patched(
        &self,
        index: &Arc<paragon_assets::Index>,
        file: &str,
        scaleform: Option<&paragon_plugin::gui::ModScaleform>,
        smooth_bitmaps: bool,
        font_scale_pct: u16,
    ) -> Converted {
        let font_scale_pct = paragon_plugin::gui::UiFontScale(font_scale_pct).clamped();
        let resolved = Self::resolve_movie_file(index, file);
        if let Some(sf) = scaleform
            && let Some(child) = sf.child_swf(file).or_else(|| sf.child_swf(&resolved))
        {
            let swf = paragon_gui::patch::unpack(&child).unwrap_or_else(|| child.as_ref().clone());
            return Ok(Arc::from(swf));
        }
        let stem = resolved.rsplit_once('.').map_or(resolved.as_str(), |(s, _)| s);
        if stem.eq_ignore_ascii_case("gfxfontlib")
            && let Some(font_lib) = self.font_library(index, font_scale_pct)
        {
            return Ok(font_lib);
        }
        let effective_font_scale_pct = if is_console_movie_stem(stem) {
            paragon_plugin::gui::UiFontScale::DEFAULT
        } else {
            font_scale_pct
        };
        let patch_generation = scaleform.map_or(0, paragon_plugin::gui::ModScaleform::patch_generation);
        let cell = {
            let mut state = self.0.state.lock().unwrap();
            Self::sync_generations(index, patch_generation, &mut state);
            state
                .final_swf
                .entry((resolved.to_ascii_lowercase(), smooth_bitmaps, effective_font_scale_pct))
                .or_default()
                .clone()
        };
        cell.get_or_init(|| {
            let base = self.converted(index, &resolved)?;
            let patched = if let Some(sf) = scaleform {
                let movie_name = resolved.rsplit_once('.').map_or(resolved.as_str(), |(s, _)| s);
                if sf.has_patches_for(movie_name) {
                    Arc::from(sf.apply_movie_patches(movie_name, base.to_vec()))
                } else {
                    base
                }
            } else {
                base
            };
            let font_scale = paragon_plugin::gui::UiFontScale(effective_font_scale_pct).scale_factor();
            let font_scaled = if (font_scale - 1.0).abs() > 1e-4
                && let Some(scaled) = paragon_gui::fonts::scale_movie_fonts_and_edit_texts(&patched, font_scale)
            {
                Arc::from(scaled)
            } else {
                patched
            };
            if smooth_bitmaps {
                Ok(Arc::from(paragon_gui::smooth::smooth_bitmap_fills(&font_scaled)))
            } else {
                Ok(font_scaled)
            }
        })
        .clone()
    }

    /// Unpacks, inlines imported libraries, applies mod SWF patches, and optionally smooths bitmap fills
    /// for a standalone mod movie, caching the result as `Arc<[u8]>` by content hash, smoothing flag,
    /// overlay generation, and patch generation so reopening a mod movie does not reprocess it.
    pub(super) fn converted_mod_movie(
        &self,
        index: &Arc<paragon_assets::Index>,
        movie_name: &str,
        raw_swf: &[u8],
        scaleform: Option<&paragon_plugin::gui::ModScaleform>,
        smooth_bitmaps: bool,
    ) -> Arc<[u8]> {
        let patch_generation = scaleform.map_or(0, paragon_plugin::gui::ModScaleform::patch_generation);
        let name_lower = movie_name.to_ascii_lowercase();
        let content_hash = hash_swf_bytes(raw_swf);
        let content_len = raw_swf.len();
        let cell = {
            let mut state = self.0.state.lock().unwrap();
            Self::sync_generations(index, patch_generation, &mut state);
            state
                .mod_swf
                .retain(|(n, h, l, _), _| n != &name_lower || (*h == content_hash && *l == content_len));
            state
                .mod_swf
                .entry((name_lower, content_hash, content_len, smooth_bitmaps))
                .or_default()
                .clone()
        };
        cell.get_or_init(|| {
            let unpacked = paragon_gui::patch::unpack(raw_swf).unwrap_or_else(|| raw_swf.to_vec());
            let inlined = paragon_gui::inline_imports::inline_imported_assets(&unpacked, &mut |url| {
                let lib_file = url.rsplit('/').next().unwrap_or(url);
                if let Some(sf) = scaleform
                    && let Some(child) = sf.child_swf(lib_file)
                {
                    return Some(paragon_gui::patch::unpack(&child).unwrap_or_else(|| child.as_ref().clone()));
                }
                self.converted_patched(
                    index,
                    lib_file,
                    scaleform,
                    false,
                    paragon_plugin::gui::UiFontScale::DEFAULT,
                )
                .ok()
                .map(|s| s.to_vec())
            });
            let patched = match scaleform {
                Some(sf) => sf.apply_movie_patches(movie_name, inlined),
                None => inlined,
            };
            let final_bytes = if smooth_bitmaps {
                paragon_gui::smooth::smooth_bitmap_fills(&patched)
            } else {
                patched
            };
            Arc::from(final_bytes)
        })
        .clone()
    }

    /// The movie `file` as `make` makes it, the first time it is asked for, then the one kept, a failure too: the
    /// definitions' map of `ScaleformManager::GetMovieDef` 0x005146E0 (+0x10), which keeps what
    /// `GFxLoader::CreateMovie` gave, none included, so that `CreateMovieView` 0x00514940 loads a movie once however
    /// many views are made of it.
    #[cfg(test)]
    fn kept_movie(&self, file: &str, make: impl FnOnce() -> Converted) -> Converted {
        self.kept_movie_for(None, file, make)
    }

    fn kept_movie_for(
        &self,
        index: Option<&paragon_assets::Index>,
        file: &str,
        make: impl FnOnce() -> Converted,
    ) -> Converted {
        let cell = {
            let mut state = self.0.state.lock().unwrap();
            if let Some(index) = index {
                Self::sync_overlay(index, &mut state);
            }
            state.converted.entry(file.to_ascii_lowercase()).or_default().clone()
        };
        cell.get_or_init(make).clone()
    }
}

/// `ScaleformManager::PlayOutro` 0x005119F0 on a movie that is played: the call `paragon_core::gui::views::play_outro`
/// answers, made into its player, and its outro byte set.
pub(super) fn play_outro_now(gui: &mut Gui, name: &str, outro_played: &mut bool) {
    if let Some(call) = paragon_core::gui::views::play_outro(name, Some(outro_played)) {
        let args = call.argument.map(ExternalValue::String);
        gui.invoke(&call.object, &call.method, args.as_slice());
    }
}

/// What `ScaleformManager::CreateMovieView` 0x00514940 gives for a movie's name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MovieView {
    /// The view already made for the name, returned as it is (the map at +0x44, 0x005149D2-0x00514A04).
    Kept,
    /// A new view to make; made, it is the movie's (`Movie::gui`), so the next ask is `Kept` (the insert at
    /// 0x00514AC0).
    Made,
    /// None: the movie's definition could not be got (0x00514A2A), and that is kept (`kept_movie`).
    NoView,
    /// None: the manager is not up (+0x15 zero, 0x00514984), here no GPU device to play a movie on.
    NoManager,
}

/// `ScaleformManager::CreateMovieView` 0x00514940, for a movie whose view is made (`made`) or failed to be (`failed`),
/// with the manager up or not (`manager_on`). The manager is up once the GPU device is shared and stays so, so a made
/// view is kept whatever is asked first.
pub(super) fn create_movie_view(made: bool, failed: bool, manager_on: bool) -> MovieView {
    if made {
        MovieView::Kept
    } else if failed {
        MovieView::NoView
    } else if !manager_on {
        MovieView::NoManager
    } else {
        MovieView::Made
    }
}

/// The movies played converted ahead, in priority order, across a bounded worker pool while the first area
/// loads (or after a campaign switch), so the start menu, loading covers, and early HUD/screens find them
/// already converted without blocking the main thread or starving level loading.
pub(crate) fn convert_ahead(cache: MovieCache, index: Arc<paragon_assets::Index>, mut movies: Vec<String>) {
    const PRIORITY: [&str; 21] = [
        "startmenu2",
        "load_town",
        "load_light",
        "popuplayer",
        "floatylayer",
        "saveload",
        "chargen",
        "partypicker",
        "quickbar",
        "battlemenu",
        "radialquickbar",
        "portraits",
        "minimap",
        "notifications",
        "conversation",
        "bookback",
        "inventory",
        "characterrecord",
        "abilities",
        "journal",
        "map",
    ];
    movies.sort_by_key(|name| PRIORITY.iter().position(|p| *p == name).unwrap_or(PRIORITY.len()));
    let mut stems = Vec::with_capacity(movies.len() + 1);
    if index.has("gfxfontlib.swf") || index.has("gfxfontlib.gfx") {
        stems.push("gfxfontlib".to_owned());
    }
    // Pre-convert only the active PC movie list; console `gp_*` variants convert on demand when controller UI
    // activates, and `converted_patched` runs lazily on movie open so MovieCache doesn't keep duplicate copies
    // for every unopened screen (#645).
    for logical in movies {
        if !is_console_movie_stem(&logical) {
            stems.push(logical);
        }
    }
    if stems.is_empty() {
        return;
    }
    spawn_convert_pool(cache, index, stems);
}

/// Pre-converts console (`gp_*`, `battlemenu`, `radialquickbar`) variants across the bounded worker pool when
/// controller UI activates so controller menus open without first-open hitching, while keyboard/mouse sessions pay
/// zero memory or conversion time for unused console movies (#645).
pub(crate) fn convert_ahead_console(cache: MovieCache, index: Arc<paragon_assets::Index>, movies: Vec<String>) {
    let mut stems = Vec::new();
    for logical in movies {
        if is_console_movie_stem(&logical)
            && !stems.iter().any(|s| s == &logical)
            && (index.has(&format!("{logical}.swf")) || index.has(&format!("{logical}.gfx")))
        {
            stems.push(logical.clone());
        }
        for container_open in [false, true] {
            if let Some(stem) = paragon_core::gui::controller::console_movie_stem(&logical, container_open)
                && stem != logical
                && !stems.iter().any(|s| s == stem)
                && (index.has(&format!("{stem}.swf")) || index.has(&format!("{stem}.gfx")))
            {
                stems.push(stem.to_owned());
            }
        }
    }
    if stems.is_empty() {
        return;
    }
    spawn_convert_pool(cache, index, stems);
}

fn spawn_convert_pool(cache: MovieCache, index: Arc<paragon_assets::Index>, stems: Vec<String>) {
    let queue = Arc::new(std::sync::Mutex::new(std::collections::VecDeque::from(stems)));
    let workers = std::thread::available_parallelism()
        .map_or(2, std::num::NonZero::get)
        .clamp(1, 4);
    for worker in 0..workers {
        let cache = cache.clone();
        let index = index.clone();
        let queue = queue.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("gui movies converted ahead {worker}"))
            .spawn(move || {
                loop {
                    let next = queue.lock().ok().and_then(|mut q| q.pop_front());
                    let Some(movie) = next else {
                        break;
                    };
                    paragon_assets::profile::on_pool(|| {
                        let file = format!("{movie}.swf");
                        let _ = cache.converted(&index, &file);
                    });
                }
            });
        if let Err(e) = spawned {
            if worker == 0 {
                warn!("gui: the movies are converted as they open: {e}");
            }
            break;
        }
    }
}

#[derive(Resource)]
pub(crate) struct MovieNames(pub(crate) Vec<String>);

/// A movie's picture: a texture of the window's size with no bytes of its own, which wgpu clears to zero (transparent
/// black) before its first use; the movie's frames are copied into it on the GPU. One filled on the CPU was 8 MB a
/// movie at 1920 by 1080, 33 movies made and uploaded at every start (issue #93).
pub(super) fn blank_image(size: (u32, u32)) -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
    let mut image = Image::new_uninit(
        Extent3d {
            width: size.0,
            height: size.1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// Shared 1×1 transparent placeholder assigned to every [`MovieNode`] that does not currently own a full-window
/// render-copy texture (closed movies, or all movies while `InterfaceFrame::on` composites directly over `ViewTarget`).
pub(super) fn placeholder_image() -> Image {
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    Image::new_fill(
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// The node a movie's picture is on.
#[derive(Component)]
pub(crate) struct MovieNode(pub(crate) String);

/// Stashed alternate-mode player (`PC` vs `XBOX`/`PS3`) for a persistent dual-variant HUD/overlay movie
/// (`minimap`, `portraits`, `notifications`, `floatylayer`, `popuplayer`) so switching between keyboard/mouse
/// and controller swaps warm players in place instead of destroying and rebuilding 5 Ruffle players every toggle.
pub(super) struct DormantVariant {
    pub(super) gui: Gui,
    pub(super) size: (u32, u32),
    pub(super) scale: f64,
    pub(super) own: (u32, u32),
    pub(super) elapsed: f32,
    pub(super) time_scale: Arc<Mutex<f32>>,
    pub(super) started: bool,
    pub(super) picture_bound: bool,
    pub(super) portraits_bound: HashMap<String, (u64, u64)>,
    pub(super) loaded_stem: String,
    pub(super) loaded_platform: &'static str,
    pub(super) overlay_generation: u64,
    pub(super) font_scale: u16,
    pub(super) had_gamepad_listener: bool,
}

/// Whether `stem` is a Console / Ferelden on the Couch movie (`gp_*`, `radialquickbar`, `battlemenu`), which already
/// uses large 18pt TV-sized fonts and therefore stays at `1.0x` regardless of PC [`UiFontScale`].
pub(in crate::ui::gui) fn is_console_movie_stem(stem: &str) -> bool {
    stem.get(..3).is_some_and(|p| p.eq_ignore_ascii_case("gp_"))
        || stem.eq_ignore_ascii_case("radialquickbar")
        || stem.eq_ignore_ascii_case("battlemenu")
}

/// Whether `name` is a persistent HUD/overlay movie whose alternate input-mode variant stays warm while inactive.
pub(super) fn retains_dormant_variant(name: &str) -> bool {
    matches!(
        name,
        "minimap" | "portraits" | "notifications" | "floatylayer" | "popuplayer"
    )
}

/// One movie: its player (once the GPU is there), the picture its node shows.
pub(super) struct Movie {
    pub(super) name: String,
    pub(super) node: Entity,
    /// Lazily allocated full-window image owned by this movie only while `!frame.on && gui.is_some() && !hid`.
    /// When `None`, `node`'s `ImageNode` displays the shared 1×1 transparent placeholder.
    pub(super) image: Option<Handle<Image>>,
    pub(super) gui: Option<Gui>,
    pub(super) size: (u32, u32),
    /// Last `ViewportDimensions::scale_factor` applied to `gui`, so live UI-scale changes trigger resize + relayout.
    pub(super) scale: f64,
    /// The movie's own stage size, which its layout code is told (`_root.OriginalStageWidth`).
    pub(super) own: (u32, u32),
    pub(super) elapsed: f32,
    /// The movie's time scale (`GuiMovie` +0x30), its player's [`Hook`]'s: set by its `SetTimeScale`, its step's dt
    /// times it.
    pub(super) time_scale: Arc<Mutex<f32>>,
    pub(super) started: bool,
    /// The buttons this movie was sent the double click of and not yet the release (the held mask's bit button + 4,
    /// `GuiMovie::MouseDown` 0x00518970).
    pub(super) double: [bool; 3],
    /// The buttons this movie was sent the press of and not yet the release (see `drive`: the release is the movie's
    /// whatever the pointer does meanwhile, as the manager's capture movie gets it, 0x00512340).
    pub(super) held: [bool; 3],
    /// The movie's picture the engine renders into has been given its target (the paperdoll's, gui::paperdoll.rs).
    pub(super) picture_bound: bool,
    /// The portraits' targets the movie has been given, mapped to each target's `(generation, draw_rev)` (drive_movies.rs).
    pub(super) portraits_bound: HashMap<String, (u64, u64)>,
    /// Accumulated real-time seconds since the last token observer pump, flushed at 30 Hz or on immediate events.
    pub(super) token_accum: f32,
    /// The movie has been drawn once, so its picture holds something to keep while nothing changes.
    pub(super) drawn: bool,
    /// Whether the movies were drawn over the frame when it was (its picture is made for one or the other).
    pub(super) drawn_over: bool,
    /// The loading screen's Outro has been played.
    pub(super) outro_played: bool,
    /// The movie was told `_root.FinishSceneFromGame` (a screen closed): not told again as it is dropped.
    pub(super) finished: bool,
    /// The scene is hidden (HideMovie done): frozen until shown again.
    pub(super) hid: bool,
    /// Cached `hit_test` answer for `(at, hit)` while the cursor is stationary and the movie's stage is unchanged.
    pub(super) last_hit: Option<((i32, i32), bool)>,
    /// Standalone mod SWF specification when this movie is registered by a mod via `ModScaleform`.
    pub(super) mod_movie: Option<paragon_plugin::gui::ModMovieSpec>,
    /// Actual `.gfx`/`.swf` stem currently loaded in [`Self::gui`] (e.g., `"inventory"` vs `"gp_inventory"` or
    /// `"gp_container"`), used to hot-swap between PC and console movies when input modality changes.
    pub(super) loaded_stem: String,
    pub(super) loaded_platform: &'static str,
    /// Asset overlay generation (`Install::overlay_generation`) under which [`Self::gui`] was created.
    pub(super) loaded_overlay_generation: u64,
    /// Independent PC font scale percentage (`UiFontScale`) under which [`Self::gui`] was created.
    pub(super) loaded_font_scale: u16,
    /// Warm alternate-mode player (`PC` vs `XBOX`/`PS3`) retained across live input-mode switches.
    pub(super) dormant: Option<Box<DormantVariant>>,
}

/// Movies that are always up over the game: the wheel and the keys are the game's while only these are shown, the front
/// movie's (the engine's: "the front movie only") when a screen is up.
pub(super) const HUD: [&str; 17] = [
    "load_town",
    "load_light",
    "savescreen",
    "conversation",
    "bookback",
    "bookfront",
    "quickbar",
    "battlemenu",
    "radialquickbar",
    "portraits",
    "minimap",
    "navbar",
    "notifications",
    "tooltips",
    "floatylayer",
    "armycontrol",
    "popuplayer",
];

/// The clip over each page movie's paperdoll window that holds the window's frame art (365 by 485 round the 270 by 459
/// window; the movies name no clip, so by the instance names Ruffle gives them, which are the file's). The game's
/// picture shows the figure on black between the page's own frame, the art being no part of what is drawn there (the
/// figure's window is the movie's picture `paperdoll`, given the figure's render target, gui::paperdoll.rs), so it is
/// hidden. These are also the movies whose picture `paperdoll` is that target.
pub(super) const PAPERDOLL_ART: [(&str, &str); 2] = [
    ("inventory", "_root.instance29._visible"),
    ("characterrecord", "_root.instance37._visible"),
];

/// The players, on the main thread (Ruffle's is not Send).
#[derive(Default)]
pub(super) struct Movies {
    pub(super) list: Vec<Movie>,
    placeholder: Option<Handle<Image>>,
    /// Layer indices where late-registered mod movies were inserted since the last drive frame so `drive_movies`
    /// keeps retained `Pointer` indices aligned with `list`.
    pub(super) inserted_places: Vec<usize>,
}

impl Movies {
    pub(super) fn placeholder(&mut self, images: &mut Assets<Image>) -> Handle<Image> {
        self.placeholder
            .get_or_insert_with(|| images.add(placeholder_image()))
            .clone()
    }

    /// Releases every per-movie full-window image back to the shared 1×1 placeholder (used when `InterfaceFrame::on`
    /// transitions to `true` and movies composite directly onto `ViewTarget`).
    pub(super) fn release_all_images(
        &mut self,
        images: &mut Assets<Image>,
        nodes: &mut Query<(&mut ImageNode, &mut Node), With<MovieNode>>,
        shared: &crate::ui::gui::Shared,
    ) {
        let placeholder = self.placeholder(images);
        let mut frames = shared.0.frames.lock().unwrap();
        for (i, movie) in self.list.iter_mut().enumerate() {
            if let Some(old) = movie.image.take() {
                if let Ok((mut node, _)) = nodes.get_mut(movie.node) {
                    node.image = placeholder.clone();
                }
                images.remove(old.id());
            }
            if let Some(slot) = frames.get_mut(i) {
                *slot = None;
            }
        }
    }
}

fn movie_size(
    window: Option<&Window>,
    resolution: Option<&crate::render::render_scale::RenderResolution>,
) -> (u32, u32) {
    window.map_or((1024, 768), |w| {
        resolution.map_or_else(
            || (w.physical_width(), w.physical_height()),
            |res| res.effective_size(w),
        )
    })
}

impl Movie {
    fn spawn(
        commands: &mut Commands,
        i: usize,
        name: String,
        mod_movie: Option<paragon_plugin::gui::ModMovieSpec>,
        size: (u32, u32),
        image_node: ImageNode,
    ) -> Self {
        let node = commands
            .spawn((
                MovieNode(name.clone()),
                image_node,
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                // Over the frame, in the order the movies are named.
                GlobalZIndex(1000 + i as i32),
            ))
            .id();
        Self {
            name,
            node,
            image: None,
            gui: None,
            size,
            scale: 1.0,
            own: size,
            elapsed: 0.0,
            time_scale: Arc::new(Mutex::new(paragon_core::gui::system::GUI_MOVIE_TIME_SCALE)),
            started: false,
            double: [false; 3],
            held: [false; 3],
            picture_bound: false,
            portraits_bound: Default::default(),
            token_accum: 0.0,
            drawn: false,
            drawn_over: false,
            outro_played: false,
            finished: false,
            hid: false,
            last_hit: None,
            mod_movie,
            loaded_stem: String::new(),
            loaded_platform: "",
            loaded_overlay_generation: 0,
            loaded_font_scale: paragon_plugin::gui::UiFontScale::DEFAULT,
            dormant: None,
        }
    }
}

/// Returns the layer-order insertion index for a standalone mod movie: HUD mod movies land immediately
/// after `floatylayer` (below panels, `popuplayer`, and `tooltips`), while non-HUD mod movies land
/// immediately before `popuplayer` (below popups and `tooltips`).
fn mod_movie_insert_index<'a>(mut names: impl Iterator<Item = &'a str>, len: usize, is_hud: bool) -> usize {
    if is_hud {
        names.position(|n| n == "floatylayer").map_or(len, |pos| pos + 1)
    } else {
        names.position(|n| n == "popuplayer").unwrap_or(len)
    }
}

#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
pub(super) fn spawn_nodes(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    names: Res<MovieNames>,
    mut movies: NonSendMut<Movies>,
    shared: Res<crate::ui::gui::Shared>,
    scaleform: Option<Res<paragon_plugin::gui::ModScaleform>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    render_resolution: Option<Res<crate::render::render_scale::RenderResolution>>,
) {
    let size = movie_size(windows.single().ok(), render_resolution.as_deref());
    commands.init_resource::<InterfaceFrame>();
    let mut entries: Vec<(String, Option<paragon_plugin::gui::ModMovieSpec>)> =
        names.0.iter().cloned().map(|n| (n, None)).collect();
    if let Some(sf) = scaleform {
        for spec in sf.movies_snapshot() {
            if entries.iter().any(|(n, _)| n == &spec.name) {
                continue;
            }
            let insert_at = mod_movie_insert_index(entries.iter().map(|(n, _)| n.as_str()), entries.len(), spec.is_hud);
            entries.insert(insert_at, (spec.name.clone(), Some(spec)));
        }
    }
    shared.0.frames.lock().unwrap().resize(entries.len(), None);
    let placeholder = movies.placeholder(&mut images);
    for (i, (name, mod_movie)) in entries.into_iter().enumerate() {
        movies.list.push(Movie::spawn(
            &mut commands,
            i,
            name,
            mod_movie,
            size,
            ImageNode::new(placeholder.clone()),
        ));
    }
}

/// Spawns any standalone mod movies registered after `Startup` (e.g. in `ModStage::PreInput` or mid-game) and
/// reloads mod movies whose SWF bytes changed via `ModScaleform::reload_movie_swf`.
#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
pub(super) fn sync_mod_movies(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut movies: NonSendMut<Movies>,
    shared: Res<crate::ui::gui::Shared>,
    frame: Res<InterfaceFrame>,
    scaleform: Option<Res<paragon_plugin::gui::ModScaleform>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    render_resolution: Option<Res<crate::render::render_scale::RenderResolution>>,
    mut seen_revision: Local<Option<u64>>,
) {
    let Some(sf) = scaleform else {
        return;
    };
    let rev = sf.movies_revision();
    if *seen_revision == Some(rev) {
        return;
    }
    *seen_revision = Some(rev);
    let specs = sf.movies_snapshot();
    // Cleanly close any standalone mod movie that was unregistered (e.g. mod disabled or unloaded).
    for (idx, existing) in movies.list.iter_mut().enumerate() {
        if existing.mod_movie.is_some() && !specs.iter().any(|s| s.name == existing.name) {
            existing.gui = None;
            existing.reset_session_state(true);
            existing.mod_movie = None;
            let mut frames = shared.0.frames.lock().unwrap();
            if let Some(slot) = frames.get_mut(idx) {
                *slot = None;
            }
        }
    }
    if specs.is_empty() {
        return;
    }
    let size = movie_size(windows.single().ok(), render_resolution.as_deref());
    let placeholder = movies.placeholder(&mut images);
    let mut inserted = false;
    for spec in specs {
        if let Some(existing) = movies.list.iter_mut().find(|m| m.name == spec.name) {
            let swf_changed = existing
                .mod_movie
                .as_ref()
                .is_some_and(|prev| prev.swf != spec.swf || prev.scale_mode != spec.scale_mode);
            if swf_changed {
                existing.gui = None;
                existing.reset_session_state(true);
            }
            // Always refresh metadata (`is_hud`, `hide_in_screenshots`, etc.) even when SWF bytes are identical.
            existing.mod_movie = Some(spec);
            continue;
        }
        let insert_at = mod_movie_insert_index(
            movies.list.iter().map(|m| m.name.as_str()),
            movies.list.len(),
            spec.is_hud,
        );
        let mut image_node = ImageNode::new(placeholder.clone());
        if frame.on {
            image_node.color = Color::NONE;
        }
        movies.list.insert(
            insert_at,
            Movie::spawn(
                &mut commands,
                insert_at,
                spec.name.clone(),
                Some(spec),
                size,
                image_node,
            ),
        );
        {
            let mut frames = shared.0.frames.lock().unwrap();
            if insert_at <= frames.len() {
                frames.insert(insert_at, None);
            } else {
                frames.resize(movies.list.len(), None);
            }
        }
        movies.inserted_places.push(insert_at);
        inserted = true;
    }
    if inserted {
        for (idx, movie) in movies.list.iter_mut().enumerate() {
            commands.entity(movie.node).insert(GlobalZIndex(1000 + idx as i32));
            if let Some(gui) = movie.gui.as_mut() {
                gui.set_layer_place(idx);
            }
        }
    }
}

/// A new movie's cursor: `GuiMovie::GuiMovie` 0x0051A040 makes +0xE4 the string L"standard" (0x00AE01F0, pushed at
/// 0x0051A15C).
pub(crate) const GUI_MOVIE_CURSOR: &str = "standard";

/// `GuiMovie::GuiMovie` 0x0051A040, the record `OpenMovie` 0x00514B10 makes around a view it has just made. The movie's
/// cursor (+0xE4) starts as [`GUI_MOVIE_CURSOR`] (0x0051A15C), whatever a movie of that name closed before had asked
/// for, and the view is told three things before its first frame, in this order: `_root.Filename`, the movie's name as
/// a string (0x0051A24E), then `_root.OriginalStageWidth` and `_root.OriginalStageHeight` as numbers (0x0051A28D,
/// 0x0051A2AF), the movie's own stage size, which `OpenMovie` reads from the movie's definition (0x00514BAA,
/// 0x00514BB9), not the window's. The answer is those three, for the view's making.
///
/// Left to Rust and to what Paragon already has: the view's reference count (0x0051A091, 0x0051A2C7), which
/// `Movie::gui` owns; the fields only other functions read (0x0051A098..0x0051A0C3, 0x0051A109, 0x0051A17A..0x0051A186)
/// and the empty containers (0x0051A0C6..0x0051A157); the screen-sized render target of a movie whose flags have bit 0
/// (0x0051A1C6), where every movie here draws into its own image of the view's size (`Movie::image`); the view's user
/// data and the call after it (0x0051A1FD, 0x0051A207), for which `Hook` carries the movie's name; and the name's
/// narrowing (0x0051A212).
pub(crate) fn gui_movie(tree: &mut Tree, name: &str, stage: (u32, u32)) -> [(String, InitValue); 3] {
    tree.cursors.insert(name.to_owned(), GUI_MOVIE_CURSOR.to_owned());
    [
        ("_root.Filename".to_owned(), InitValue::Str(name.to_owned())),
        ("_root.OriginalStageWidth".to_owned(), InitValue::Int(stage.0 as i32)),
        ("_root.OriginalStageHeight".to_owned(), InitValue::Int(stage.1 as i32)),
    ]
}

/// A button pressed on a movie (`GuiMovie::MouseDown` 0x00518970): plain left goes through Ruffle's `MouseButton::Left`
/// (which runs `ClipEvent::MouseDown`, `Mouse` listeners with `Mouse.LEFT = 1`, and `onPress` in exact Scaleform order
/// after hover pick); right, middle, and double-click buttons (+4) notify `Mouse` listeners via `mouse_event`.
pub(super) fn button_down(
    gui: &mut Gui,
    held: &mut [bool; 3],
    double: &mut [bool; 3],
    id: u8,
    dbl: bool,
    x: f64,
    y: f64,
) {
    if id == 0 && !dbl {
        gui.mouse_button(x, y, 0, true);
    } else {
        gui.mouse_event("onMouseDown", if dbl { id + pointer::DOUBLE_CLICK } else { id });
    }
    let slot = usize::from(id);
    if dbl {
        double[slot] = true;
    } else {
        held[slot] = true;
    }
}

/// A button released on a movie (`GuiMovie::MouseUp` 0x00518A50): the ups [`pointer::mouse_up`] gives, in its order, a
/// double click's up as button + 4 and then the plain one. Plain left up runs through Ruffle's `MouseButton::Left`
/// (`ClipEvent::MouseUp`, `Mouse` listeners with `Mouse.LEFT = 1`, then `onRelease`/`onReleaseOutside` after hover
/// pick); right, middle, and double-click ups go to `Mouse` listeners via `mouse_event`.
pub(super) fn button_up(gui: &mut Gui, held: &mut [bool; 3], double: &mut [bool; 3], id: u8, x: f64, y: f64) {
    for up in pointer::mouse_up(id, pointer::held_mask(*held, *double)) {
        if up == 0 {
            gui.mouse_button(x, y, 0, false);
        } else {
            gui.mouse_event("onMouseUp", up);
        }
    }
    // `MouseUp` 0x00518A50 forgets every button's mask.
    (*held, *double) = pointer::after_mouse_up(*held, *double);
}

impl Movie {
    /// Apply the lifecycle calls from [`pointer::stop_movie`] directly to the live Flash player.
    pub(super) fn stop(&mut self, at: (i32, i32)) {
        let mask = pointer::held_mask(self.held, self.double);
        pointer::stop_movie(self.gui.as_mut(), mask, at, |gui, call| match call {
            StopCall::Up { button, at } => button_up(
                gui,
                &mut self.held,
                &mut self.double,
                button,
                f64::from(at.0),
                f64::from(at.1),
            ),
            StopCall::Move(to) => gui.mouse_move(f64::from(to.0), f64::from(to.1)),
            StopCall::Invoke => {
                gui.invoke("_root", "FinishSceneFromGame", &[]);
                // Console `gp_worldmap.gfx` sends `WorldMap.WorldMapClosed` from `PlayOutro()` rather than
                // `FinishScene()`. Because `GUIWorldMap` is a `SCENE_B_BOOK` screen (no outro), mirror PC
                // `worldmap.gfx` by sending `WorldMap.WorldMapClosed` on stop so `TravelState` returns to `Idle`.
                if self.loaded_stem.eq_ignore_ascii_case("gp_worldmap") && !self.outro_played {
                    let closed_by_travel = match gui.get_variable("WorldMap.m_bClosedByTravel") {
                        ExternalValue::Bool(true) => 1.0,
                        _ => 0.0,
                    };
                    gui.invoke(
                        "ExternalCommands",
                        "SendMessageArgs",
                        &[
                            ExternalValue::String("WorldMap.WorldMapClosed".to_owned()),
                            ExternalValue::Number(closed_by_travel),
                        ],
                    );
                }
            }
            StopCall::Finished => pointer::finish_scene_from_game(&mut self.outro_played, &mut self.finished),
        });
    }
}

pub(super) use playback::{Scene, advance_outro, outro_waiting_to_be_stopped, sync_buttons};

mod playback {
    use super::*;
    use crate::ui::gui::{Shared, SharedTree};
    use paragon_core::gui::full_screen::Screen;
    use paragon_core::gui::pointer::{ButtonCall, HideCall};
    use paragon_core::gui::screens::{hidden_not_closed, is_hud_movie};

    #[derive(Debug, PartialEq, Eq)]
    pub(in crate::ui::gui) enum Scene {
        Open,
        Hidden,
        Removed,
    }

    impl Movie {
        fn hide_once(&mut self) {
            let Some(gui) = self.gui.as_mut() else { return };
            if self.hid {
                return;
            }
            self.last_hit = None;
            for call in pointer::hide_movie(true) {
                match call {
                    HideCall::Move(to) => gui.mouse_move(f64::from(to.0), f64::from(to.1)),
                    HideCall::Step(seconds) => {
                        if seconds == 0.0 {
                            gui.advance_zero();
                        } else {
                            gui.tick(crate::ui::gui::drive_movies::movie_ms(seconds));
                        }
                        gui.process_observer_batches();
                    }
                    HideCall::Inactive => self.hid = true,
                }
            }
        }

        #[expect(clippy::too_many_arguments, reason = "matches drive_movies frame state")]
        pub(in crate::ui::gui) fn scene(
            &mut self,
            closed: &[Screen],
            tree: &SharedTree,
            shared: &Shared,
            i: usize,
            at: (i32, i32),
            hud_was_closed: bool,
            loading_task: bool,
            delta: f32,
            mod_visible: Option<bool>,
            mod_hide_hud: bool,
        ) -> Scene {
            let movie = self;
            // Standalone mod movies control their own visibility via `ModScaleform::set_movie_visible`.
            if let Some(open) = mod_visible {
                if !open {
                    if movie.gui.is_some() {
                        movie.hide_once();
                        shared.0.frames.lock().unwrap()[i] = None;
                    }
                    return Scene::Hidden;
                }
                movie.hid = false;
                return Scene::Open;
            }
            // A scene closed is told so first, as `GUISystem::CloseScreen` tells it (`StopMovie` 0x00511940 →
            // 0x00518CD0, `_root.FinishSceneFromGame`): the movie's `SceneManager.EndMovie` runs its scene's
            // `FinishScene_<label>`, where it pops its input contexts, then its class's `FinishScene` (a level-up sends
            // its end there, the world map `WorldMapClosed`). A scene shown again since (the skills' movie as the
            // spells' scene comes up over it, a screen shown alone again) finds its record finished and starts it again
            // (`GuiMovie::Rewind` 0x00518E00: a record not shown has `StartSceneFromGame` called); one that stays
            // closed is dropped below.
            let is_outro_scene = pointer::scene_b(&movie.name) & pointer::SCENE_B_OUTRO != 0;
            if closed.iter().any(|screen| screen.movie() == movie.name) {
                if is_outro_scene {
                    let reopened = tree.lock().screen_open(&movie.name);
                    if let Some(gui) = movie.gui.as_mut() {
                        if reopened {
                            if movie.outro_played {
                                gui.invoke("_root", "Rewind", &[]);
                                movie.outro_played = false;
                            }
                        } else if movie.started && !movie.finished && !movie.outro_played {
                            play_outro_now(gui, &movie.name, &mut movie.outro_played);
                        }
                    }
                } else if pointer::scene_flags(&movie.name) & paragon_core::gui::scenes::FLAG_RESTART != 0 {
                    // `FLAG_RESTART` (0x04, e.g. `abilities` shared by `Skills` and `SpellsTalents`): destroy and
                    // recreate the movie anew on close so switching directly between `Skills` and `SpellsTalents`
                    // re-initialises the scene for the new `GUI.AbilityScene`.
                    movie.close_and_remove(at, tree, shared, i);
                } else {
                    if movie.started && !movie.finished {
                        movie.stop(at);
                    }
                    if tree.lock().screen_open(&movie.name) {
                        movie.reset_session_state(false);
                    }
                }
            }
            // Which movies are drawn is `IGraphicsInternal::DisplayMovies` (0x00528640): nothing while the screenshot's
            // hide-the-interface flag (+0x154, set only by `RequestScreenshot` 0x00527F90) or `s_suppressMovies`
            // (0x00C31646, never written) is set, and a movie only with its view's slot 0x24 true and slot 0xBC(1) true
            // or the entry's flag set. Covered here: each movie's shown-or-hidden state (`open` and `hid` below, the
            // engine's HideMovie/CloseScreen) and the HUD hide key (`interface_hidden`). No counterpart: the
            // screenshot's hide flag (Paragon's screenshot keeps the interface, render/screenshot.rs), and the
            // reference set and slots 0x24/0xBC, which are Scaleform view state that a Ruffle player has no separate
            // copy of. A scene the engine hides is frozen, not closed (`GUISystem::HideScreen` 0x00523CB0, `HideMovie`
            // 0x00511990): the pointer moved off it to (-999, -999) so every rollover lets go (0x00518860, 0x005188FD),
            // one zero-time frame for the roll-outs to land, then it is neither drawn nor stepped, its contexts staying
            // pushed, and not started again when shown. A screen the engine closes is gone (`CloseScreen` 0x00523FF0):
            // its movie told `_root.FinishSceneFromGame` if nothing has told it yet, then its player dropped, and made
            // again when it is opened.
            let open = tree.lock().screen_open(&movie.name);
            if open
                && is_outro_scene
                && movie.outro_played
                && !matches!(movie.name.as_str(), "load_town" | "savescreen")
            {
                // `GuiMovie::Rewind` (0x00518E00): re-showing an outro-playing scene rewinds it.
                if let Some(gui) = movie.gui.as_mut() {
                    gui.invoke("_root", "Rewind", &[]);
                }
                movie.outro_played = false;
            }
            // `outro_active` only keeps `FullScreenStack`-managed outro scenes (e.g. `load_fade`) alive after
            // their stack entry closes; `load_town` and `savescreen` remain `open` for the full duration of their
            // outro and close synchronously once `loading_closed` / `saving_closed` or timeout brings them down.
            let outro_active = !open
                && is_outro_scene
                && movie.outro_played
                && movie.gui.is_some()
                && !matches!(movie.name.as_str(), "load_town" | "savescreen");
            let forced_hud_hidden = mod_hide_hud && (is_hud_movie(&movie.name) || HUD.contains(&movie.name.as_str()));
            // `CloseHud` closed the HUD's seven: their movies are dropped, made again when the HUD is shown.
            let hud_closed = is_hud_movie(&movie.name) && hud_was_closed;
            if (forced_hud_hidden || (!open && !outro_active && !hud_closed && hidden_not_closed(&movie.name)))
                && movie.gui.is_some()
            {
                movie.hide_once();
                // A hidden movie is still given its tokens (`DeliverTokens` 0x00519B00 has no test of the record's
                // active byte, and the observers' tick is the whole game's): its callbacks run while it is frozen.
                if pointer::runs_in_load(loading_task, pointer::scene_flags(&movie.name))
                    && let Some(gui) = movie.gui.as_mut()
                    && let Some(pump_dt) =
                        crate::ui::gui::drive_movies::take_token_pump_dt(&mut movie.token_accum, delta, false)
                {
                    gui.pump_tokens(pump_dt, || tree.lock(), |t, path| t.walk(path));
                }
                if movie.name == "floatylayer" {
                    tree.lock().floaty_hidden();
                }
                shared.0.frames.lock().unwrap()[i] = None;
                return Scene::Hidden;
            }
            movie.hid = false;
            if !open && !outro_active {
                if movie.gui.is_some() || movie.started {
                    // `CloseScreen` 0x00523FF0: the movie stopped, then removed. The movie here is a scene's, made by
                    // the manager, so both are there; every definition is kept, as a cached scene's is (`CONVERTED`).
                    movie.close_and_remove(at, tree, shared, i);
                    return Scene::Removed;
                }
                if movie.name == "floatylayer" {
                    tree.lock().floaty_hidden();
                }
                return Scene::Hidden;
            }
            Scene::Open
        }

        /// Stashes the active player into [`Self::dormant`] and wakes any matching warm dormant variant for
        /// `(desired_stem, desired_platform, overlay_generation)`.
        ///
        /// Returns `Some(had_gamepad_listener)` when a matching dormant player was swapped in instantaneously, or
        /// `None` on a cache miss (leaving `self.gui = None` so the caller constructs the new variant once while
        /// preserving the outgoing player in `self.dormant` for instant swap-back).
        #[expect(
            clippy::too_many_arguments,
            reason = "swaps movie player state and clears shared frame slot"
        )]
        pub(in crate::ui::gui) fn swap_dormant_variant(
            &mut self,
            desired_stem: &str,
            desired_platform: &'static str,
            platform_sensitive: bool,
            overlay_generation: u64,
            font_scale: u16,
            had_gamepad_listener: bool,
            shared: &Shared,
            i: usize,
        ) -> Option<bool> {
            self.hide_once();
            let outgoing_gui = self.gui.take()?;
            let outgoing = Box::new(DormantVariant {
                gui: outgoing_gui,
                size: self.size,
                scale: self.scale,
                own: self.own,
                elapsed: self.elapsed,
                time_scale: self.time_scale.clone(),
                started: self.started,
                picture_bound: self.picture_bound,
                portraits_bound: std::mem::take(&mut self.portraits_bound),
                loaded_stem: std::mem::take(&mut self.loaded_stem),
                loaded_platform: self.loaded_platform,
                overlay_generation: self.loaded_overlay_generation,
                font_scale: self.loaded_font_scale,
                had_gamepad_listener,
            });
            shared.0.frames.lock().unwrap()[i] = None;
            let matches_dormant = self.dormant.as_ref().is_some_and(|d| {
                d.overlay_generation == overlay_generation
                    && d.font_scale == font_scale
                    && d.loaded_stem == desired_stem
                    && (!platform_sensitive || d.loaded_platform == desired_platform)
            });
            let previous = self.dormant.replace(outgoing);
            if matches_dormant && let Some(incoming) = previous {
                self.gui = Some(incoming.gui);
                self.size = incoming.size;
                self.scale = incoming.scale;
                self.own = incoming.own;
                self.elapsed = incoming.elapsed;
                self.time_scale = incoming.time_scale;
                self.started = incoming.started;
                self.picture_bound = incoming.picture_bound;
                self.portraits_bound = incoming.portraits_bound;
                self.loaded_stem = incoming.loaded_stem;
                self.loaded_platform = incoming.loaded_platform;
                self.loaded_overlay_generation = incoming.overlay_generation;
                self.loaded_font_scale = incoming.font_scale;
                self.double = [false; 3];
                self.held = [false; 3];
                self.outro_played = false;
                self.finished = false;
                self.hid = false;
                self.drawn = false;
                self.last_hit = None;
                self.token_accum = crate::ui::gui::drive_movies::TOKEN_PUMP_INTERVAL_SECS;
                Some(incoming.had_gamepad_listener)
            } else {
                self.reset_session_state(true);
                None
            }
        }

        /// Runs `pointer::close_screen`'s stop and remove calls on this movie, resets per-session state, and clears
        /// its exported frame slot.
        pub(in crate::ui::gui) fn close_and_remove(
            &mut self,
            at: (i32, i32),
            tree: &SharedTree,
            shared: &Shared,
            i: usize,
        ) {
            for call in pointer::close_screen(true, true, || true) {
                match call {
                    // A movie the closing above has told is not told again.
                    pointer::CloseCall::Stop => {
                        if self.started && !self.finished {
                            self.stop(at);
                        }
                    }
                    pointer::CloseCall::Remove { .. } => {
                        self.gui = None;
                    }
                }
            }
            self.dormant = None;
            self.reset_session_state(true);
            if self.name == "floatylayer" {
                tree.lock().floaty_removed();
            }
            shared.0.frames.lock().unwrap()[i] = None;
        }

        /// Resets per-session movie flags on both full close (`removed = true`) and same-frame close+reopen
        /// (`removed = false`, where the player stays alive and rewinds to `StartSceneFromGame`).
        pub(super) fn reset_session_state(&mut self, removed: bool) {
            self.finished = false;
            self.started = false;
            self.elapsed = 0.0;
            // The new session has been sent no press: it holds no button.
            self.double = [false; 3];
            self.held = [false; 3];
            self.outro_played = false;
            self.last_hit = None;
            self.token_accum = 0.0;
            *self.time_scale.lock().unwrap() = paragon_core::gui::system::GUI_MOVIE_TIME_SCALE;
            if removed {
                self.picture_bound = false;
                self.portraits_bound.clear();
                self.drawn = false;
                self.loaded_stem.clear();
                self.loaded_platform = "";
                self.loaded_overlay_generation = 0;
                self.loaded_font_scale = paragon_plugin::gui::UiFontScale::DEFAULT;
            }
        }

        pub(in crate::ui::gui) fn draw(&mut self, shared: &Shared, i: usize, resized: bool, paperdoll_refresh: bool) {
            let movie = self;
            let Some(gui) = movie.gui.as_mut() else { return };
            // The movie's picture is kept while it is unchanged: Ruffle walks and draws the whole stage at each call,
            // and nine movies of the HUD did that every frame (5 ms of a 13 ms update). A movie with a picture of the
            // engine's own (the paperdoll's figure, drawn by the world) changes without the movie knowing, so it
            // refreshes on the movie's 30 Hz cadence (and immediately on input, resize, or first draw) rather than
            // every 60–240 Hz host frame.
            //
            // Over the frame (the vanilla path's layers, paragon-gui layers.rs) a movie that blends with nothing under
            // it keeps its picture in a texture of its own, laid over the scene each frame, and is drawn again only
            // when it changes. One whose blend modes act on the scene (the death screen's) is replayed over it, so
            // drawn each frame: a command buffer can be submitted once, and a movie not drawn would be missing from
            // that frame (the conversation's bars and text alternated with the bare scene, #400).
            let outside = PAPERDOLL_ART.iter().any(|(m, _)| *m == movie.name);
            let over = shared.0.layers.is_on();
            let stage_changed = !movie.drawn
                || resized
                || (outside && paperdoll_refresh)
                || movie.drawn_over != over
                || gui.needs_render();
            if stage_changed || (over && gui.replays()) {
                let _span = bevy::log::info_span!("gui render", name = movie.name.as_str()).entered();
                if outside {
                    gui.mark_bitmaps_changed();
                }
                gui.render();
                movie.drawn = true;
                movie.drawn_over = over;
                if stage_changed {
                    movie.last_hit = None;
                }
            }
            if over {
                gui.show_kept();
            }
            // Drawn over the frame, the movie has no picture of its own.
            let mut frames = shared.0.frames.lock().unwrap();
            let frame = &mut frames[i];
            if over {
                *frame = None;
            } else if let Some(image) = &movie.image
                && (resized || frame.as_ref().is_none_or(|(_, id)| *id != image.id()))
            {
                *frame = gui.texture().map(|texture| (texture, image.id()));
            }
        }
    }

    fn waiting_to_be_stopped_name(gui: &mut Gui, outro_played: bool) -> Option<String> {
        if !outro_played {
            return None;
        }
        match gui.get_variable("_root.WaitingToBeStopped") {
            ExternalValue::String(s) if !s.is_empty() => Some(s),
            _ => None,
        }
    }

    /// Whether a movie that is playing its Outro has reached its final frame and set `_root.WaitingToBeStopped`.
    ///
    /// DAO's outro timelines (`load_town.gfx` frame 249, `savescreen.gfx` frame 31, `load_fade.gfx`) set
    /// `_root.WaitingToBeStopped` on their final frame without a `stop()` action, so advancing even one more Flash
    /// frame wraps back to Frame 1 (which on `load_town.gfx` is an opaque solid-black cover above the HUD).
    pub(in crate::ui::gui) fn outro_waiting_to_be_stopped(gui: &mut Gui, outro_played: bool) -> bool {
        waiting_to_be_stopped_name(gui, outro_played).is_some()
    }

    /// Outro scenes (`SCENE_B_OUTRO`: `load_town`, `savescreen`, `load_fade`) play `_root.PlayScene("Outro")`,
    /// rewind via `_root.Rewind` if reopened mid-outro (`GuiMovie::Rewind` 0x00518E00), and close when
    /// `_root.WaitingToBeStopped` is non-empty while not gated by a loading task (`GuiMovie::Step` 0x0051ADA0),
    /// clearing `_root.WaitingToBeStopped`. Returns `true` once the outro has finished so the caller stops drawing
    /// it before the timeline can wrap.
    pub(in crate::ui::gui) fn advance_outro(
        gui: &mut Gui,
        name: &str,
        played: &mut bool,
        tree: &SharedTree,
        loading_task: bool,
    ) -> bool {
        if pointer::scene_b(name) & pointer::SCENE_B_OUTRO == 0 {
            return false;
        }
        let outro = match name {
            "load_town" => Some(tree.lock().loading_outro),
            "savescreen" => Some(tree.lock().saving_outro),
            _ => None,
        };
        if let Some(outro) = outro {
            if outro && !*played {
                play_outro_now(gui, name, played);
                return false;
            }
            if !outro && *played {
                gui.invoke("_root", "Rewind", &[]);
                *played = false;
                return false;
            }
        }
        if loading_task {
            return false;
        }
        let Some(screen) = waiting_to_be_stopped_name(gui, *played) else {
            return false;
        };
        gui.set_variable_typed(
            "_root.WaitingToBeStopped",
            ExternalValue::Undefined,
            paragon_gui::sticky::SetType::Pending,
        );
        *played = false;
        let mut tree = tree.lock();
        match name {
            "load_town" => tree.loading_closed = true,
            "savescreen" => tree.saving_closed = true,
            _ => {
                if let Some(s) = Screen::named(&screen) {
                    tree.full_screens.close(s);
                }
            }
        }
        true
    }

    pub(in crate::ui::gui) fn sync_buttons(
        gui: &mut Gui,
        held: &mut [bool; 3],
        double: &mut [bool; 3],
        down: [bool; 3],
        (x, y): (f64, f64),
    ) {
        let mask = pointer::held_mask(*held, *double);
        for call in pointer::sync_buttons(mask, down) {
            match call {
                ButtonCall::Down(id) => button_down(gui, held, double, id, false, x, y),
                ButtonCall::Up(id) => button_up(gui, held, double, id, x, y),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::ui::gui::hook::gui_fs_command_set_cursor;

    use super::*;

    /// ScaleformManager::CreateMovieView (0x00514940) checks the manager before reuse or creation.
    #[test]
    fn movie_view_depends_on_manager_cache_and_load_success() {
        for (made, failed, running, expected) in [
            (false, false, false, MovieView::NoManager),
            (false, false, true, MovieView::Made),
            (true, false, true, MovieView::Kept),
            (false, true, true, MovieView::NoView),
        ] {
            assert_eq!(create_movie_view(made, failed, running), expected);
        }
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940 gets the definition through `GetMovieDef` 0x005146E0, whose map
    /// (+0x10) keeps it by name: a movie is loaded once however many views are made of it.
    #[test]
    fn create_movie_view_0x00514940_loads_a_movie_once() {
        let cache = MovieCache::default();
        let made = std::cell::Cell::new(0);
        let make = || {
            made.set(made.get() + 1);
            Ok(Arc::from([1u8, 2, 3]))
        };
        let first = cache.kept_movie("create_movie_view_once.gfx", make).unwrap();
        let second = cache
            .kept_movie("create_movie_view_once.gfx", || {
                made.set(made.get() + 1);
                Ok(Arc::from([4u8]))
            })
            .unwrap();
        assert_eq!(made.get(), 1);
        assert!(Arc::ptr_eq(&first, &second), "the definition kept is the one given");
        cache.kept_movie("create_movie_view_other.gfx", make).unwrap();
        assert_eq!(made.get(), 2, "another movie is loaded of its own");
    }

    /// `ScaleformManager::CreateMovieView` 0x00514940: a definition that cannot be got makes no view (0x00514A2A), and
    /// `GetMovieDef` 0x005146E0 keeps the none it was given (the insert at 0x005148D0 follows `CreateMovie` 0x0051488C
    /// with no test of its result), so asking again makes none either and does not load the movie again.
    #[test]
    fn create_movie_view_0x00514940_makes_no_view_of_a_movie_that_failed() {
        let cache = MovieCache::default();
        let made = std::cell::Cell::new(0);
        let fail = || {
            made.set(made.get() + 1);
            Err::<Arc<[u8]>, _>("no movie".to_owned())
        };
        assert!(cache.kept_movie("create_movie_view_failed.gfx", fail).is_err());
        assert!(cache.kept_movie("create_movie_view_failed.gfx", fail).is_err());
        assert_eq!(made.get(), 1);
    }

    /// 0x0051A040 makes a new movie's cursor (+0xE4) "standard" (0x0051A15C): a movie made again does not keep what the
    /// one before it asked for, and no other movie's cursor is touched.
    #[test]
    fn gui_movie_0x0051a040_starts_the_movies_cursor_standard() {
        let mut tree = Tree::default();
        gui_movie(&mut tree, "quickbar", (800, 600));
        assert_eq!(tree.cursors["quickbar"], "standard");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        gui_fs_command_set_cursor(&mut tree, "inventory", "ibeam");
        gui_movie(&mut tree, "quickbar", (800, 600));
        assert_eq!(tree.cursors["quickbar"], "standard");
        assert_eq!(tree.cursors["inventory"], "ibeam");
    }

    /// GuiMovie (0x0051A040) publishes the filename, width and height to ActionScript in this order.
    #[test]
    fn movie_initialization_publishes_its_name_and_original_dimensions() {
        let mut tree = Tree::default();
        for (movie, size) in [
            ("x", (1, 2)),
            ("inventory", (800, 600)),
            ("load_town", (800, 600)),
            ("inventory", (1024, 768)),
            ("inventory", (300, 900)),
        ] {
            let [(filename, name), (width, w), (height, h)] = gui_movie(&mut tree, movie, size);
            assert_eq!(filename, "_root.Filename");
            assert_eq!(width, "_root.OriginalStageWidth");
            assert_eq!(height, "_root.OriginalStageHeight");
            assert!(matches!(name, InitValue::Str(s) if s == movie));
            assert!(matches!(w, InitValue::Int(v) if v == size.0 as i32));
            assert!(matches!(h, InitValue::Int(v) if v == size.1 as i32));
        }
    }

    /// A movie's `SetCursor` fscommand (0x0051C420) replaces the cursor 0x0051A040 gave it, and an empty argument stays
    /// empty instead of going back to "standard".
    #[test]
    fn gui_movie_0x0051a040_cursor_gives_way_to_set_cursor() {
        let mut tree = Tree::default();
        gui_movie(&mut tree, "quickbar", (800, 600));
        gui_fs_command_set_cursor(&mut tree, "quickbar", "Hand");
        assert_eq!(tree.cursors["quickbar"], "Hand");
        gui_fs_command_set_cursor(&mut tree, "quickbar", "");
        assert_eq!(tree.cursors["quickbar"], "");
        assert_eq!(tree.cursors.len(), 1);
    }

    /// The player sets visibility on scene startup. Conversion preserves the movie's two
    /// distinct backgrounds, including the fixed-size fade placed on the RaceGender page.
    #[test]
    fn chargen_keeps_both_backgrounds_in_the_movie() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let cache = MovieCache::default();
        let swf = cache.converted(&install, "chargen.gfx").expect("chargen.gfx converted");
        assert!(
            paragon_gui::patch::frame_placements(&swf, "RaceGender")
                .iter()
                .any(|clip| clip.name == "Black_mc")
        );
        assert!(paragon_gui::patch::find_instance(&swf, "blackbackground_mc").is_some());
    }

    /// Every screen that shipped BioWare's online "Logged Out" login bar (`startmenu2`, `mainmenu`, `optionsmenu`,
    /// `chargen`, `prccontentmanager`, `guicommunityfeatures`) has it stripped at conversion time.
    #[test]
    fn converted_movies_strip_dead_login_widgets() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let cache = MovieCache::default();
        for file in [
            "startmenu2.gfx",
            "mainmenu.gfx",
            "optionsmenu.gfx",
            "chargen.gfx",
            "prccontentmanager.gfx",
            "guicommunityfeatures.gfx",
        ] {
            let swf = cache
                .converted(&install, file)
                .unwrap_or_else(|e| panic!("{file}: {e}"));
            for instance in ["LoginWidgetContainer_mc", "LoginWidget_mc"] {
                assert!(
                    paragon_gui::patch::remove_timeline_instance(&swf, instance).is_none(),
                    "{instance} must be stripped from converted {file}"
                );
            }
        }
    }

    /// When console `.gfx` movies (`battlemenu`, `radialquickbar`, `gp_*`) are present in the install/override
    /// folder, every movie converts cleanly to SWF and resolves its `atl_gp*` atlas textures.
    #[test]
    fn console_movies_convert_when_installed() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        if !install.has("battlemenu.gfx") || !install.has("radialquickbar.gfx") {
            return;
        }
        let cache = MovieCache::default();
        let mut atlases = cache.fresh_atlases(&install);
        for file in [
            "battlemenu.gfx",
            "radialquickbar.gfx",
            "gp_abilities.gfx",
            "gp_bookback.gfx",
            "gp_chanters.gfx",
            "gp_characterrecord.gfx",
            "gp_chargen.gfx",
            "gp_container.gfx",
            "gp_conversation.gfx",
            "gp_crafting.gfx",
            "gp_deathscreen.gfx",
            "gp_fademap.gfx",
            "gp_floatylayer.gfx",
            "gp_guicommunityfeatures.gfx",
            "gp_inventory.gfx",
            "gp_itemupgrade.gfx",
            "gp_journal.gfx",
            "gp_levelup.gfx",
            "gp_mainmenu.gfx",
            "gp_map.gfx",
            "gp_optionsmenu.gfx",
            "gp_partypicker.gfx",
            "gp_popuplayer.gfx",
            "gp_prccontentmanager.gfx",
            "gp_saveload.gfx",
            "gp_store.gfx",
            "gp_tactics.gfx",
            "gp_worldmap.gfx",
        ] {
            if !install.has(file) {
                continue;
            }
            let swf = cache
                .converted(&install, file)
                .unwrap_or_else(|e| panic!("{file}: {e}"));
            assert!(swf.len() > 16, "{file}: empty converted SWF");

            let raw = install.read(file).unwrap_or_else(|e| panic!("{file}: {e}"));
            let (_, report) = gfx::to_swf(&raw, &mut |name| atlases.image(name))
                .unwrap_or_else(|e| panic!("{file}: to_swf failed: {e}"));
            assert!(
                report.missing.is_empty(),
                "{file}: missing external textures: {:?}",
                report.missing
            );
        }
    }

    fn test_movie(name: &str, started: bool) -> Movie {
        let mut world = World::new();
        let mut movie = Movie::spawn(
            &mut world.commands(),
            0,
            name.to_owned(),
            None,
            (1280, 720),
            ImageNode::default(),
        );
        movie.started = started;
        movie.own = (1024, 768);
        movie.elapsed = 1.0;
        movie
    }

    #[test]
    fn a_live_player_hides_once_per_close_and_reopens_without_restarting() {
        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        shared.0.frames.lock().unwrap().push(None);
        let tree = crate::ui::gui::SharedTree::default();
        let image = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&image, 32, 32);
        let mut movie = test_movie("floatylayer", true);
        movie.gui = Some(
            Gui::on_device(
                device,
                &swf,
                &movie.name,
                (32, 32),
                Box::new(|_| None),
                None,
                &[],
                (shared.0.layers.clone(), 0),
            )
            .unwrap(),
        );
        let scene = |movie: &mut Movie, visible| {
            movie.scene(&[], &tree, &shared, 0, (0, 0), false, false, 0.016, visible, false)
        };
        tree.lock().hud = paragon_core::gui::tree::Hud::Panel;
        tree.lock().front_end = 2;
        for hidden in [None, Some(false)] {
            movie.held = [true; 3];
            movie.double = [true; 3];
            movie.last_hit = Some(((2, 3), true));
            assert_eq!(scene(&mut movie, hidden), Scene::Hidden);
            assert!(movie.hid && movie.gui.is_some());
            assert_eq!((movie.held, movie.double, movie.last_hit), ([true; 3], [true; 3], None));
            assert_eq!(scene(&mut movie, hidden), Scene::Hidden);
            assert!(movie.held[0]);
            assert_eq!(scene(&mut movie, Some(true)), Scene::Open);
            assert!(movie.started && !movie.hid && movie.gui.is_some());
        }
    }

    /// Root Cause 1: when `CloseHud` removes `floatylayer`, `Tree` must clear `floaty_ready`,
    /// `floaty_stage`, and pending `floaty` batches, and bump `floaty_generation` so `ui::floaty`
    /// resets its `Local<Layer>` and recreates active floaties for the next movie instance.
    #[test]
    fn floatylayer_removed_resets_tree_floaty_state_and_bumps_generation() {
        let shared = crate::ui::gui::Shared::default();
        shared.0.frames.lock().unwrap().resize(2, None);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 2;
            t.hud = paragon_core::gui::tree::Hud::Down;
            t.floaty_ready = true;
            t.floaty_stage = Some((1280.0, 720.0));
            t.floaty_mut(paragon_core::gui::controller::UiMode::Pc)
                .status
                .push(("pending".to_owned(), 0xFFFFFF));
        }

        // Closing another HUD movie does not touch floaty state.
        let mut quickbar = test_movie("quickbar", true);
        let res = quickbar.scene(&[], &tree, &shared, 0, (0, 0), true, false, 0.016, None, false);
        assert_eq!(res, Scene::Removed);
        {
            let mut t = tree.lock();
            assert!(t.floaty_ready);
            assert_eq!(t.floaty_stage, Some((1280.0, 720.0)));
            assert!(!t.floaty_mut(paragon_core::gui::controller::UiMode::Pc).is_empty());
            assert_eq!(t.floaty_generation, 0);
        }

        // Closing `floatylayer` resets floaty state and increments generation.
        let mut floaty = test_movie("floatylayer", true);
        let res = floaty.scene(&[], &tree, &shared, 1, (0, 0), true, false, 0.016, None, false);
        assert_eq!(res, Scene::Removed);
        {
            let mut t = tree.lock();
            assert!(!t.floaty_ready);
            assert_eq!(t.floaty_stage, None);
            assert!(t.floaty_mut(paragon_core::gui::controller::UiMode::Pc).is_empty());
            assert_eq!(t.floaty_generation, 1);
        }
    }

    /// Root Cause 1: when `floatylayer` is hidden (e.g. Inventory/Journal panel or `interface_hidden`),
    /// `floaty_ready` is cleared so `ui::floaty` pauses `layer.pass()`, while preserving `floaty_stage`,
    /// any pending batch, and `floaty_generation` since the movie instance is kept alive.
    #[test]
    fn floatylayer_hidden_clears_floaty_ready_without_bumping_generation() {
        let shared = crate::ui::gui::Shared::default();
        shared.0.frames.lock().unwrap().resize(1, None);
        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 2;
            t.hud = paragon_core::gui::tree::Hud::Panel;
            t.floaty_ready = true;
            t.floaty_stage = Some((1280.0, 720.0));
            t.floaty_mut(paragon_core::gui::controller::UiMode::Pc)
                .status
                .push(("kept".to_owned(), 0xFFFFFF));
        }

        let mut floaty = test_movie("floatylayer", false);
        let res = floaty.scene(&[], &tree, &shared, 0, (0, 0), false, false, 0.016, None, false);
        assert_eq!(res, Scene::Hidden);
        {
            let mut t = tree.lock();
            assert!(!t.floaty_ready);
            assert_eq!(t.floaty_stage, Some((1280.0, 720.0)));
            assert_eq!(t.floaty_mut(paragon_core::gui::controller::UiMode::Pc).status.len(), 1);
            assert_eq!(t.floaty_generation, 0);
        }
    }

    #[test]
    fn spawn_nodes_shares_single_placeholder_and_sync_mod_movies_updates_metadata() {
        use paragon_plugin::gui::{ModMovieSpec, ModScaleform, ScaleformScaleMode};

        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<crate::ui::gui::Shared>()
            .init_resource::<ModScaleform>()
            .init_non_send::<Movies>()
            .insert_resource(MovieNames(vec![
                "quickbar".into(),
                "minimap".into(),
                "inventory".into(),
            ]))
            .add_systems(Startup, spawn_nodes)
            .add_systems(Update, sync_mod_movies);

        // Startup spawns 3 movie nodes sharing ONE 1x1 placeholder image (zero full-window textures).
        app.update();
        assert_eq!(
            app.world().resource::<Assets<Image>>().len(),
            1,
            "all movie nodes must share one 1x1 placeholder image"
        );
        let placeholder_img = app.world().resource::<Assets<Image>>().iter().next().unwrap().1;
        assert_eq!((placeholder_img.width(), placeholder_img.height()), (1, 1));
        assert!(app.world().non_send::<Movies>().list.iter().all(|m| m.image.is_none()));

        // Register a standalone mod movie and run Update -> synced once, still 1 shared placeholder image.
        let sf = app.world().resource::<ModScaleform>().clone();
        sf.register_movie(ModMovieSpec {
            name: "test_mod_hud".into(),
            swf: vec![1, 2, 3, 4],
            scale_mode: ScaleformScaleMode::NoScale,
            visible: true,
            is_hud: false,
            hide_in_screenshots: false,
        });
        app.update();
        assert_eq!(app.world().resource::<Assets<Image>>().len(), 1);
        let mod_spec = app
            .world()
            .non_send::<Movies>()
            .list
            .iter()
            .find(|m| m.name == "test_mod_hud")
            .and_then(|m| m.mod_movie.as_ref())
            .expect("mod movie synced");
        assert!(!mod_spec.is_hud);
        assert!(!mod_spec.hide_in_screenshots);

        // Re-register with identical SWF bytes but updated metadata -> metadata must update cleanly.
        sf.register_movie(ModMovieSpec {
            name: "test_mod_hud".into(),
            swf: vec![1, 2, 3, 4],
            scale_mode: ScaleformScaleMode::NoScale,
            visible: true,
            is_hud: true,
            hide_in_screenshots: true,
        });
        app.update();
        let mod_spec = app
            .world()
            .non_send::<Movies>()
            .list
            .iter()
            .find(|m| m.name == "test_mod_hud")
            .and_then(|m| m.mod_movie.as_ref())
            .expect("mod movie updated");
        assert!(mod_spec.is_hud);
        assert!(mod_spec.hide_in_screenshots);
    }

    #[test]
    fn movie_cache_invalidates_fonts_and_converted_entries_on_overlay_reload() {
        let root = std::env::temp_dir().join(format!("paragon_movie_cache_reload_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let overrides = root.join("mod_override");
        std::fs::create_dir_all(&overrides).unwrap();
        std::fs::write(overrides.join("nogard_text.ttf"), b"FONT_TEXT_V1").unwrap();
        std::fs::write(overrides.join("nogard.ttf"), b"FONT_TITLE_V1").unwrap();

        let index = Arc::new(paragon_assets::Index::build(&root, None, None).unwrap());
        assert_eq!(index.add_override_folder("test_mod", &overrides), 2);

        let cache = MovieCache::default();
        let (t1, h1) = cache.fonts(&index).expect("fonts loaded v1");
        assert_eq!(&*t1, b"FONT_TEXT_V1");
        assert_eq!(&*h1, b"FONT_TITLE_V1");

        // Second lookup returns identical Arc allocations without re-reading disk.
        let (t1_again, h1_again) = cache.fonts(&index).expect("fonts cached v1");
        assert!(Arc::ptr_eq(&t1, &t1_again));
        assert!(Arc::ptr_eq(&h1, &h1_again));

        // Update override files and reload -> overlay_generation bumps, invalidating MovieCache.
        std::fs::write(overrides.join("nogard_text.ttf"), b"FONT_TEXT_V2").unwrap();
        std::fs::write(overrides.join("nogard.ttf"), b"FONT_TITLE_V2").unwrap();
        index.reload_override_folders();

        let (t2, h2) = cache.fonts(&index).expect("fonts loaded v2");
        assert_eq!(&*t2, b"FONT_TEXT_V2");
        assert_eq!(&*h2, b"FONT_TITLE_V2");
        assert!(!Arc::ptr_eq(&t1, &t2));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn movie_cache_serves_localized_font_library_for_gfxfontlib_with_exports() {
        // Minimal valid GFX v8 carrying two empty-glyph DefineFont3 tags ("Nogard" id=1, "Dragon Text" id=3).
        fn push_tag(out: &mut Vec<u8>, code: u16, payload: &[u8]) {
            if payload.len() < 63 {
                out.extend_from_slice(&((code << 6) | payload.len() as u16).to_le_bytes());
            } else {
                out.extend_from_slice(&((code << 6) | 63).to_le_bytes());
                out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            }
            out.extend_from_slice(payload);
        }
        fn define_font3_empty(id: u16, name: &str) -> Vec<u8> {
            let mut p = Vec::new();
            p.extend_from_slice(&id.to_le_bytes());
            p.push(0x04); // HAS_WIDE_CODES, no layout, 0 glyphs
            p.push(1); // Latin
            p.push(name.len() as u8);
            p.extend_from_slice(name.as_bytes());
            p.extend_from_slice(&0u16.to_le_bytes()); // num_glyphs = 0
            p
        }

        let mut body = vec![0u8, 0, 30, 1, 0]; // empty RECT, 30 fps, 1 frame
        push_tag(&mut body, 75, &define_font3_empty(1, "Nogard\0"));
        push_tag(&mut body, 75, &define_font3_empty(3, "Dragon Text\0"));
        push_tag(&mut body, 1, &[]); // ShowFrame
        push_tag(&mut body, 0, &[]); // End
        let mut fonts_gfx = Vec::with_capacity(body.len() + 8);
        fonts_gfx.extend_from_slice(b"GFX\x08");
        fonts_gfx.extend_from_slice(&((body.len() + 8) as u32).to_le_bytes());
        fonts_gfx.extend_from_slice(&body);

        let root = std::env::temp_dir().join(format!("paragon_movie_cache_fontlib_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let overrides = root.join("mod_override");
        std::fs::create_dir_all(&overrides).unwrap();
        std::fs::write(overrides.join("fonts_en-us.gfx"), &fonts_gfx).unwrap();

        let index = Arc::new(paragon_assets::Index::build(&root, None, None).unwrap());
        index.add_override_folder("fonts", &overrides);

        let cache = MovieCache::default();
        let lib = cache.font_library(&index, 100).expect("localized font_library");
        let via_gfxfontlib = cache
            .converted_patched(&index, "gfxfontlib.swf", None, false, 100)
            .expect("gfxfontlib.swf resolves via localized font library");
        assert!(Arc::ptr_eq(&lib, &via_gfxfontlib));
        assert!(lib.windows(b"$TitleFont".len()).any(|w| w == b"$TitleFont"));
        assert!(lib.windows(b"$BodyFont".len()).any(|w| w == b"$BodyFont"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn movie_cache_prefers_swf_override_over_gfx() {
        let root = std::env::temp_dir().join(format!("paragon_movie_cache_swf_override_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let overrides = root.join("mod_override");
        std::fs::create_dir_all(&overrides).unwrap();
        std::fs::write(overrides.join("quickbar.gfx"), b"GFX_BASE").unwrap();
        std::fs::write(overrides.join("other.gfx"), b"GFX_ONLY").unwrap();

        let index = Arc::new(paragon_assets::Index::build(&root, None, None).unwrap());
        assert_eq!(index.add_override_folder("base", &overrides), 2);
        assert_eq!(MovieCache::resolve_movie_file(&index, "quickbar.swf"), "quickbar.gfx");
        assert_eq!(MovieCache::resolve_movie_file(&index, "other.gfx"), "other.gfx");

        std::fs::write(overrides.join("quickbar.swf"), b"SWF_OVERRIDE").unwrap();
        index.reload_override_folders();
        assert_eq!(MovieCache::resolve_movie_file(&index, "quickbar.gfx"), "quickbar.swf");
        assert_eq!(MovieCache::resolve_movie_file(&index, "quickbar.swf"), "quickbar.swf");
        assert_eq!(MovieCache::resolve_movie_file(&index, "other.swf"), "other.gfx");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn late_registered_mod_movies_keep_startup_z_order_and_update_shifted_nodes() {
        use paragon_plugin::gui::{ModMovieSpec, ModScaleform, ScaleformScaleMode};

        let mut app = App::new();
        app.init_resource::<Assets<Image>>()
            .init_resource::<crate::ui::gui::Shared>()
            .init_resource::<ModScaleform>()
            .init_non_send::<Movies>()
            .insert_resource(MovieNames(vec![
                "floatylayer".into(),
                "quickbar".into(),
                "inventory".into(),
                "popuplayer".into(),
                "tooltips".into(),
            ]))
            .add_systems(Startup, spawn_nodes)
            .add_systems(Update, sync_mod_movies);

        app.update();
        // Attach a live Gui to `popuplayer` (currently at index 3) when a GPU adapter is available so we also
        // prove over-the-frame `MovieTarget::place` shifts in lockstep with `GlobalZIndex`.
        if let Some(device) = crate::ui::gui::frame::tests::movie_device() {
            let layers = app.world().resource::<crate::ui::gui::Shared>().0.layers.clone();
            let img = paragon_assets::atlas::Image {
                width: 1,
                height: 1,
                rgba: vec![255; 4],
            };
            let swf = paragon_gui::smooth::image_as_swf(&img, 16, 16);
            let mut movies = app.world_mut().non_send_mut::<Movies>();
            let popup = movies.list.iter_mut().find(|m| m.name == "popuplayer").unwrap();
            popup.gui = Some(
                Gui::on_device(
                    device,
                    &swf,
                    "popuplayer",
                    (16, 16),
                    Box::new(|_| None),
                    None,
                    &[],
                    (layers, 3),
                )
                .unwrap(),
            );
        }
        let sf = app.world().resource::<ModScaleform>().clone();

        // Register a late HUD mod movie -> must land right after `floatylayer` and below `popuplayer`/`tooltips`.
        sf.register_movie(ModMovieSpec {
            name: "late_hud".into(),
            swf: vec![1, 2, 3],
            scale_mode: ScaleformScaleMode::NoScale,
            visible: true,
            is_hud: true,
            hide_in_screenshots: false,
        });
        // Register a late non-HUD mod movie -> must land immediately before `popuplayer` and below `tooltips`.
        sf.register_movie(ModMovieSpec {
            name: "late_modal".into(),
            swf: vec![4, 5, 6],
            scale_mode: ScaleformScaleMode::NoScale,
            visible: true,
            is_hud: false,
            hide_in_screenshots: false,
        });
        app.update();

        let names: Vec<String> = app
            .world()
            .non_send::<Movies>()
            .list
            .iter()
            .map(|m| m.name.clone())
            .collect();
        assert_eq!(
            names,
            [
                "floatylayer",
                "late_hud",
                "quickbar",
                "inventory",
                "late_modal",
                "popuplayer",
                "tooltips",
            ]
        );
        // Every UI node's GlobalZIndex must match its shifted list index in lockstep.
        let nodes: Vec<(String, Entity)> = app
            .world()
            .non_send::<Movies>()
            .list
            .iter()
            .map(|m| (m.name.clone(), m.node))
            .collect();
        for (idx, (name, entity)) in nodes.into_iter().enumerate() {
            let z = app.world().get::<GlobalZIndex>(entity).expect("GlobalZIndex").0;
            assert_eq!(z, 1000 + idx as i32, "z-index mismatch for {name}");
        }
        if let Some(gui) = app
            .world_mut()
            .non_send_mut::<Movies>()
            .list
            .iter_mut()
            .find(|m| m.name == "popuplayer")
            .and_then(|m| m.gui.as_mut())
        {
            assert_eq!(
                gui.layer_place(),
                Some(5),
                "over-the-frame MovieTarget::place must shift with popuplayer's new index"
            );
        }
        assert_eq!(
            app.world()
                .resource::<crate::ui::gui::Shared>()
                .0
                .frames
                .lock()
                .unwrap()
                .len(),
            names.len()
        );
    }

    #[test]
    fn movie_cache_caches_mod_movies_and_evicts_old_patch_generations() {
        use paragon_plugin::gui::ModScaleform;
        use std::sync::atomic::{AtomicUsize, Ordering};

        let root = std::env::temp_dir().join(format!("paragon_movie_cache_patch_gen_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let overrides = root.join("mod_override");
        std::fs::create_dir_all(&overrides).unwrap();
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let valid_swf = paragon_gui::smooth::image_as_swf(&img, 16, 16);
        std::fs::write(overrides.join("quickbar.swf"), &valid_swf).unwrap();

        let index = Arc::new(paragon_assets::Index::build(&root, None, None).unwrap());
        assert_eq!(index.add_override_folder("base", &overrides), 1);

        let sf = ModScaleform::default();
        let patch_runs = Arc::new(AtomicUsize::new(0));
        let patch_runs_mod = patch_runs.clone();
        sf.add_movie_patch_for(
            "count_mod",
            "turnorder",
            0,
            Arc::new(move |_, swf| {
                patch_runs_mod.fetch_add(1, Ordering::Relaxed);
                swf
            }),
        );

        let cache = MovieCache::default();
        let m1 = cache.converted_mod_movie(&index, "turnorder", &valid_swf, Some(&sf), false);
        let m2 = cache.converted_mod_movie(&index, "turnorder", &valid_swf, Some(&sf), false);
        assert!(Arc::ptr_eq(&m1, &m2), "reopening mod movie must hit MovieCache");
        assert_eq!(patch_runs.load(Ordering::Relaxed), 1);

        // Vanilla final_swf caches per active patch generation and evicts older generations.
        let v1 = cache
            .converted_patched(&index, "quickbar.swf", Some(&sf), false, 12)
            .expect("vanilla gen 1");
        let v1_again = cache
            .converted_patched(&index, "quickbar.swf", Some(&sf), false, 12)
            .expect("vanilla gen 1 cached");
        assert!(Arc::ptr_eq(&v1, &v1_again));
        assert_eq!(cache.0.state.lock().unwrap().final_swf.len(), 1);
        assert_eq!(cache.0.state.lock().unwrap().mod_swf.len(), 1);

        // Advancing patch_generation evicts stale final_swf and mod_swf entries instead of retaining them.
        sf.bump_patch_generation();
        let v2 = cache
            .converted_patched(&index, "quickbar.swf", Some(&sf), true, 12)
            .expect("vanilla gen 2");
        assert!(!Arc::ptr_eq(&v1, &v2));
        {
            let state = cache.0.state.lock().unwrap();
            assert_eq!(
                state.final_swf.len(),
                1,
                "stale patch generation entries must be evicted from final_swf"
            );
            assert!(
                state.mod_swf.is_empty(),
                "stale patch generation entries must be evicted from mod_swf"
            );
        }

        // Reprocessing mod movie on the new generation runs patcher once and caches it again.
        let m3 = cache.converted_mod_movie(&index, "turnorder", &valid_swf, Some(&sf), false);
        assert!(!Arc::ptr_eq(&m1, &m3));
        assert_eq!(patch_runs.load(Ordering::Relaxed), 2);

        // Updating mod movie SWF bytes in place evicts the old content hash entry for that movie.
        let alt_swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let m4 = cache.converted_mod_movie(&index, "turnorder", &alt_swf, Some(&sf), false);
        assert!(!Arc::ptr_eq(&m3, &m4));
        assert_eq!(cache.0.state.lock().unwrap().mod_swf.len(), 1);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn paperdoll_movie_skips_idle_sub_cadence_renders_and_marks_bitmaps_changed_on_refresh() {
        use paragon_gui::layers::Layer;

        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        shared.0.frames.lock().unwrap().push(None);
        shared.0.layers.set(true, false, &device.device, (32, 32), 0);

        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let mut gui = Gui::on_device(
            device.clone(),
            &swf,
            "inventory",
            (32, 32),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();
        gui.tick(0.0);
        assert!(gui.is_ready());

        let mut movie = test_movie("inventory", true);
        movie.gui = Some(gui);

        let draw_and_take_submitted = |movie: &mut Movie, refresh: bool| -> bool {
            movie.draw(&shared, 0, false, refresh);
            shared.0.layers.extract();
            let over = shared.0.layers.take().expect("extracted over-frame");
            let mut recorded_cmd = false;
            for (_, layer) in over.buffers {
                if let Layer::Kept {
                    buffer: Some(buffer), ..
                } = layer
                {
                    device.queue.submit([buffer]);
                    recorded_cmd = true;
                }
            }
            shared.0.layers.finish_frame();
            recorded_cmd
        };

        // First draw encodes the movie even when paperdoll_refresh is false.
        assert!(draw_and_take_submitted(&mut movie, false));
        // Idle sub-30Hz frame skips rendering completely and reuses the kept picture.
        assert!(!draw_and_take_submitted(&mut movie, false));
        // 30Hz paperdoll refresh marks bitmaps changed and encodes new GPU work despite identical display list.
        assert!(draw_and_take_submitted(&mut movie, true));
        // Following idle sub-30Hz frame skips rendering again.
        assert!(!draw_and_take_submitted(&mut movie, false));
    }

    /// When any `SCENE_B_OUTRO` movie (`load_town`, `savescreen`, `load_fade`) sets `_root.WaitingToBeStopped` on its
    /// final outro frame, `advance_outro` clears `outro_played` and marks the scene closed so `screen_open`
    /// immediately returns false and `close_and_remove` tears down the movie on the same frame without wrapping or
    /// rewinding to Frame 1 (e.g. the opaque solid-black cover on `load_town.gfx`).
    #[test]
    fn outro_waiting_to_be_stopped_clears_outro_played_and_closes_without_reopen() {
        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let img = paragon_assets::atlas::Image {
            width: 1,
            height: 1,
            rgba: vec![255; 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);

        for (movie_name, scene_name) in [
            ("load_town", "Loading"),
            ("savescreen", "Saving"),
            ("load_fade", "FadeToBlackLoading"),
        ] {
            let shared = crate::ui::gui::Shared::default();
            shared.0.frames.lock().unwrap().push(None);
            let mut gui = Gui::on_device(
                device.clone(),
                &swf,
                movie_name,
                (32, 32),
                Box::new(|_| None),
                None,
                &[],
                (shared.0.layers.clone(), 0),
            )
            .unwrap();
            gui.tick(0.0);
            assert!(gui.is_ready());

            let tree = crate::ui::gui::SharedTree::default();
            {
                let mut t = tree.lock();
                match movie_name {
                    "load_town" => {
                        t.loading_up = true;
                        t.loading_outro = true;
                    }
                    "savescreen" => {
                        t.saving_up = true;
                        t.saving_outro = true;
                    }
                    _ => {
                        // `FadeToBlackLoading` is already popped from `full_screens` when its outro begins.
                    }
                }
            }
            let mut movie = test_movie(movie_name, true);
            movie.gui = Some(gui);
            movie.started = true;
            movie.outro_played = true;
            assert!(
                movie
                    .gui
                    .as_mut()
                    .unwrap()
                    .set_variable("_root.WaitingToBeStopped", ExternalValue::String(scene_name.into()))
            );

            assert!(advance_outro(
                movie.gui.as_mut().unwrap(),
                &movie.name,
                &mut movie.outro_played,
                &tree,
                false,
            ));
            assert!(
                !movie.outro_played,
                "{movie_name}: outro_played must be cleared so outro_active never keeps the movie alive"
            );
            assert!(
                !tree.lock().screen_open(movie_name),
                "{movie_name}: screen_open must become false immediately once outro closes"
            );

            movie.close_and_remove((0, 0), &tree, &shared, 0);
            assert!(movie.gui.is_none());
            assert!(!movie.outro_played);
            // Even before `LoadScreen` / `Saving` clears `loading_up` / `saving_up`, the next frame stays closed.
            assert_eq!(
                movie.scene(&[], &tree, &shared, 0, (0, 0), false, false, 0.016, None, false),
                Scene::Hidden
            );
        }
    }

    #[test]
    fn switching_between_skills_and_spells_talents_recreates_abilities_movie() {
        use paragon_core::gui::full_screen::{CONSOLE_CYCLE, Screen};

        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        shared.0.frames.lock().unwrap().resize(1, None);
        let img = paragon_assets::atlas::Image {
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let gui = Gui::on_device(
            device,
            &swf,
            "abilities",
            (32, 32),
            Box::new(|_| None),
            None,
            &[],
            (shared.0.layers.clone(), 0),
        )
        .unwrap();

        let tree = crate::ui::gui::SharedTree::default();
        {
            let mut t = tree.lock();
            t.front_end = 2;
            t.full_screens.show_only_in(Screen::Skills, &CONSOLE_CYCLE);
            let _ = t.full_screens.take_closed();
            // Switch directly from Skills to SpellsTalents on the shared `abilities` movie.
            t.full_screens.show_only_in(Screen::SpellsTalents, &CONSOLE_CYCLE);
        }
        let closed = tree.lock().full_screens.take_closed();
        assert_eq!(closed, vec![Screen::Skills]);

        let mut movie = test_movie("abilities", true);
        movie.gui = Some(gui);
        movie.started = true;
        movie.loaded_stem = "gp_abilities".into();

        // `abilities` has `FLAG_RESTART`, so `scene()` must drop the old player and return `Scene::Open`
        // so `drive_movies` creates a fresh movie instance for `SpellsTalents` on the same frame.
        assert_eq!(
            movie.scene(&closed, &tree, &shared, 0, (0, 0), false, false, 0.016, None, false),
            Scene::Open
        );
        assert!(movie.gui.is_none());
        assert!(!movie.started);
    }

    #[test]
    fn swap_dormant_variant_reuses_warm_player_and_clears_on_close_or_overlay_change() {
        let Some(device) = crate::ui::gui::frame::tests::movie_device() else {
            return;
        };
        let shared = crate::ui::gui::Shared::default();
        shared.0.frames.lock().unwrap().resize(1, None);
        let img = paragon_assets::atlas::Image {
            width: 4,
            height: 4,
            rgba: vec![255; 4 * 4 * 4],
        };
        let swf = paragon_gui::smooth::image_as_swf(&img, 32, 32);
        let make_gui = |label: &str| {
            let mut g = Gui::on_device(
                device.clone(),
                &swf,
                label,
                (32, 32),
                Box::new(|_| None),
                None,
                &[],
                (shared.0.layers.clone(), 0),
            )
            .unwrap();
            g.tick(0.0);
            g
        };

        let mut movie = test_movie("popuplayer", true);
        movie.gui = Some(make_gui("popuplayer"));
        movie.started = true;
        movie.loaded_stem = "popuplayer".into();
        movie.loaded_platform = "PC";
        movie.loaded_overlay_generation = 7;

        // First switch to Console: stashes PC player into `dormant` and returns None (cache miss).
        assert_eq!(
            movie.swap_dormant_variant("gp_popuplayer", "XBOX", true, 7, 100, false, &shared, 0),
            None
        );
        assert!(movie.gui.is_none());
        assert_eq!(
            movie
                .dormant
                .as_ref()
                .map(|d| (d.loaded_stem.as_str(), d.loaded_platform)),
            Some(("popuplayer", "PC"))
        );

        // Simulate constructing the Console player once.
        movie.gui = Some(make_gui("gp_popuplayer"));
        movie.started = true;
        movie.loaded_stem = "gp_popuplayer".into();
        movie.loaded_platform = "XBOX";
        movie.loaded_overlay_generation = 7;
        movie.loaded_font_scale = 100;

        // Second switch back to PC: instant cache hit, stashes Console player with its gamepad listener flag.
        assert_eq!(
            movie.swap_dormant_variant("popuplayer", "PC", true, 7, 100, true, &shared, 0),
            Some(false)
        );
        assert!(movie.gui.is_some());
        assert!(movie.started);
        assert_eq!(
            (movie.loaded_stem.as_str(), movie.loaded_platform),
            ("popuplayer", "PC")
        );
        assert_eq!(
            movie
                .dormant
                .as_ref()
                .map(|d| (d.loaded_stem.as_str(), d.loaded_platform, d.had_gamepad_listener)),
            Some(("gp_popuplayer", "XBOX", true))
        );

        // Third switch back to Console: instant cache hit, restores `had_gamepad_listener == true`.
        assert_eq!(
            movie.swap_dormant_variant("gp_popuplayer", "XBOX", true, 7, 100, false, &shared, 0),
            Some(true)
        );
        assert_eq!(
            (movie.loaded_stem.as_str(), movie.loaded_platform),
            ("gp_popuplayer", "XBOX")
        );

        // Overlay generation mismatch (campaign switch) forces cache miss instead of waking a stale dormant player.
        assert_eq!(
            movie.swap_dormant_variant("popuplayer", "PC", true, 8, 100, true, &shared, 0),
            None
        );
        assert!(movie.gui.is_none());

        // `close_and_remove` drops the dormant player too.
        let tree = crate::ui::gui::SharedTree::default();
        movie.close_and_remove((0, 0), &tree, &shared, 0);
        assert!(movie.dormant.is_none());
    }
}
