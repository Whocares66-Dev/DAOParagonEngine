//! Scaleform localized font library (`fonts_<locale>.gfx`) wiring for Ruffle (issue #622).
//!
//! Dragon Age: Origins ships `gfxfontlib.gfx` with only 243 Latin-1 glyphs (zero Cyrillic and zero Latin-Extended),
//! while `fonts_<locale>.gfx` (`fonts_ru-ru.gfx`: 947 glyphs including Cyrillic `U+0400–U+04CE`; `fonts_en-us.gfx` /
//! `fonts_pl-pl.gfx` / `fonts_cs-cz.gfx` / `fonts_hu-hu.gfx`: 740 glyphs including Latin-Extended `U+00A1–U+01FF`)
//! holds the full vector font definitions for `"Nogard"` and `"Dragon Text"` without `ExportAssets`.
//!
//! Vanilla `DAOrigins.exe` (`ScaleformManager::Initialize`) registers `fonts_<locale>.gfx` into `GFxFontLib` and maps
//! `$TitleFont -> "Nogard"` / `$BodyFont -> "Dragon Text"` via `GFxFontMap`, which overrides both `gfxfontlib.swf`
//! imports and inline ASCII-only `DefineFont3` subsets embedded in five vanilla movies (`abilities`, `conversation`,
//! `itemupgrade`, `journal`, `tooltips`).
//!
//! Here we mirror that on Ruffle:
//! 1. [`with_font_lib_exports`] adds `ExportAssets` (`$TitleFont`, `$BodyFont`) onto a converted `fonts_<locale>.gfx`
//!    so `ImportAssets2("gfxfontlib.swf", ...)` and mod SWF inlining resolve directly to the full localized fonts.
//! 2. [`register_global_fonts`] registers each `DefineFont2`/`DefineFont3` definition once into Ruffle's
//!    `Library::global_fonts` and aliases `$TitleFont`/`$BodyFont` to the same `Font` via
//!    `register_global_font_with_descriptor`, which `get_embedded_font_by_name` checks before per-movie
//!    libraries — overriding the inline ASCII-only `DefineFont3` tags automatically without duplicating glyphs.

use std::collections::HashSet;

use ruffle_core::font::{Font, FontDescriptor, FontType};
use ruffle_core::swf::{self, EditTextFlag, ExportedAsset, ShapeRecord, SwfStr, Tag, Twips};

/// Scaleform alias imported from `gfxfontlib.swf` for headings (`Nogard`).
pub const TITLE_FONT_ALIAS: &str = "$TitleFont";
/// Scaleform alias imported from `gfxfontlib.swf` for body text (`Dragon Text`).
pub const BODY_FONT_ALIAS: &str = "$BodyFont";

/// Maps a Dragon Age embedded font name (`"Nogard"`, `"Dragon Text"`, case-insensitive) to its Scaleform
/// `GFxFontMap` alias (`"$TitleFont"` or `"$BodyFont"`).
pub fn font_alias_for(name: &str) -> Option<&'static str> {
    let trimmed = name.trim_end_matches('\0');
    if trimmed.eq_ignore_ascii_case("nogard") {
        Some(TITLE_FONT_ALIAS)
    } else if trimmed.eq_ignore_ascii_case("dragon text") {
        Some(BODY_FONT_ALIAS)
    } else {
        None
    }
}

/// Ensures a converted `fonts_<locale>.gfx` SWF exports its `"Nogard"` and `"Dragon Text"` `DefineFont2`/`DefineFont3`
/// characters under `"$TitleFont"` and `"$BodyFont"` so it can be served directly as `gfxfontlib.swf`.
///
/// Returns `None` if `swf_bytes` cannot be parsed or contains neither font.
pub fn with_font_lib_exports(swf_bytes: &[u8]) -> Option<Vec<u8>> {
    let swf_buf = swf::decompress_swf(swf_bytes).ok()?;
    let parsed = swf::parse_swf(&swf_buf).ok()?;

    let mut existing_exports: HashSet<String> = HashSet::new();
    let mut alias_ids: Vec<(u16, &'static str)> = Vec::new();
    let mut seen_aliases: HashSet<&'static str> = HashSet::new();

    for tag in &parsed.tags {
        match tag {
            Tag::ExportAssets(assets) => {
                for asset in assets {
                    existing_exports.insert(
                        asset
                            .name
                            .to_str_lossy(swf::UTF_8)
                            .trim_end_matches('\0')
                            .to_ascii_lowercase(),
                    );
                }
            }
            Tag::DefineFont2(font) => {
                let name = font.name.to_str_lossy(swf::UTF_8);
                if let Some(alias) = font_alias_for(&name)
                    && seen_aliases.insert(alias)
                {
                    alias_ids.push((font.id, alias));
                }
            }
            _ => {}
        }
    }

    if alias_ids.is_empty() {
        return None;
    }

    let missing_exports: Vec<ExportedAsset<'static>> = alias_ids
        .into_iter()
        .filter(|(_, alias)| !existing_exports.contains(&alias.to_ascii_lowercase()))
        .map(|(id, alias)| ExportedAsset {
            id,
            name: SwfStr::from_utf8_str(alias),
        })
        .collect();

    if missing_exports.is_empty() {
        return Some(swf_bytes.to_vec());
    }

    let mut new_tags = Vec::with_capacity(parsed.tags.len() + 1);
    let mut inserted = false;
    for tag in parsed.tags {
        if !inserted && matches!(tag, Tag::ShowFrame) {
            new_tags.push(Tag::ExportAssets(missing_exports.clone()));
            inserted = true;
        }
        new_tags.push(tag);
    }
    if !inserted {
        new_tags.push(Tag::ExportAssets(missing_exports));
    }

    let mut header = parsed.header.swf_header().clone();
    header.compression = swf::Compression::None;
    let mut out = Vec::with_capacity(swf_bytes.len() + 64);
    swf::write_swf(&header, &new_tags, &mut out).ok()?;
    Some(out)
}

/// Scales every embedded `DefineFont2`/`DefineFont3` vector font (`"Dragon Text"`, `"Nogard"`, and any inline
/// movie font subsets) in an uncompressed or compressed SWF by `scale` (e.g. `1.25`, `1.5`, `2.0`).
///
/// Updates glyph contours (with exact unscaled-to-scaled coordinate tracking so closed contours never drift),
/// advances, bounds, kerning adjustments, ascent, descent, and leading uniformly so every Flash text field
/// (`EditText`, HTML `<font size='...'>`, tooltips, journal, codex, inventory, dialogue) scales and wraps cleanly.
pub fn scale_fonts_in_swf(swf_bytes: &[u8], scale: f64) -> Option<Vec<u8>> {
    if !scale.is_finite() || scale <= 0.0 {
        return None;
    }
    if (scale - 1.0).abs() <= 1e-4 {
        return Some(swf_bytes.to_vec());
    }
    let swf_buf = swf::decompress_swf(swf_bytes).ok()?;
    let mut parsed = swf::parse_swf(&swf_buf).ok()?;
    let mut changed = false;

    for tag in &mut parsed.tags {
        if let Tag::DefineFont2(font) = tag {
            scale_font2_tag(font, scale);
            changed = true;
        }
    }

    if !changed {
        return Some(swf_bytes.to_vec());
    }

    let mut header = parsed.header.swf_header().clone();
    header.compression = swf::Compression::None;
    let mut out = Vec::with_capacity(swf_bytes.len() + 256);
    swf::write_swf(&header, &parsed.tags, &mut out).ok()?;
    Some(out)
}

fn scale_font2_tag(font: &mut swf::Font2, scale: f64) {
    let scale_twips = |t: Twips| -> Twips { Twips::new((f64::from(t.get()) * scale).round() as i32) };

    if let Some(layout) = &mut font.layout {
        layout.ascent = (f64::from(layout.ascent) * scale)
            .round()
            .clamp(0.0, f64::from(u16::MAX)) as u16;
        layout.descent = (f64::from(layout.descent) * scale)
            .round()
            .clamp(0.0, f64::from(u16::MAX)) as u16;
        layout.leading = (f64::from(layout.leading) * scale)
            .round()
            .clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16;
        for kerning in &mut layout.kerning {
            kerning.adjustment = scale_twips(kerning.adjustment);
        }
    }

    for glyph in &mut font.glyphs {
        glyph.advance = (f64::from(glyph.advance) * scale)
            .round()
            .clamp(0.0, f64::from(u16::MAX)) as u16;
        if let Some(bounds) = &mut glyph.bounds {
            bounds.x_min = scale_twips(bounds.x_min);
            bounds.x_max = scale_twips(bounds.x_max);
            bounds.y_min = scale_twips(bounds.y_min);
            bounds.y_max = scale_twips(bounds.y_max);
        }

        // Track exact unscaled and rounded scaled coordinates so relative edge deltas never drift on closed contours.
        let (mut orig_x, mut orig_y) = (0_i32, 0_i32);
        let (mut scaled_x, mut scaled_y) = (0_i32, 0_i32);
        for record in &mut glyph.shape_records {
            match record {
                ShapeRecord::StyleChange(sc) => {
                    if let Some(pt) = &mut sc.move_to {
                        orig_x = pt.x.get();
                        orig_y = pt.y.get();
                        scaled_x = (f64::from(orig_x) * scale).round() as i32;
                        scaled_y = (f64::from(orig_y) * scale).round() as i32;
                        pt.x = Twips::new(scaled_x);
                        pt.y = Twips::new(scaled_y);
                    }
                }
                ShapeRecord::StraightEdge { delta } => {
                    orig_x += delta.dx.get();
                    orig_y += delta.dy.get();
                    let nx = (f64::from(orig_x) * scale).round() as i32;
                    let ny = (f64::from(orig_y) * scale).round() as i32;
                    delta.dx = Twips::new(nx - scaled_x);
                    delta.dy = Twips::new(ny - scaled_y);
                    scaled_x = nx;
                    scaled_y = ny;
                }
                ShapeRecord::CurvedEdge {
                    control_delta,
                    anchor_delta,
                } => {
                    let ocx = orig_x + control_delta.dx.get();
                    let ocy = orig_y + control_delta.dy.get();
                    let ncx = (f64::from(ocx) * scale).round() as i32;
                    let ncy = (f64::from(ocy) * scale).round() as i32;
                    control_delta.dx = Twips::new(ncx - scaled_x);
                    control_delta.dy = Twips::new(ncy - scaled_y);

                    orig_x = ocx + anchor_delta.dx.get();
                    orig_y = ocy + anchor_delta.dy.get();
                    let nax = (f64::from(orig_x) * scale).round() as i32;
                    let nay = (f64::from(orig_y) * scale).round() as i32;
                    anchor_delta.dx = Twips::new(nax - ncx);
                    anchor_delta.dy = Twips::new(nay - ncy);
                    scaled_x = nax;
                    scaled_y = nay;
                }
            }
        }
    }
}

/// Applies PC font scaling to a movie SWF in a single pass:
/// 1. Scales every inline `DefineFont2`/`DefineFont3` embedded in the movie itself (e.g. `tooltips.gfx`, `journal.gfx`,
///    `conversation.gfx`, `abilities.gfx`, `itemupgrade.gfx`, which embed ASCII font subsets referenced directly by ID).
/// 2. When `scale > 1.0`, expands vertical bounds of tight single-line `DefineEditText` fields so enlarged glyphs never
///    clip against Flash's authored `fontSize * 1.2 + 4px` mask box.
///
/// Returns `None` when `scale` is `1.0` or no tag in `swf_bytes` needed modification.
pub fn scale_movie_fonts_and_edit_texts(swf_bytes: &[u8], scale: f64) -> Option<Vec<u8>> {
    if !scale.is_finite() || scale <= 0.0 || (scale - 1.0).abs() <= 1e-4 {
        return None;
    }
    let swf_buf = swf::decompress_swf(swf_bytes).ok()?;
    let mut parsed = swf::parse_swf(&swf_buf).ok()?;

    let mut embedded_font_ids: HashSet<u16> = HashSet::new();
    for tag in &parsed.tags {
        match tag {
            Tag::DefineFont2(font) => {
                let name = font.name.to_str_lossy(swf::UTF_8);
                let trimmed = name.trim_end_matches('\0');
                if !font.glyphs.is_empty()
                    || font_alias_for(trimmed).is_some()
                    || trimmed.eq_ignore_ascii_case(TITLE_FONT_ALIAS)
                    || trimmed.eq_ignore_ascii_case(BODY_FONT_ALIAS)
                {
                    embedded_font_ids.insert(font.id);
                }
            }
            Tag::ImportAssets { url, imports } | Tag::ImportAssets2 { url, imports, .. } => {
                let url_str = url.to_str_lossy(swf::UTF_8);
                if url_str.to_ascii_lowercase().contains("gfxfontlib") {
                    for asset in imports {
                        embedded_font_ids.insert(asset.id);
                    }
                }
            }
            _ => {}
        }
    }

    let mut changed = false;
    for tag in &mut parsed.tags {
        match tag {
            Tag::DefineFont2(font) => {
                scale_font2_tag(font, scale);
                changed = true;
            }
            Tag::DefineEditText(edit) => {
                let mut updated: Option<swf::EditText<'_>> = None;
                // Movies like `tooltips.gfx` (`id=36`) and `journal.gfx` (`id=317, 319, 321`) leave `USE_OUTLINES`
                // clear even though their `font_id` resolves to an embedded/imported font, causing Ruffle to draw
                // the unscaled `nogard_text.ttf` device font. Enable `USE_OUTLINES` when `scale != 1.0` so they
                // render with the scaled embedded vector fonts too.
                if edit.font_id().is_some_and(|id| embedded_font_ids.contains(&id))
                    && !edit.flags().contains(EditTextFlag::USE_OUTLINES)
                {
                    updated = Some((**edit).clone().with_use_outlines(true));
                }
                if scale > 1.0 + 1e-4
                    && !edit.flags().contains(EditTextFlag::MULTILINE)
                    && let Some(height) = edit.height()
                {
                    let mut bounds = *edit.bounds();
                    let current_h = bounds.y_max.get() - bounds.y_min.get();
                    // Embedded ascent + descent (~1.25em) plus Flash's 4px (80 twips) EditText vertical gutter.
                    let needed_h = ((f64::from(height.get()) * scale * 1.25).ceil() as i32) + 80;
                    if needed_h > current_h {
                        let extra = needed_h - current_h;
                        let top_pad = extra / 2;
                        let bottom_pad = extra - top_pad;
                        bounds.y_min = Twips::new(bounds.y_min.get() - top_pad);
                        bounds.y_max = Twips::new(bounds.y_max.get() + bottom_pad);
                        let base = updated.unwrap_or_else(|| (**edit).clone());
                        updated = Some(base.with_bounds(bounds));
                    }
                }
                if let Some(new_edit) = updated {
                    **edit = new_edit;
                    changed = true;
                }
            }
            _ => {}
        }
    }

    if !changed {
        return None;
    }

    let mut header = parsed.header.swf_header().clone();
    header.compression = swf::Compression::None;
    let mut out = Vec::with_capacity(swf_bytes.len() + 256);
    swf::write_swf(&header, &parsed.tags, &mut out).ok()?;
    Some(out)
}

/// Registers every non-empty `DefineFont2`/`DefineFont3` tag in `swf_bytes` (plus `$TitleFont`/`$BodyFont` aliases)
/// into Ruffle's `Library::global_fonts`, matching Scaleform's `GFxFontLib` + `GFxFontMap`.
///
/// Returns the number of global font entries registered.
pub(crate) fn register_global_fonts(player: &mut ruffle_core::Player, swf_bytes: &[u8]) -> usize {
    let Ok(swf_buf) = swf::decompress_swf(swf_bytes) else {
        return 0;
    };
    let Ok(parsed) = swf::parse_swf(&swf_buf) else {
        return 0;
    };

    let mut count = 0usize;
    player.mutate_with_update_context(|context| {
        for tag in parsed.tags {
            let Tag::DefineFont2(mut font_tag) = tag else {
                continue;
            };
            if font_tag.glyphs.is_empty() {
                continue;
            }
            // Strip any trailing NUL bytes embedded in Scaleform DefineFont3 length-prefixed names so
            // Ruffle's `FontDescriptor` name matches `"Nogard"` / `"Dragon Text"` cleanly.
            let raw_name = font_tag.name.to_str_lossy(swf::UTF_8).into_owned();
            let clean_name = raw_name.trim_end_matches('\0');
            let alias = font_alias_for(clean_name);

            if clean_name.len() != raw_name.len() {
                let bytes = font_tag.name.as_bytes();
                let trimmed_len = bytes.iter().rposition(|&b| b != 0).map_or(0, |last| last + 1);
                font_tag.name = SwfStr::from_bytes(&bytes[..trimmed_len]);
            }

            let font = Font::from_font2_tag(
                context.gc(),
                context.renderer,
                *font_tag,
                swf::UTF_8,
                FontType::Embedded,
            );
            if let Some(alias_name) = alias {
                let desc = font.descriptor();
                let alias_descriptor = FontDescriptor::from_parts(alias_name, desc.bold(), desc.italic());
                context
                    .library
                    .register_global_font_with_descriptor(font, &alias_descriptor);
                count += 1;
            }
            context.library.register_global_font(font);
            count += 1;
        }
    });
    count
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{Gui, MovieScaleMode};
    use ruffle_core::focus_tracker::TDisplayObject;
    use ruffle_core::swf::{
        Compression, Fixed8, Font2, FontFlag, FontLayout, Glyph, Header, Language, Rectangle, SwfStr, Twips,
    };
    use ruffle_render::backend::ViewportDimensions;
    use ruffle_render::backend::null::NullRenderer;

    fn minimal_header() -> Header {
        Header {
            compression: Compression::None,
            version: 8,
            stage_size: Rectangle {
                x_min: Twips::ZERO,
                x_max: Twips::from_pixels(100.0),
                y_min: Twips::ZERO,
                y_max: Twips::from_pixels(100.0),
            },
            frame_rate: Fixed8::from_f32(30.0),
            num_frames: 1,
        }
    }

    fn font_tag<'a>(id: u16, name: &'a str, codes: &[u16]) -> Tag<'a> {
        let glyphs = codes
            .iter()
            .map(|&code| Glyph {
                shape_records: Vec::new(),
                code,
                advance: 600,
                bounds: Some(Rectangle::default()),
            })
            .collect();
        Tag::DefineFont2(Box::new(Font2 {
            version: 3,
            id,
            name: SwfStr::from_utf8_str(name),
            language: Language::Latin,
            layout: Some(FontLayout {
                ascent: 800,
                descent: 200,
                leading: 100,
                kerning: Vec::new(),
            }),
            glyphs,
            flags: FontFlag::HAS_LAYOUT | FontFlag::HAS_WIDE_OFFSETS | FontFlag::HAS_WIDE_CODES,
        }))
    }

    fn build_swf(tags: &[Tag<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        swf::write_swf(&minimal_header(), tags, &mut out).expect("write test swf");
        out
    }

    #[test]
    fn with_font_lib_exports_adds_title_and_body_aliases() {
        let swf = build_swf(&[
            font_tag(1, "Nogard\0", &[b'A' as u16, 'Д' as u16]),
            font_tag(3, "Dragon Text\0", &[b'A' as u16, 'Д' as u16]),
            Tag::ShowFrame,
        ]);

        let exported = with_font_lib_exports(&swf).expect("localized font lib");
        let buf = swf::decompress_swf(exported.as_slice()).expect("decompress");
        let parsed = swf::parse_swf(&buf).expect("parse");

        let exports: Vec<(u16, String)> = parsed
            .tags
            .iter()
            .filter_map(|tag| match tag {
                Tag::ExportAssets(assets) => Some(
                    assets
                        .iter()
                        .map(|a| (a.id, a.name.to_str_lossy(swf::UTF_8).into_owned()))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .flatten()
            .collect();

        assert_eq!(exports, vec![(1, "$TitleFont".to_owned()), (3, "$BodyFont".to_owned())]);
    }

    #[test]
    fn register_global_font_library_overrides_inline_ascii_subset_with_cyrillic_glyphs() {
        // Movie has an inline ASCII-only DefineFont3 for "NOGARD" (uppercase, like abilities.gfx) and
        // "Dragon Text" (like conversation.gfx / tooltips.gfx / journal.gfx).
        let movie_swf = build_swf(&[
            font_tag(10, "NOGARD", &[b'A' as u16]),
            font_tag(11, "Dragon Text", &[b'A' as u16]),
            Tag::ShowFrame,
        ]);
        // Localized font library carries Cyrillic 'Д' (U+0414) and 'я' (U+044F).
        let fonts_ru = build_swf(&[
            font_tag(1, "Nogard\0", &[b'A' as u16, 'Д' as u16, 'я' as u16]),
            font_tag(3, "Dragon Text\0", &[b'A' as u16, 'Д' as u16, 'я' as u16]),
            Tag::ShowFrame,
        ]);

        let renderer = NullRenderer::new(ViewportDimensions {
            width: 100,
            height: 100,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new_with_scale_factor(
            Box::new(renderer),
            &movie_swf,
            "inline_font_test.swf",
            (100, 100),
            Box::new(|_| None),
            None,
            &[],
            MovieScaleMode::NoScale,
            1.0,
        )
        .expect("gui");

        assert_eq!(gui.register_global_font_library(&fonts_ru), 4);
        gui.tick(0.0);

        gui.with_player(|player| {
            player.mutate_with_update_context(|context| {
                let movie = context.stage.root_clip().map(TDisplayObject::movie);
                for (name, bold, italic) in [
                    ("Nogard", false, false),
                    ("NOGARD", false, false),
                    ("Nogard", true, true),
                    ("$TitleFont", false, false),
                    ("Dragon Text", false, false),
                    ("Dragon Text", true, true),
                    ("$BodyFont", false, false),
                ] {
                    let font = context
                        .library
                        .get_embedded_font_by_name(name, FontType::Embedded, bold, italic, movie)
                        .unwrap_or_else(|| panic!("expected global embedded font for {name:?} ({bold}, {italic})"));
                    assert!(
                        font.has_glyphs_for_str(ruffle_core::string::WStr::from_units(&['Д' as u16, 'я' as u16])),
                        "global font {name:?} must provide Cyrillic glyphs instead of inline ASCII subset"
                    );
                }
                // Aliases must share the underlying Font instance instead of cloning the DefineFont2 tag (#645).
                let title_alias = context
                    .library
                    .get_embedded_font_by_name("$TitleFont", FontType::Embedded, false, false, movie)
                    .expect("$TitleFont");
                assert_eq!(title_alias.descriptor().name(), "Nogard");
                let body_alias = context
                    .library
                    .get_embedded_font_by_name("$BodyFont", FontType::Embedded, false, false, movie)
                    .expect("$BodyFont");
                assert_eq!(body_alias.descriptor().name(), "Dragon Text");
            });
        });
    }

    #[test]
    fn real_gog_fonts_ru_ru_provides_cyrillic_and_latin_extended_in_ruffle() {
        let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
            return;
        };
        let gog = home.join("Games").join("Dragon Age Origins (GOG)");
        if !paragon_assets::is_install(&gog) {
            return;
        }
        let index = paragon_assets::Index::build(&gog, None, None).expect("GOG index");
        let raw_ru = index.read("fonts_ru-ru.gfx").expect("fonts_ru-ru.gfx");
        let (swf_ru, _) = crate::gfx::to_swf(&raw_ru, &mut |_| None).expect("to_swf fonts_ru-ru");
        let exported_ru = with_font_lib_exports(&swf_ru).expect("with_font_lib_exports");

        let raw_conv = index.read("conversation.gfx").expect("conversation.gfx");
        let (swf_conv, _) = crate::gfx::to_swf(&raw_conv, &mut |_| None).expect("to_swf conversation");

        let exported_arc: std::sync::Arc<[u8]> = std::sync::Arc::from(exported_ru);
        let font_lib_for_files = exported_arc.clone();
        let renderer = NullRenderer::new(ViewportDimensions {
            width: 1024,
            height: 768,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new_with_scale_factor(
            Box::new(renderer),
            &swf_conv,
            "conversation.swf",
            (1024, 768),
            Box::new(move |url| {
                url.eq_ignore_ascii_case("gfxfontlib.swf")
                    .then(|| font_lib_for_files.clone())
            }),
            None,
            &[],
            MovieScaleMode::NoScale,
            1.0,
        )
        .expect("gui");

        assert_eq!(gui.register_global_font_library(&exported_arc), 4);
        gui.preload_imports();

        // Verify Russian Cyrillic + Polish/Czech/Hungarian diacritics resolve on every embedded font lookup.
        let sample: Vec<u16> = "Новая игра Загрузить Настройки Ёё Łódź Čeština Őű"
            .encode_utf16()
            .collect();
        let sample_wstr = ruffle_core::string::WStr::from_units(sample.as_slice());
        gui.with_player(|player| {
            player.mutate_with_update_context(|context| {
                let movie = context.stage.root_clip().map(TDisplayObject::movie);
                for (name, bold, italic) in [
                    ("Nogard", false, false),
                    ("NOGARD", false, false),
                    ("$TitleFont", false, false),
                    ("Dragon Text", false, false),
                    ("Dragon Text", true, true),
                    ("$BodyFont", false, false),
                ] {
                    let font = context
                        .library
                        .get_embedded_font_by_name(name, FontType::Embedded, bold, italic, movie)
                        .unwrap_or_else(|| panic!("missing global embedded font {name:?}"));
                    assert!(
                        font.has_glyphs_for_str(sample_wstr),
                        "font {name:?} ({bold}, {italic}) missing Cyrillic/Latin-Extended glyphs in conversation.gfx"
                    );
                }
            });
        });
    }

    #[test]
    fn scale_body_font_scales_dragon_text_without_drift_and_leaves_nogard_unchanged() {
        use ruffle_core::swf::{Point, PointDelta, StyleChangeData};

        let make_glyph = |code: u16| Glyph {
            shape_records: vec![
                ShapeRecord::StyleChange(Box::new(StyleChangeData {
                    move_to: Some(Point::from_pixels(0.0, 0.0)),
                    fill_style_0: Some(1),
                    fill_style_1: None,
                    line_style: None,
                    new_styles: None,
                })),
                ShapeRecord::StraightEdge {
                    delta: PointDelta::new(Twips::new(1000), Twips::new(0)),
                },
                ShapeRecord::StraightEdge {
                    delta: PointDelta::new(Twips::new(0), Twips::new(-1000)),
                },
                ShapeRecord::StraightEdge {
                    delta: PointDelta::new(Twips::new(-1000), Twips::new(0)),
                },
                ShapeRecord::StraightEdge {
                    delta: PointDelta::new(Twips::new(0), Twips::new(1000)),
                },
            ],
            code,
            advance: 1200,
            bounds: Some(Rectangle {
                x_min: Twips::new(0),
                x_max: Twips::new(1000),
                y_min: Twips::new(-1000),
                y_max: Twips::new(0),
            }),
        };

        let make_font = |id: u16, name: &'static str| {
            Tag::DefineFont2(Box::new(Font2 {
                version: 3,
                id,
                flags: FontFlag::HAS_LAYOUT | FontFlag::HAS_WIDE_OFFSETS | FontFlag::HAS_WIDE_CODES,
                language: Language::Latin,
                name: SwfStr::from_utf8_str(name),
                glyphs: vec![make_glyph(b'A' as u16)],
                layout: Some(FontLayout {
                    ascent: 19460,
                    descent: 5120,
                    leading: 4100,
                    kerning: vec![],
                }),
            }))
        };

        let mut raw = Vec::new();
        swf::write_swf(
            &minimal_header(),
            &[make_font(1, "Nogard"), make_font(2, "Dragon Text"), Tag::ShowFrame],
            &mut raw,
        )
        .expect("write swf");

        let scale = 1.5;
        let scaled = scale_fonts_in_swf(&raw, scale).expect("scale all fonts");
        let buf = swf::decompress_swf(scaled.as_slice()).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();

        let mut saw_nogard = false;
        let mut saw_dragon = false;
        for tag in &parsed.tags {
            if let Tag::DefineFont2(font) = tag {
                let name = font.name.to_str_lossy(swf::UTF_8);
                let layout = font.layout.as_ref().unwrap();
                assert_eq!(layout.ascent, (19460.0 * scale).round() as u16);
                assert_eq!(layout.descent, (5120.0 * scale).round() as u16);
                assert_eq!(font.glyphs[0].advance, 1800);
                // Closed square contour sums back to (0, 0) with zero rounding drift.
                let (mut dx, mut dy) = (0, 0);
                for rec in &font.glyphs[0].shape_records {
                    if let ShapeRecord::StraightEdge { delta } = rec {
                        dx += delta.dx.get();
                        dy += delta.dy.get();
                    }
                }
                assert_eq!((dx, dy), (0, 0));
                if name == "Nogard" {
                    saw_nogard = true;
                } else if name == "Dragon Text" {
                    saw_dragon = true;
                }
            }
        }
        assert!(saw_nogard && saw_dragon);
    }

    #[test]
    fn scale_movie_fonts_and_edit_texts_scales_inline_fonts_and_expands_single_line_fields() {
        use ruffle_core::swf::{EditText, ExportedAsset};

        let single_body = Tag::DefineEditText(Box::new(
            EditText::new()
                .with_id(10)
                .with_bounds(Rectangle {
                    x_min: Twips::ZERO,
                    x_max: Twips::from_pixels(200.0),
                    y_min: Twips::ZERO,
                    y_max: Twips::from_pixels(20.8),
                })
                .with_font_id(2, Twips::from_pixels(14.0)),
        ));
        let multi_body = Tag::DefineEditText(Box::new(
            EditText::new()
                .with_id(11)
                .with_bounds(Rectangle {
                    x_min: Twips::ZERO,
                    x_max: Twips::from_pixels(350.0),
                    y_min: Twips::ZERO,
                    y_max: Twips::from_pixels(400.0),
                })
                .with_font_id(2, Twips::from_pixels(12.0))
                .with_is_multiline(true),
        ));
        let single_title = Tag::DefineEditText(Box::new(
            EditText::new()
                .with_id(12)
                .with_bounds(Rectangle {
                    x_min: Twips::ZERO,
                    x_max: Twips::from_pixels(200.0),
                    y_min: Twips::ZERO,
                    y_max: Twips::from_pixels(25.6),
                })
                .with_font_id(1, Twips::from_pixels(18.0)),
        ));

        let mut raw = Vec::new();
        swf::write_swf(
            &minimal_header(),
            &[
                font_tag(3, "Dragon Text", &[b'A' as u16]),
                Tag::ImportAssets {
                    url: SwfStr::from_utf8_str("gfxfontlib.swf"),
                    imports: vec![
                        ExportedAsset {
                            id: 1,
                            name: SwfStr::from_utf8_str("$TitleFont"),
                        },
                        ExportedAsset {
                            id: 2,
                            name: SwfStr::from_utf8_str("$BodyFont"),
                        },
                    ],
                },
                single_body,
                multi_body,
                single_title,
                Tag::ShowFrame,
            ],
            &mut raw,
        )
        .expect("write swf");

        assert!(scale_movie_fonts_and_edit_texts(&raw, 1.0).is_none());
        let scaled = scale_movie_fonts_and_edit_texts(&raw, 1.5).expect("scaled movie fonts & edit texts");
        let buf = swf::decompress_swf(scaled.as_slice()).unwrap();
        let parsed = swf::parse_swf(&buf).unwrap();

        let mut saw_inline_font = false;
        for tag in &parsed.tags {
            match tag {
                Tag::DefineFont2(font) if font.id == 3 => {
                    saw_inline_font = true;
                    assert_eq!(font.glyphs[0].advance, 900);
                }
                Tag::DefineEditText(edit) => {
                    let h = (edit.bounds().y_max - edit.bounds().y_min).to_pixels();
                    match edit.id() {
                        10 => assert!(h >= 30.0, "single-line 14pt body field should expand for 1.5x, got {h}"),
                        11 => assert!((h - 400.0).abs() < 0.1, "multiline body field unchanged"),
                        12 => assert!(
                            h >= 37.5,
                            "single-line 18pt title field should expand for 1.5x, got {h}"
                        ),
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        assert!(saw_inline_font, "inline DefineFont2/3 in movie must be scaled");
    }

    #[test]
    fn real_game_movies_scale_inline_and_library_fonts_cleanly_at_2x() {
        let Some(game_dir) = std::env::var_os("PARAGON_GAME")
            .map(std::path::PathBuf::from)
            .or_else(paragon_assets::detect_install)
        else {
            return;
        };
        let Ok(index) = paragon_assets::Index::build(&game_dir, None, None) else {
            return;
        };
        for file in ["fonts_en-us.gfx", "journal.gfx", "tooltips.gfx"] {
            let Ok(raw) = index.read(file) else {
                continue;
            };
            let (swf, _) = crate::gfx::to_swf(&raw, &mut |_| None).expect("convert movie");
            let scaled = if file.starts_with("fonts_") {
                scale_fonts_in_swf(&swf, 2.0).expect("scale font lib at 2x")
            } else {
                scale_movie_fonts_and_edit_texts(&swf, 2.0).expect("scale movie fonts at 2x")
            };
            let orig_buf = swf::decompress_swf(swf.as_slice()).unwrap();
            let orig_parsed = swf::parse_swf(&orig_buf).unwrap();
            let scaled_buf = swf::decompress_swf(scaled.as_slice()).unwrap();
            let scaled_parsed = swf::parse_swf(&scaled_buf).unwrap();

            let orig_advances: Vec<u16> = orig_parsed
                .tags
                .iter()
                .filter_map(|t| match t {
                    Tag::DefineFont2(f) => f.glyphs.first().map(|g| g.advance),
                    _ => None,
                })
                .collect();
            let scaled_advances: Vec<u16> = scaled_parsed
                .tags
                .iter()
                .filter_map(|t| match t {
                    Tag::DefineFont2(f) => f.glyphs.first().map(|g| g.advance),
                    _ => None,
                })
                .collect();
            assert!(!orig_advances.is_empty(), "{file} should contain DefineFont2/3 tags");
            assert_eq!(orig_advances.len(), scaled_advances.len());
            for (orig, scaled) in orig_advances.into_iter().zip(scaled_advances) {
                if orig > 0 {
                    assert!(
                        scaled > orig,
                        "{file} inline/library font glyph advance must grow at 2x ({orig} -> {scaled})"
                    );
                }
            }
            if file == "journal.gfx" {
                for id in [317u16, 319, 321] {
                    let quest_edit = scaled_parsed
                        .tags
                        .iter()
                        .find_map(|t| match t {
                            Tag::DefineEditText(et) if et.id() == id => Some(et),
                            _ => None,
                        })
                        .expect("journal.gfx quest description EditText");
                    assert!(
                        quest_edit.flags().contains(EditTextFlag::USE_OUTLINES),
                        "journal.gfx quest EditText id={id} must enable USE_OUTLINES when scaled"
                    );
                }
            }
            if file == "tooltips.gfx" {
                let tooltip_edit = scaled_parsed
                    .tags
                    .iter()
                    .find_map(|t| match t {
                        Tag::DefineEditText(et) if et.id() == 36 => Some(et),
                        _ => None,
                    })
                    .expect("tooltips.gfx FloatingTooltip/ItemTooltip EditText id=36");
                assert!(
                    tooltip_edit.flags().contains(EditTextFlag::USE_OUTLINES),
                    "tooltips.gfx EditText id=36 must enable USE_OUTLINES when scaled so Ruffle uses scaled embedded fonts"
                );
            }
        }
    }
}
