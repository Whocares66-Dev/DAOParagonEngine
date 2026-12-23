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
//! Here we mirror that without patching Ruffle:
//! 1. [`with_font_lib_exports`] adds `ExportAssets` (`$TitleFont`, `$BodyFont`) onto a converted `fonts_<locale>.gfx`
//!    so `ImportAssets2("gfxfontlib.swf", ...)` and mod SWF inlining resolve directly to the full localized fonts.
//! 2. [`register_global_fonts`] registers the `DefineFont2`/`DefineFont3` definitions (and `$TitleFont`/`$BodyFont`
//!    aliases) into Ruffle's `Library::global_fonts`, which `get_embedded_font_by_name` checks before per-movie
//!    libraries — overriding the inline ASCII-only `DefineFont3` tags automatically.

use std::collections::HashSet;

use ruffle_core::font::{Font, FontType};
use ruffle_core::swf::{self, ExportedAsset, SwfStr, Tag};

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

            if let Some(alias_name) = alias {
                let mut alias_tag = (*font_tag).clone();
                alias_tag.name = SwfStr::from_utf8_str(alias_name);
                let alias_font = Font::from_font2_tag(
                    context.gc(),
                    context.renderer,
                    alias_tag,
                    swf::UTF_8,
                    FontType::Embedded,
                );
                context.library.register_global_font(alias_font);
                count += 1;
            }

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
}
