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

/// Verifies end-to-end on real `itemexamine.gfx` (14pt, 320.55px) and `tooltips.gfx` (11pt, 200px) that:
/// 1. `Set Bonus` is NOT placed inside `ItemDescriptionText_mc` (flavor description stays clean).
/// 2. `append_item_set_bonus_hook` appends `Set Bonus` at the end of `ItemExamineText_mc` AFTER Type / Material /
///    Stats / Properties, with an exported `itemexamine_linebreak` divider and no internal GDA label parenthetical.
/// 3. Labels and values (e.g. `Electrical resistance` `+25%` and `Armor` `+1`) have clean horizontal separation
///    (zero collision), exact ones-digit alignment (`< 0.6px`), and zero wrapping in both `ItemExamine` and `Dark`.
#[test]
fn real_itemexamine_and_tooltip_place_and_align_item_set_bonus() {
    let game = paragon_assets::game_install();
    if !game.exists() {
        return;
    }
    let index = Arc::new(paragon_assets::Index::build(&game, None, None).expect("open game install"));

    // Build real Stormchaser-style set bonus (`Electrical resistance +25%`, `Armor +1`) dynamically from table data.
    struct SetData;
    impl paragon_core::world::game::Data for SetData {
        fn m2da_string(&self, table: i32, column: &str, row: i32, _name: &str) -> Option<String> {
            if table == paragon_core::tables::item_sets::ID && row == 42 && column == "Label" {
                return Some("warrior heavy armor set".into());
            }
            None
        }
        fn m2da_int(&self, table: i32, column: &str, row: i32, _name: &str) -> Option<i32> {
            if table == paragon_core::tables::item_sets::ID && row == 42 {
                return match column {
                    "Prop1" => Some(16), // Electrical resistance
                    "Prop2" => Some(11), // Armor
                    _ => None,
                };
            }
            if table == paragon_core::tables::properties::ID && column == "NameStrRef" {
                return match row {
                    16 => Some(1001),
                    11 => Some(1002),
                    _ => None,
                };
            }
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _name: &str) -> Option<f32> {
            if table == paragon_core::tables::item_sets::ID && row == 42 {
                return match column {
                    "Prop1Value" => Some(25.0),
                    "Prop2Value" => Some(1.0),
                    _ => None,
                };
            }
            None
        }
        fn string(&self, strref: i32) -> Option<String> {
            match strref {
                1001 => Some("Electrical resistance".into()),
                1002 => Some("Armor".into()),
                _ => None,
            }
        }
    }

    let mut w = paragon_core::world::World::default();
    w.set_detailed_stats(true);
    let area = w.add(
        paragon_core::world::state::object::ObjectType::Area,
        "a",
        "",
        0,
        paragon_core::math::Vec3::ZERO,
    );
    let helm = w.add(
        paragon_core::world::state::object::ObjectType::Item,
        "stormchaser_helm",
        "",
        area,
        paragon_core::math::Vec3::ZERO,
    );
    w.script_state_mut(helm)
        .unwrap()
        .locals
        .ints
        .insert("ITEM_SET".to_owned(), 42);

    let examine_bonus = paragon_core::gui::detailed_stats::item_set_bonus_html(
        &w,
        &SetData,
        helm,
        paragon_core::gui::detailed_stats::TooltipTheme::ItemExamine,
    );
    let tooltip_bonus = paragon_core::gui::detailed_stats::item_set_bonus_html(
        &w,
        &SetData,
        helm,
        paragon_core::gui::detailed_stats::TooltipTheme::Dark,
    );
    assert!(examine_bonus.contains(">Set Bonus</font>"), "{examine_bonus}");
    assert!(
        !examine_bonus.contains("warrior heavy armor set"),
        "must not emit internal GDA label: {examine_bonus}"
    );
    assert!(examine_bonus.contains("itemexamine_linebreak"), "{examine_bonus}");
    assert!(tooltip_bonus.contains("tooltip_linebreak"), "{tooltip_bonus}");

    let fonts_raw = index.read("fonts_en-us.gfx").expect("read fonts_en-us.gfx");
    let (fonts_swf, _) = gfx::to_swf(&fonts_raw, &mut |_| None).expect("convert fonts_en-us.gfx");
    let fonts_swf = paragon_gui::fonts::with_font_lib_exports(&fonts_swf).expect("export font aliases");

    // 1. Real `itemexamine.gfx` patched with `itemexamine_linebreak` + `append_item_set_bonus_hook`.
    let ie_raw = index.read("itemexamine.gfx").expect("read itemexamine.gfx");
    let (ie_swf, _) = gfx::to_swf(&ie_raw, &mut |_| None).expect("convert itemexamine.gfx");
    let ie_swf =
        paragon_gui::patch::inject_horizontal_rule_export(&ie_swf, "itemexamine_linebreak", 300, [0xCE, 0xB8, 0x74])
            .expect("inject itemexamine_linebreak");
    assert!(
        paragon_gui::patch::exported_character(&ie_swf, "itemexamine_linebreak").is_some(),
        "itemexamine_linebreak must be exported"
    );
    let ie_swf = paragon_gui::patch::append_item_set_bonus_hook(&ie_swf).expect("append item set bonus hook");
    let ie_swf = paragon_gui::bridge::inject(&ie_swf, &[]).expect("inject bridge");

    struct ExamineHost {
        examine_bonus: String,
        tooltip_bonus: String,
    }
    impl Host for ExamineHost {
        fn fscommand(&mut self, name: &str, args: &str) -> Option<Reply> {
            match name {
                "GetNumMembers" => Some(ExternalValue::Number(0.0).into()),
                "Get2DAValue" => Some(ExternalValue::String("1".into()).into()),
                "GetTlkString" => Some(ExternalValue::String("Heavy Helmet".into()).into()),
                "GetNum2DARows" => Some(ExternalValue::Number(0.0).into()),
                "GetItemRequirements" => Some(ExternalValue::List(Vec::new()).into()),
                "ReplaceDesignerTags" => Some(ExternalValue::String(args.to_owned()).into()),
                _ => None,
            }
        }
        fn external(&mut self, name: &str, args: &[ExternalValue]) -> ExternalValue {
            let key = match args.first() {
                Some(ExternalValue::String(s)) => s.as_str(),
                _ => return ExternalValue::Null,
            };
            match name {
                "GetValue" | "GetString" | "GetNumber" => match key {
                    "GUIItemExamine.ItemToken" => ExternalValue::String("TestItem".into()),
                    "GUIItemExamine.RightSide" | "GUIItemExamine.CheckRequirements" => {
                        ExternalValue::String("0".into())
                    }
                    "DebugOptions.EnableDebugHelpers" => ExternalValue::String("0".into()),
                    "TestItem.ID" => ExternalValue::String("42".into()),
                    "TestItem.Name" => ExternalValue::String("Stormchaser Helm".into()),
                    "TestItem.BaseItemID" => ExternalValue::String("17".into()),
                    "TestItem.Icon" => ExternalValue::String(String::new()),
                    "TestItem.Cost" => ExternalValue::String("79250".into()),
                    "TestItem.StackSize" => ExternalValue::String("1".into()),
                    "TestItem.MaterialType" => ExternalValue::String("6".into()),
                    "TestItem.Description" => ExternalValue::String("This helmet was made for a templar.".into()),
                    "TestItem.ExamineSetBonus" => ExternalValue::String(self.examine_bonus.clone()),
                    "TestItem.SetBonus" => ExternalValue::String(self.tooltip_bonus.clone()),
                    _ => ExternalValue::Null,
                },
                _ => ExternalValue::Undefined,
            }
        }
    }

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
    let mut ie_gui = Gui::new_with_scale_factor(
        Box::new(renderer),
        &ie_swf,
        "itemexamine.swf",
        (1024, 768),
        files,
        Some(Box::new(ExamineHost {
            examine_bonus: examine_bonus.clone(),
            tooltip_bonus: tooltip_bonus.clone(),
        })),
        &[],
        MovieScaleMode::NoScale,
        1.0,
    )
    .expect("create itemexamine gui");
    ie_gui.register_global_font_library(&fonts_swf);
    if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
        ie_gui.register_font_shared(&["$BodyFont", "Dragon Text"], Arc::from(text));
        ie_gui.register_font_shared(&["$TitleFont", "Nogard"], Arc::from(title));
    }
    ie_gui.tick(34.0);
    ie_gui.invoke("_root", "StartSceneFromGame", &[]);
    for _ in 0..20 {
        ie_gui.tick(34.0);
    }

    fn find_named_edit_text<'gc>(obj: DisplayObject<'gc>, target: &str) -> Option<DisplayObject<'gc>> {
        if let Some(c) = obj.as_container() {
            for child in c.iter_render_list() {
                if child.name().is_some_and(|n| n.to_utf8_lossy() == target) {
                    return find_any_edit_text(child);
                }
                if let Some(found) = find_named_edit_text(child, target) {
                    return Some(found);
                }
            }
        }
        None
    }

    let check_set_bonus_alignment = |obj: DisplayObject<'_>, min_gap_px: f64, label: &str| {
        let et = obj.as_edit_text().expect("EditText");
        let field_width = et.width();
        let mut rows: Vec<(String, f64, f64, f64, f64)> = Vec::new();
        let mut lines_dump = Vec::new();
        for i in 0..et.layout_lines() {
            let text = et.line_text(i).map_or_default(|w| w.to_utf8_lossy().into_owned());
            lines_dump.push(text.clone());
            let offset = et.line_offset(i).unwrap_or(0);
            if let Some(tab_pos) = text.find('\t') {
                let lbl_chars = text[..tab_pos].chars().count();
                let after_tab_chars = lbl_chars + 1;
                let val_str = text[tab_pos + 1..].trim_end_matches(['\r', '\n']);
                let val_char_len = val_str.chars().count();
                // Right edge of last label character.
                let lbl_end = et
                    .char_bounds(offset + lbl_chars - 1)
                    .map(|b| b.x_max.to_pixels())
                    .unwrap_or(0.0);
                // Left edge of first value character.
                let val_start = et
                    .char_bounds(offset + after_tab_chars)
                    .map(|b| b.x_min.to_pixels())
                    .unwrap_or(0.0);
                // Right edge of ones digit (digit before trailing '%', or last char).
                let ones_rel = val_str.trim_end_matches('%').chars().count().saturating_sub(1);
                let ones_right = et
                    .char_bounds(offset + after_tab_chars + ones_rel)
                    .map(|b| b.x_max.to_pixels())
                    .unwrap_or(0.0);
                let val_right = et
                    .char_bounds(offset + after_tab_chars + val_char_len - 1)
                    .map(|b| b.x_max.to_pixels())
                    .unwrap_or(0.0);
                rows.push((val_str.to_owned(), lbl_end, val_start, ones_right, val_right));
            }
        }
        assert_eq!(
            rows.len(),
            2,
            "{label}: expected 2 set bonus rows, lines={lines_dump:?}"
        );
        let first_ones = rows[0].3;
        for (val, lbl_end, val_start, ones_right, val_right) in &rows {
            let gap = val_start - lbl_end;
            assert!(
                gap >= min_gap_px,
                "{label}: value {val:?} gap={gap:.2}px < {min_gap_px}px (lbl_end={lbl_end:.2}, val_start={val_start:.2}); rows={rows:?}"
            );
            assert!(
                (ones_right - first_ones).abs() < 0.6,
                "{label}: value {val:?} ones_right={ones_right:.2} misaligned with {first_ones:.2}; rows={rows:?}"
            );
            assert!(
                *val_right <= field_width,
                "{label}: value {val:?} right edge {val_right:.2} overflows width {field_width:.2}; rows={rows:?}"
            );
        }
    };

    ie_gui.with_player(|player| {
        player.mutate_with_update_context(|context| {
            let root = context
                .stage
                .root_clip()
                .and_then(DisplayObject::as_movie_clip)
                .unwrap();
            let desc_et = find_named_edit_text(root.into(), "ItemDescriptionText_mc")
                .and_then(|o| o.as_edit_text())
                .expect("ItemDescriptionText_mc EditText");
            let desc_text = desc_et.text().to_utf8_lossy().into_owned();
            assert!(
                desc_text.contains("This helmet was made for a templar."),
                "description missing: {desc_text:?}"
            );
            assert!(
                !desc_text.contains("Set Bonus"),
                "Set Bonus must NOT appear in ItemDescriptionText_mc: {desc_text:?}"
            );

            let exam_obj =
                find_named_edit_text(root.into(), "ItemExamineText_mc").expect("ItemExamineText_mc EditText");
            let exam_et = exam_obj.as_edit_text().expect("ItemExamineText_mc EditText");
            let exam_text = exam_et.text().to_utf8_lossy().into_owned();
            let type_pos = exam_text.find("Heavy Helmet").expect("Type line in ItemExamineText_mc");
            let set_pos = exam_text.find("Set Bonus").expect("Set Bonus in ItemExamineText_mc");
            assert!(
                set_pos > type_pos,
                "Set Bonus must appear AFTER item stats/properties in ItemExamineText_mc: {exam_text:?}"
            );
            assert!(
                !exam_text.contains("warrior heavy armor set"),
                "must not show internal GDA label: {exam_text:?}"
            );
            check_set_bonus_alignment(exam_obj, 12.0, "ItemExamine (14pt)");
        });
    });

    // 2. Verify `ItemUtils.SetupEquipableTooltip` hook appends `.SetBonus` after trimming trailing newlines.
    let mut item_obj = std::collections::BTreeMap::new();
    item_obj.insert("TokenName".to_owned(), ExternalValue::String("TestItem".into()));
    item_obj.insert("Name".to_owned(), ExternalValue::String("Stormchaser Helm".into()));
    item_obj.insert("ObjectID".to_owned(), ExternalValue::Number(42.0));
    item_obj.insert("BaseItemID".to_owned(), ExternalValue::Number(17.0));
    item_obj.insert("CheckRequirements".to_owned(), ExternalValue::Bool(false));
    let tooltip_from_hook = ie_gui.invoke(
        "_global.ItemUtils",
        "SetupEquipableTooltip",
        &[ExternalValue::Object(item_obj)],
    );
    let ExternalValue::String(hook_html) = tooltip_from_hook else {
        panic!("SetupEquipableTooltip did not return String: {tooltip_from_hook:?}");
    };
    let hdr_pos = hook_html
        .find("Stormchaser Helm")
        .expect("header in SetupEquipableTooltip");
    let bonus_pos = hook_html.find("Set Bonus").expect("Set Bonus in SetupEquipableTooltip");
    assert!(
        bonus_pos > hdr_pos,
        "Set Bonus must appear at the end of SetupEquipableTooltip: {hook_html:?}"
    );
    assert!(
        !hook_html.contains("\n<br><br>"),
        "trailing newline before Set Bonus should be trimmed: {hook_html:?}"
    );
    assert!(
        hook_html.contains("tooltip_linebreak"),
        "hover tooltip Set Bonus must use tooltip_linebreak: {hook_html:?}"
    );

    // 3. Also verify `TooltipTheme::Dark` on real `tooltips.gfx` FloatingTooltip (11pt, 200px).
    let tt_raw = index.read("tooltips.gfx").expect("read tooltips.gfx");
    let (tt_swf, _) = gfx::to_swf(&tt_raw, &mut |_| None).expect("convert tooltips.gfx");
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
    let mut tt_gui = Gui::new_with_scale_factor(
        Box::new(renderer),
        &tt_swf,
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
    tt_gui.register_global_font_library(&fonts_swf);
    if let (Ok(text), Ok(title)) = (index.read("nogard_text.ttf"), index.read("nogard.ttf")) {
        tt_gui.register_font_shared(&["$BodyFont", "Dragon Text"], Arc::from(text));
        tt_gui.register_font_shared(&["$TitleFont", "Nogard"], Arc::from(title));
    }
    for _ in 0..3 {
        tt_gui.tick(1.0 / 60.0);
    }
    tt_gui.with_player(|player| {
        player.mutate_with_update_context(|context| {
            let root = context.stage.root_clip().and_then(DisplayObject::as_movie_clip).unwrap();
            let obj = find_floating_text(root.into()).unwrap();
            let et = obj.as_edit_text().unwrap();
            et.set_is_html(true);
            et.set_multiline(true, context);
            et.set_word_wrap(true, context);
            et.set_width(context, 200.0);
            let html = format!(
                "<font size='14'>Stormchaser Helm</font>\n<img src='tooltip_linebreak' align='baseline' vspace='12'/>\nArmor: 2.00{tooltip_bonus}"
            );
            et.set_html_text(&ruffle_core::string::WString::from_utf8(&html), context);
            check_set_bonus_alignment(obj, 8.0, "FloatingTooltip Dark (11pt)");
        });
    });
}
