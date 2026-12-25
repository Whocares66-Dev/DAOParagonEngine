#![cfg(feature = "ruffle")]

use std::sync::Arc;

use paragon_core::gui::detailed_stats::breakdown::{ContributionKind, StatBreakdown, StatContribution};
use paragon_core::gui::detailed_stats::format_stat_breakdown_html;
use paragon_gui::gfx;
use paragon_gui::player::{ExternalValue, Gui, Host, MovieScaleMode, Reply};
use ruffle_core::focus_tracker::{DisplayObject, TDisplayObject, TDisplayObjectContainer};
use ruffle_render::backend::{ViewportDimensions, null::NullRenderer};

struct TooltipHost {
    tooltip_text: String,
}

impl Host for TooltipHost {
    fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
        match name {
            "ReplaceDesignerTags" => Some(ExternalValue::String(args.to_owned()).into()),
            "GetTlkString" => Some(ExternalValue::String(String::new()).into()),
            _ => None,
        }
    }

    fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
        match name {
            "ReplaceDesignerTags" => args.first().cloned().unwrap_or(ExternalValue::String(String::new())),
            "GetValue" => match args.first() {
                Some(ExternalValue::String(path)) => match path.as_str() {
                    "GUITooltips.TooltipText" => ExternalValue::String(self.tooltip_text.clone()),
                    "GUITooltips.MinTooltipWidth" => ExternalValue::String("170".into()),
                    "GUITooltips.MaxTooltipWidth" => ExternalValue::String("200".into()),
                    "GUITooltips.TooltipType" => ExternalValue::String("2".into()),
                    "GUITooltips.HostX" => ExternalValue::String("400".into()),
                    "GUITooltips.HostY" => ExternalValue::String("300".into()),
                    "GUITooltips.HostWidth" => ExternalValue::String("16".into()),
                    "GUITooltips.HostHeight" => ExternalValue::String("16".into()),
                    "GUITooltips.HostAnchor" => ExternalValue::String("9".into()),
                    "GUITooltips.TooltipAnchor" => ExternalValue::String("6".into()),
                    "GUI.ShowRawFormattingTags" => ExternalValue::String("0".into()),
                    _ => ExternalValue::Undefined,
                },
                _ => ExternalValue::Undefined,
            },
            _ => ExternalValue::Undefined,
        }
    }
}

fn find_any_edit_text<'gc>(obj: DisplayObject<'gc>) -> Option<DisplayObject<'gc>> {
    if obj.as_edit_text().is_some() {
        return Some(obj);
    }
    if let Some(c) = obj.as_container() {
        for child in c.iter_render_list() {
            if let Some(et) = find_any_edit_text(child) {
                return Some(et);
            }
        }
    }
    None
}

fn find_floating_text<'gc>(mc: DisplayObject<'gc>) -> Option<DisplayObject<'gc>> {
    if let Some(c) = mc.as_container() {
        for child in c.iter_render_list() {
            if child.name().is_some_and(|n| n.to_utf8_lossy() == "FloatingTooltip_mc") {
                return find_any_edit_text(child);
            }
            if let Some(et) = find_floating_text(child) {
                return Some(et);
            }
        }
    }
    None
}

/// Verifies on the real `tooltips.gfx` `FloatingTooltip` (at `MaxTooltipWidth = 200`, matching `characterrecord.gfx`)
/// that:
/// 1. Decimal breakdowns (Armor) align every `.` character vertically to `< 0.6px` with zero wrapping or clipping of
///    `Total` (`34.60`) and render both `tooltip_linebreak` dividers.
/// 2. Integer breakdowns (Attributes) right-align every value to `< 0.6px`.
#[test]
fn real_tooltips_gfx_aligns_detailed_armor_breakdown_at_200px_width() {
    let game = paragon_assets::game_install();
    if !game.exists() {
        return;
    }
    let index = Arc::new(paragon_assets::Index::build(&game, None, None).expect("open game install"));
    let raw = index.read("tooltips.gfx").expect("read tooltips.gfx");
    let (swf, _) = gfx::to_swf(&raw, &mut |_| None).expect("convert tooltips.gfx");
    let fonts_raw = index.read("fonts_en-us.gfx").expect("read fonts_en-us.gfx");
    let (fonts_swf, _) = gfx::to_swf(&fonts_raw, &mut |_| None).expect("convert fonts_en-us.gfx");
    let fonts_swf = paragon_gui::fonts::with_font_lib_exports(&fonts_swf).expect("export font aliases");

    let armor_breakdown = StatBreakdown {
        property: 11,
        is_percent: false,
        base: 0.0,
        contributions: vec![
            StatContribution {
                kind: ContributionKind::EquipmentBase,
                label: "Armor of Diligence".into(),
                amount: 13.12,
                detail: None,
                bonus: Some(2.0),
            },
            StatContribution {
                kind: ContributionKind::EquipmentBase,
                label: "Gloves of Diligence".into(),
                amount: 2.1,
                detail: None,
                bonus: Some(4.0),
            },
            StatContribution {
                kind: ContributionKind::EquipmentBase,
                label: "Boots of Diligence".into(),
                amount: 2.63,
                detail: None,
                bonus: Some(2.0),
            },
            StatContribution {
                kind: ContributionKind::EquipmentBase,
                label: "Helm of the Deep".into(),
                amount: 1.75,
                detail: None,
                bonus: None,
            },
            StatContribution {
                kind: ContributionKind::Equipment,
                label: "Bulwark of the True King".into(),
                amount: 1.0,
                detail: None,
                bonus: None,
            },
            StatContribution {
                kind: ContributionKind::Source,
                label: "Shield Wall".into(),
                amount: 5.0,
                detail: None,
                bonus: None,
            },
            StatContribution {
                kind: ContributionKind::Source,
                label: "Master Combat Training".into(),
                amount: 1.0,
                detail: None,
                bonus: None,
            },
        ],
        raw_total: 34.6,
        total: 34.6,
        clamped_from: None,
    };

    let int_breakdown = StatBreakdown {
        property: 5,
        is_percent: false,
        base: 16.0,
        contributions: vec![
            StatContribution {
                kind: ContributionKind::Source,
                label: "Bard".into(),
                amount: 2.0,
                detail: None,
                bonus: None,
            },
            StatContribution {
                kind: ContributionKind::Source,
                label: "Pearl of the Anointed".into(),
                amount: 1.0,
                detail: None,
                bonus: None,
            },
            StatContribution {
                kind: ContributionKind::Source,
                label: "Surveyor".into(),
                amount: 1.0,
                detail: None,
                bonus: None,
            },
        ],
        raw_total: 20.0,
        total: 20.0,
        clamped_from: None,
    };

    let armor_html = format!(
        "<header>Armor</header>Reduces damage done to a character from physical attacks. A weapon's armor penetration score directly counteracts the opponent's armor rating.{}",
        format_stat_breakdown_html(&armor_breakdown)
    );
    let int_html = format!(
        "<header>Cunning</header>Improves lockpicking and persuasion.{}",
        format_stat_breakdown_html(&int_breakdown)
    );

    let files_index = index.clone();
    let files = Box::new(move |url: &str| {
        let file = url.rsplit('/').next().unwrap_or("");
        let bytes = files_index.read(&file.replace(".swf", ".gfx")).ok()?;
        gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| Arc::from(s))
    });
    let renderer = NullRenderer::new(ViewportDimensions {
        width: 1024,
        height: 768,
        scale_factor: 1.0,
    });
    let mut gui = Gui::new_with_scale_factor(
        Box::new(renderer),
        &swf,
        "tooltips.swf",
        (1024, 768),
        files,
        Some(Box::new(TooltipHost {
            tooltip_text: armor_html.clone(),
        })),
        &[],
        MovieScaleMode::NoScale,
        1.0,
    )
    .expect("create tooltips gui");
    gui.register_global_font_library(&fonts_swf);
    if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
        gui.register_font_shared(&["$BodyFont", "Dragon Text"], Arc::from(text));
        gui.register_font_shared(&["$TitleFont", "Nogard"], Arc::from(title));
    }
    for _ in 0..5 {
        gui.tick(1.0 / 60.0);
    }

    let mut found_edit = false;
    let mut link_viewport_pt: Option<(i32, i32)> = None;
    gui.with_player(|player| {
        player.mutate_with_update_context(|context| {
            let Some(root) = context.stage.root_clip().and_then(DisplayObject::as_movie_clip) else {
                return;
            };
            let Some(obj) = find_floating_text(root.into()) else {
                panic!("FloatingTooltip_mc EditText not found in tooltips.gfx");
            };
            let Some(et) = obj.as_edit_text() else {
                panic!("FloatingTooltip_mc is not an EditText");
            };
            found_edit = true;
            // Ensure the tooltip field and its ancestors are visible for `hovered_link_url`.
            let mut cur = Some(obj);
            while let Some(node) = cur {
                node.set_visible(context, true);
                cur = node.parent();
            }

            et.set_is_html(true);
            et.set_multiline(true, context);
            et.set_word_wrap(true, context);
            et.set_width(context, 200.0);

            let expand_header = |s: &str| {
                s.replace("<header>", "<font size='14'>").replace(
                    "</header>",
                    "</font>\n<img src='tooltip_linebreak' align='baseline' vspace='12'/>\n",
                )
            };

            // 1. Decimal-aligned Armor breakdown (`Breakdown (34.6)` header + 10 body rows).
            let rendered_armor = expand_header(&armor_html);
            et.set_html_text(&ruffle_core::string::WString::from_utf8(&rendered_armor), context);
            let field_width = et.width();
            let mut dot_xs: Vec<(String, f64, f64)> = Vec::new();
            let mut header_total_found = false;
            for i in 0..et.layout_lines() {
                let text = et.line_text(i).map_or_default(|w| w.to_utf8_lossy().into_owned());
                let offset = et.line_offset(i).unwrap_or(0);
                if text.contains("Breakdown (34.6)") {
                    header_total_found = true;
                }
                if let Some(tab_pos) = text.find('\t') {
                    let after_tab_chars = text[..tab_pos].chars().count() + 1;
                    let val_str = text[tab_pos + 1..].trim_end_matches(['\r', '\n']);
                    let val_char_len = val_str.chars().count();
                    if let Some(dot_rel) = val_str.find('.')
                        && let Some(dot_b) = et.char_bounds(offset + after_tab_chars + dot_rel)
                        && let Some(last_b) = et.char_bounds(offset + after_tab_chars + val_char_len - 1)
                    {
                        let dot_x = dot_b.x_min.to_pixels();
                        let right = last_b.x_max.to_pixels();
                        dot_xs.push((val_str.to_owned(), dot_x, right));
                    }
                }
            }
            assert!(
                header_total_found,
                "header `Breakdown (34.6)` must appear unclipped on one line"
            );
            assert_eq!(dot_xs.len(), 10, "expected 10 body rows: {dot_xs:?}");
            let first_dot_x = dot_xs[0].1;
            for (val, dot_x, right) in &dot_xs {
                assert!(
                    (dot_x - first_dot_x).abs() < 0.6,
                    "decimal point for {val:?} at x={dot_x:.2} misaligned with {first_dot_x:.2}: {dot_xs:?}"
                );
                assert!(
                    *right <= field_width,
                    "value {val:?} right edge {right:.1} overflows field width {field_width:.1}: {dot_xs:?}"
                );
            }

            // 2. Right-aligned integer Cunning breakdown (`Breakdown (20)` header + 4 body rows).
            let rendered_int = expand_header(&int_html);
            et.set_html_text(&ruffle_core::string::WString::from_utf8(&rendered_int), context);
            let mut right_xs: Vec<(String, f64)> = Vec::new();
            for i in 0..et.layout_lines() {
                let text = et.line_text(i).map_or_default(|w| w.to_utf8_lossy().into_owned());
                let offset = et.line_offset(i).unwrap_or(0);
                if let Some(tab_pos) = text.find('\t') {
                    let after_tab_chars = text[..tab_pos].chars().count() + 1;
                    let val_str = text[tab_pos + 1..].trim_end_matches(['\r', '\n']);
                    let val_char_len = val_str.chars().count();
                    if val_char_len > 0
                        && let Some(last_b) = et.char_bounds(offset + after_tab_chars + val_char_len - 1)
                    {
                        right_xs.push((val_str.to_owned(), last_b.x_max.to_pixels()));
                    }
                }
            }
            assert_eq!(right_xs.len(), 4, "expected Base + 3 sources: {right_xs:?}");
            let first_right = right_xs[0].1;
            for (val, right) in &right_xs {
                assert!(
                    (right - first_right).abs() < 0.6,
                    "integer {val:?} right edge {right:.2} misaligned with {first_right:.2}: {right_xs:?}"
                );
                assert!(*right <= field_width);
            }

            // 2a. Verify a `Dark` quickbar ability tooltip (`Vessel of the Spirit`) fits cleanly inside 200px with
            //     zero wrapped values and zero split `-`/`20` signs.
            let vots_body = {
                struct MiniData;
                impl paragon_core::world::game::Data for MiniData {
                    fn m2da_rows(&self, table: i32, _name: &str) -> Option<i32> {
                        (table == paragon_core::tables::abi_base::ID).then_some(1)
                    }
                    fn m2da_row_id(&self, table: i32, index: i32, _name: &str) -> Option<i32> {
                        (table == paragon_core::tables::abi_base::ID && index == 0).then_some(10_510)
                    }
                    fn m2da_int(&self, table: i32, column: &str, row: i32, _name: &str) -> Option<i32> {
                        if table == paragon_core::tables::abi_base::ID && row == 10_510 && column == "DescStrRef" {
                            Some(999_001)
                        } else {
                            None
                        }
                    }
                }
                let mut w = paragon_core::world::World::default();
                let area = w.add(
                    paragon_core::world::state::object::ObjectType::Area,
                    "a",
                    "",
                    0,
                    paragon_core::math::Vec3::ZERO,
                );
                let wynne = w.add(
                    paragon_core::world::state::object::ObjectType::Creature,
                    "wynne",
                    "",
                    area,
                    paragon_core::math::Vec3::ZERO,
                );
                w.store_property(wynne, 27, paragon_core::world::properties::PropertyValue::Base, 2.0); // Mage
                w.store_property(wynne, 7, paragon_core::world::properties::PropertyValue::Base, 179.0); // Health
                w.store_property(wynne, 8, paragon_core::world::properties::PropertyValue::Base, 206.0); // Mana
                w.store_property(wynne, 15, paragon_core::world::properties::PropertyValue::Base, 17.0); // Level
                w.set_detailed_stats(true);
                paragon_core::gui::detailed_stats::annotate_tlk_string_themed(
                    &mut w,
                    &MiniData,
                    None,
                    Some(wynne),
                    999_001,
                    "Wynne disorients nearby enemies with a release of energy.".into(),
                    paragon_core::gui::detailed_stats::TooltipTheme::Dark,
                )
            };
            let rendered_vots = expand_header(&format!("<header>Vessel of the Spirit</header>{vots_body}"));
            et.set_html_text(&ruffle_core::string::WString::from_utf8(&rendered_vots), context);
            let mut tab_rows = 0usize;
            for i in 0..et.layout_lines() {
                let text = et.line_text(i).map_or_default(|w| w.to_utf8_lossy().into_owned());
                let trimmed = text.trim();
                assert!(
                    !matches!(
                        trimmed,
                        "+89.5" | "+103" | "+27" | "+2" | "20" | "40%" | "60s" | "10s" | "2.5m"
                    ),
                    "Dark 200px quickbar tooltip wrapped value {trimmed:?} onto its own line: {rendered_vots}"
                );
                if let Some(tab_pos) = text.find('\t') {
                    tab_rows += 1;
                    let offset = et.line_offset(i).unwrap_or(0);
                    let after_tab_chars = text[..tab_pos].chars().count() + 1;
                    let val_str = text[tab_pos + 1..].trim_end_matches(['\r', '\n']);
                    assert!(
                        !val_str.is_empty() && val_str != "-",
                        "tabbed row value truncated/split on line {i}: {text:?}"
                    );
                    let val_char_len = val_str.chars().count();
                    if let Some(last_b) = et.char_bounds(offset + after_tab_chars + val_char_len - 1) {
                        assert!(
                            last_b.x_max.to_pixels() <= field_width,
                            "value {val_str:?} overflows 200px field width {field_width:.1}: {:.1}",
                            last_b.x_max.to_pixels()
                        );
                    }
                }
            }
            assert!(
                tab_rows >= 10,
                "expected >= 10 intact tabbed rows in Vessel of the Spirit, got {tab_rows}"
            );

            // 2b. Set a hoverable formula link and record the viewport coordinates of its linked character so we can
            //     exercise `Gui::hovered_link_url` end-to-end outside the borrow.
            et.set_html_text(
                &ruffle_core::string::WString::from_utf8(
                    "<p>Fire Damage\t<a href='paragon-formula:(100 + SP) x 0.3'><u>17.2</u></a></p>",
                ),
                context,
            );
            if let Some(line0) = et.line_text(0).map(|w| w.to_utf8_lossy().into_owned())
                && let Some(idx) = line0.find("17.2")
                && let Some(bounds) = et.char_bounds(idx)
            {
                let local_mid =
                    ruffle_core::swf::Point::new((bounds.x_min + bounds.x_max) / 2, (bounds.y_min + bounds.y_max) / 2);
                let stage_pt = obj.local_to_global(local_mid);
                let view_pt = context.stage.view_matrix() * stage_pt;
                link_viewport_pt = Some((
                    view_pt.x.to_pixels().round() as i32,
                    view_pt.y.to_pixels().round() as i32,
                ));
            }
        });
    });
    assert!(found_edit);
    let (lx, ly) = link_viewport_pt.expect("formula link glyph bounds");
    assert_eq!(
        gui.hovered_link_url(lx, ly).as_deref(),
        Some("paragon-formula:(100 + SP) x 0.3"),
        "hovering formula link glyph at ({lx}, {ly}) must return its URL"
    );
    assert_eq!(
        gui.hovered_link_url(0, 0),
        None,
        "hovering outside any link must return None"
    );

    // 3. Verify `FloatingTooltip_mc` anchors next to `(HostX, HostY)` and `FixedTooltip_mc` stays hidden when only
    //    `GUITooltips.*` (and not `GUI.TooltipText`) is populated.
    {
        fn find_named<'gc>(obj: DisplayObject<'gc>, target: &str) -> Option<DisplayObject<'gc>> {
            if obj.name().is_some_and(|n| n.to_utf8_lossy() == target) {
                return Some(obj);
            }
            if let Some(c) = obj.as_container() {
                for child in c.iter_render_list() {
                    if let Some(found) = find_named(child, target) {
                        return Some(found);
                    }
                }
            }
            None
        }
        let files_index2 = index.clone();
        let files2 = Box::new(move |url: &str| {
            let file = url.rsplit('/').next().unwrap_or("");
            let bytes = files_index2.read(&file.replace(".swf", ".gfx")).ok()?;
            gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| Arc::from(s))
        });
        let mut positioned_gui = Gui::new_with_scale_factor(
            Box::new(NullRenderer::new(ViewportDimensions {
                width: 1280,
                height: 800,
                scale_factor: 1.0,
            })),
            &swf,
            "tooltips.swf",
            (1280, 800),
            files2,
            Some(Box::new(TooltipHost {
                tooltip_text: "<header>Formula</header>(STR - 10) x 0.5".into(),
            })),
            &[],
            MovieScaleMode::NoScale,
            1.0,
        )
        .expect("create tooltips gui for positioning test");
        positioned_gui.register_global_font_library(&fonts_swf);
        if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
            positioned_gui.register_font_shared(&["$BodyFont", "Dragon Text"], Arc::from(text));
            positioned_gui.register_font_shared(&["$TitleFont", "Nogard"], Arc::from(title));
        }
        for _ in 0..5 {
            positioned_gui.tick(16.0);
        }
        positioned_gui.start_scene_from_game();
        for _ in 0..5 {
            positioned_gui.tick(16.0);
            positioned_gui.process_observer_batches();
            positioned_gui.pump_tokens(
                0.016,
                || (),
                |_, path| {
                    use paragon_core::gui::tree::observer::Walk;
                    let text = match path {
                        "GUITooltips.TooltipText" => Some("<header>Formula</header>(STR - 10) x 0.5".into()),
                        "GUITooltips.MinTooltipWidth" => Some("140".into()),
                        "GUITooltips.MaxTooltipWidth" => Some("230".into()),
                        "GUITooltips.TooltipType" => Some("2".into()),
                        "GUITooltips.HostX" => Some("400".into()),
                        "GUITooltips.HostY" => Some("300".into()),
                        "GUITooltips.HostWidth" => Some("16".into()),
                        "GUITooltips.HostHeight" => Some("16".into()),
                        "GUITooltips.HostAnchor" => Some("9".into()),
                        "GUITooltips.TooltipAnchor" => Some("6".into()),
                        "GUI.TooltipText" => Some(String::new()),
                        _ => None,
                    };
                    Walk { trail: 1, text }
                },
            );
        }
        let mut floating_pos: Option<(f64, f64, bool)> = None;
        let mut fixed_visible = false;
        positioned_gui.with_player(|player| {
            player.mutate_with_update_context(|context| {
                let Some(root) = context.stage.root_clip().and_then(DisplayObject::as_movie_clip) else {
                    return;
                };
                if let Some(fl) = find_named(root.into(), "FloatingTooltip_mc") {
                    floating_pos = Some((fl.x().to_pixels(), fl.y().to_pixels(), fl.visible()));
                }
                if let Some(fx) = find_named(root.into(), "FixedTooltip_mc") {
                    fixed_visible = fx.visible();
                }
            });
        });
        let (fx, fy, fvis) = floating_pos.expect("FloatingTooltip_mc not found");
        assert!(
            fvis && fx > 350.0 && fy > 250.0,
            "FloatingTooltip_mc must be visible near (416, 316), got ({fx}, {fy}, visible={fvis})"
        );
        assert!(
            !fixed_visible,
            "FixedTooltip_mc must stay hidden when GUI.TooltipText is empty"
        );
    }

    // 4. Verify `inject_horizontal_rule_export` exports `parchment_linebreak` cleanly into real `abilities.gfx`.
    let ab_raw = index.read("abilities.gfx").expect("read abilities.gfx");
    let (ab_swf, _) = gfx::to_swf(&ab_raw, &mut |_| None).expect("convert abilities.gfx");
    let patched =
        paragon_gui::patch::inject_horizontal_rule_export(&ab_swf, "parchment_linebreak", 220, [0x4A, 0x33, 0x1C])
            .expect("inject parchment_linebreak into abilities.gfx");
    assert!(
        paragon_gui::patch::exported_character(&patched, "parchment_linebreak").is_some(),
        "parchment_linebreak must be exported in patched abilities.gfx"
    );
}

/// Verifies on the real `tooltips.gfx` `FloatingTooltip` across font scales and tooltip widths that parenthesized
/// breakdown header totals generated by `deduplicate_breakdown_summary_lines` and `format_stat_breakdown_titled_html`
/// stay together as one indivisible unit in every locale (e.g. Czech `Odolnost proti mentálnímu poškození (21)` at
/// 1.15x font scale never strands `(` at the end of a line or splits a negative total after the minus sign).
#[test]
fn header_total_parens_stay_one_unit_across_locales_and_font_scales() {
    let game = paragon_assets::game_install();
    if !game.exists() {
        return;
    }
    let index = Arc::new(paragon_assets::Index::build(&game, None, None).expect("open game install"));
    let raw = index.read("tooltips.gfx").expect("read tooltips.gfx");
    let (swf, _) = gfx::to_swf(&raw, &mut |_| None).expect("convert tooltips.gfx");
    let fonts_raw = index
        .read("fonts_ru-ru.gfx")
        .or_else(|_| index.read("fonts_cs-cz.gfx"))
        .or_else(|_| index.read("fonts_en-us.gfx"))
        .expect("read fonts gfx");
    let (fonts_swf, _) = gfx::to_swf(&fonts_raw, &mut |_| None).expect("convert fonts");
    let fonts_swf = paragon_gui::fonts::with_font_lib_exports(&fonts_swf).expect("export font aliases");

    let neg_bd = StatBreakdown {
        property: 33,
        is_percent: true,
        base: 0.0,
        contributions: vec![StatContribution {
            kind: ContributionKind::Source,
            label: "Vulnerability Hex".into(),
            amount: -21.0,
            detail: None,
            bonus: None,
        }],
        raw_total: -21.0,
        total: -21.0,
        clamped_from: None,
    };
    let pos_bd = StatBreakdown {
        property: 33,
        is_percent: false,
        base: 0.0,
        contributions: vec![StatContribution {
            kind: ContributionKind::Source,
            label: "Magic".into(),
            amount: 21.0,
            detail: None,
            bonus: None,
        }],
        raw_total: 21.0,
        total: 21.0,
        clamped_from: None,
    };

    let cs_pos = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Odolnost proti mentálnímu poškození' value='21' tone='good'/>Desc.",
    );
    let cs_neg = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Odolnost proti mentálnímu poškození' value='-21%' tone='bad'/>Desc.",
    );
    let cs_neutral = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Odolnost proti mentálnímu poškození' value='21'/>Desc.",
    );
    let cs_section_pos = paragon_core::gui::detailed_stats::format_stat_breakdown_titled_html(
        "Odolnost proti mentálnímu poškození",
        &pos_bd,
        paragon_core::gui::detailed_stats::TooltipTheme::Dark,
    );
    let cs_section_neg = paragon_core::gui::detailed_stats::format_stat_breakdown_titled_html(
        "Odolnost proti mentálnímu poškození",
        &neg_bd,
        paragon_core::gui::detailed_stats::TooltipTheme::Dark,
    );
    let en_dw = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<header>Damage (main hand)</header><paragon-total title='Damage' value='22.8' tone='good'/>Desc.",
    );
    let ru_mres = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Проверка ментальной устойчивости' value='21' tone='good'/>Desc.",
    );
    let de_mres = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Geistige Widerstandsprobe' value='21' tone='good'/>Desc.",
    );
    let fr_mres = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Test de résistance mentale' value='21' tone='good'/>Desc.",
    );
    let pl_mres = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Test odporności psychicznej' value='21' tone='good'/>Desc.",
    );
    let hu_mres = paragon_core::gui::detailed_stats::deduplicate_breakdown_summary_lines(
        "<paragon-total title='Mentális ellenállás-próba' value='21' tone='good'/>Desc.",
    );

    let cases: [(&str, &str, &str); 11] = [
        ("cs_pos", &cs_pos, "(21)"),
        ("cs_neg", &cs_neg, "(\u{2013}21%)"),
        ("cs_neutral", &cs_neutral, "(21)"),
        ("cs_section_pos", &cs_section_pos, "(21)"),
        ("cs_section_neg", &cs_section_neg, "(\u{2013}21%)"),
        ("en_dw", &en_dw, "(22.8)"),
        ("ru_mres", &ru_mres, "(21)"),
        ("de_mres", &de_mres, "(21)"),
        ("fr_mres", &fr_mres, "(21)"),
        ("pl_mres", &pl_mres, "(21)"),
        ("hu_mres", &hu_mres, "(21)"),
    ];

    for font_scale in [1.0, 1.15, 1.5] {
        let scaled_fonts =
            paragon_gui::fonts::scale_fonts_in_swf(&fonts_swf, font_scale).unwrap_or_else(|| fonts_swf.clone());
        let scaled_swf =
            paragon_gui::fonts::scale_movie_fonts_and_edit_texts(&swf, font_scale).unwrap_or_else(|| swf.clone());
        let files_index = index.clone();
        let files = Box::new(move |url: &str| {
            let file = url.rsplit('/').next().unwrap_or("");
            let bytes = files_index.read(&file.replace(".swf", ".gfx")).ok()?;
            gfx::to_swf(&bytes, &mut |_| None).ok().map(|(s, _)| Arc::from(s))
        });
        let renderer = NullRenderer::new(ViewportDimensions {
            width: 1024,
            height: 768,
            scale_factor: 1.0,
        });
        let mut gui = Gui::new_with_scale_factor(
            Box::new(renderer),
            &scaled_swf,
            "tooltips.swf",
            (1024, 768),
            files,
            Some(Box::new(TooltipHost {
                tooltip_text: String::new(),
            })),
            &[],
            MovieScaleMode::NoScale,
            1.0,
        )
        .expect("create tooltips gui");
        gui.register_global_font_library(&scaled_fonts);
        for _ in 0..3 {
            gui.tick(1.0 / 60.0);
        }
        gui.with_player(|player| {
            player.mutate_with_update_context(|context| {
                let root = context.stage.root_clip().and_then(DisplayObject::as_movie_clip).unwrap();
                let obj = find_floating_text(root.into()).unwrap();
                let et = obj.as_edit_text().unwrap();
                et.set_is_html(true);
                et.set_multiline(true, context);
                et.set_word_wrap(true, context);

                for (name, html, expected_unit) in cases {
                    let rendered = html.replace("<header>", "<font size='14'>").replace(
                        "</header>",
                        "</font>\n<img src='tooltip_linebreak' align='baseline' vspace='12'/>\n",
                    );
                    for width in 140..=260 {
                        et.set_width(context, f64::from(width));
                        et.set_html_text(&ruffle_core::string::WString::from_utf8(&rendered), context);
                        let lines: Vec<String> = (0..et.layout_lines())
                            .map(|i| {
                                et.line_text(i)
                                    .map_or_default(|w| w.to_utf8_lossy().into_owned())
                                    .trim_end_matches(['\r', '\n'])
                                    .to_owned()
                            })
                            .collect();
                        assert!(
                            lines.iter().any(|l| l.contains(expected_unit)),
                            "case `{name}` at font_scale={font_scale}, width={width} split `{expected_unit}` across lines: {lines:?} (html={html})"
                        );
                    }
                }
            });
        });
    }
}
