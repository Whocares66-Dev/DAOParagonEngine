//! Authentic `DAOTurnBased` Creature Stat Sheet tooltip panel shown on Turn Order medallion hover.
//!
//! Matches `DAOTurnBased/ui/turnorder/frame_1/DoAction.as` & `src/core/Sheet.cpp`:
//! - Anchored in the bottom-right corner above the quickbar (`right: 8px, bottom: 54px`)
//! - Framed with Dragon Age's own `Tooltips_I26` 9-sliced translucent glow box
//! - Header: 64×64 circular portrait medallion with live curved HP & Mana/Stamina arcs, creature
//!   name in rank/title color (`#FBFBC9`), `Level N`, and class names
//! - Five Character Record sections separated by subtle gold rules (`#CEB874` at 60%):
//!   `Stats`, `Attributes`, `Offense`, `Defense`, and `Resistances` (with green `#55FF22` buff and
//!   red `#CC0000` debuff tones)

use std::collections::HashMap;

use paragon_plugin::combat::{CreatureSheetFacts, SheetPropertyValue, WeaponKind};
use paragon_plugin::prelude::*;

use crate::plugin::bar_ui::swept_arc_handle;
use crate::plugin::state::TurnHudState;

const SHEET_W: f32 = 372.0;
const SHEET_PORTRAIT: f32 = 62.0;

// Exact property IDs from `DAOTurnBased/src/core/Sheet.cpp` (`properties.gda`).
const PROP_STRENGTH: i32 = 1;
const PROP_DEXTERITY: i32 = 2;
const PROP_WILLPOWER: i32 = 3;
const PROP_MAGIC: i32 = 4;
const PROP_CUNNING: i32 = 5;
const PROP_CONSTITUTION: i32 = 6;
const PROP_HEALTH: i32 = 7;
const PROP_ENERGY: i32 = 8;
const PROP_ATTACK: i32 = 9;
const PROP_DEFENSE: i32 = 10;
const PROP_ARMOR: i32 = 11;
const PROP_SPELLPOWER: i32 = 13;
const PROP_MELEE_CRIT: i32 = 21;
const PROP_RANGED_CRIT: i32 = 23;
const PROP_OFF_HAND_DAMAGE: i32 = 49;
const PROP_MAIN_HAND_DAMAGE: i32 = 50;
const PROP_PENETRATION: i32 = 53;

const UI_MAP_RESIST_CHECKS: i32 = 1;
const UI_MAP_ELEMENTAL: i32 = 3;

#[derive(Component)]
pub struct CreatureSheetRoot;

#[derive(Clone, Copy, PartialEq, Eq)]
enum StatTone {
    Plain,
    Raised,
    Lowered,
}

struct StatRow {
    label: String,
    value: String,
    tone: StatTone,
}

struct SheetSection {
    title: &'static str,
    left_count: usize,
    rows: Vec<StatRow>,
}

/// Shows or updates the Creature Stat Sheet whenever the player hovers a medallion in the Turn
/// Order Bar.
pub fn sync_creature_sheet(world: &mut World) {
    if !world.contains_resource::<ActiveModule>() {
        return;
    }
    let hovered = world.resource::<TurnHudState>().hovered_fighter;
    let last_id = world.resource::<TurnHudState>().last_sheet_id;

    let Some(target_id) = hovered else {
        if let Some(root) = world.resource_mut::<TurnHudState>().sheet_root.take() {
            world.despawn(root);
        }
        world.resource_mut::<TurnHudState>().last_sheet_id = None;
        world.resource_mut::<TurnHudState>().hovered_sheet = None;
        return;
    };

    if last_id == Some(target_id) && world.resource::<TurnHudState>().sheet_root.is_some() {
        return;
    }

    let tables = world.resource::<ModTables>().clone();
    let facts = {
        let rules = ParagonWorld::from_ecs(world);
        read_creature_sheet(rules, &tables, target_id)
    };
    let Some(facts) = facts else {
        return;
    };

    // Request any class icons so `ModUiArt` loads their `.dds` textures from the game install.
    {
        let mut art = world.resource_mut::<ModUiArt>();
        for (_, icon) in &facts.classes {
            if !icon.is_empty() {
                art.request_sprite(icon);
            }
        }
    }

    let (
        font_heading,
        font_body,
        spr_tooltip,
        spr_back,
        spr_ring,
        spr_mana_track,
        spr_stam_track,
        class_icons,
        portrait,
    ) = {
        let art = world.resource::<ModUiArt>();
        let portraits = world.resource::<ModPortraits>();
        let icons: Vec<(String, Option<Handle<Image>>)> = facts
            .classes
            .iter()
            .map(|(cname, icon)| (cname.clone(), (!icon.is_empty()).then(|| art.sprite(icon)).flatten()))
            .collect();
        (
            art.font_heading(),
            art.font_body(),
            art.sprite("Tooltips_I26"),
            art.sprite("Portraits_IC2"),
            art.sprite("Portraits_I3C"),
            art.sprite("Portraits_I58"),
            art.sprite("Portraits_I55"),
            icons,
            portraits.circular_image(target_id),
        )
    };
    let body_font = font_body.or_else(|| font_heading.clone());

    let hp_row = find_prop(&facts, PROP_HEALTH);
    let en_row = find_prop(&facts, PROP_ENERGY);
    let hp_frac = hp_row
        .filter(|r| r.total > 0.0)
        .map_or(1.0, |r| (r.current / r.total).clamp(0.0, 1.0));
    let en_frac = en_row
        .filter(|r| r.total > 0.0)
        .map_or(1.0, |r| (r.current / r.total).clamp(0.0, 1.0));

    // Build live swept arcs for the sheet's header medallion (matching `DoAction.as:2356`).
    let (hp_arc, en_arc) = world.resource_scope(|world, art: Mut<ModUiArt>| {
        let mut arc_cache: HashMap<(&'static str, u8, bool), Handle<Image>> = HashMap::new();
        if let Some(mut imgs) = world.get_resource_mut::<Assets<Image>>() {
            let hp = swept_arc_handle(&art, &mut imgs, &mut arc_cache, "Portraits_I41", hp_frac, true);
            let en_spr = if facts.is_mage {
                "Portraits_I52"
            } else {
                "Portraits_I5B"
            };
            let en = swept_arc_handle(&art, &mut imgs, &mut arc_cache, en_spr, en_frac, false);
            (hp, en)
        } else {
            (None, None)
        }
    });

    if let Some(old) = world.resource_mut::<TurnHudState>().sheet_root.take() {
        world.despawn(old);
    }

    let sections = build_sections(&facts);
    let title_color = Color::srgb(0.984, 0.984, 0.788); // #FBFBC9 (SHEET_TITLE)
    let text_color = Color::srgb(0.808, 0.722, 0.455); // #CEB874 (SHEET_TEXT)
    let rule_color = Color::srgba(0.808, 0.722, 0.455, 0.45);
    let level_line = format!("Level {}", facts.level);

    // Outer container anchored bottom-right above the quickbar (`DoAction.as:2315-2378`).
    let mut root_cmd = world.spawn((
        CreatureSheetRoot,
        GlobalZIndex(120),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(10.0),
            bottom: Val::Px(54.0),
            width: Val::Px(SHEET_W),
            flex_direction: FlexDirection::Column,
            padding: UiRect::all(Val::Px(24.0)),
            row_gap: Val::Px(6.0),
            ..default()
        },
    ));

    if let Some(tooltip_tex) = spr_tooltip {
        // Authentic `Tooltips_I26` (80×72) with its exact DAO 9-slice border (24px inset) — soft
        // pale-gold outer glow + rounded 80% translucent black interior, zero harsh hard border!
        root_cmd.insert(
            ImageNode::new(tooltip_tex).with_mode(NodeImageMode::Sliced(TextureSlicer {
                border: BorderRect::all(24.0),
                center_scale_mode: SliceScaleMode::Stretch,
                sides_scale_mode: SliceScaleMode::Stretch,
                max_corner_scale: 1.0,
            })),
        );
    } else {
        root_cmd.insert((
            BackgroundColor(Color::srgba(0.03, 0.03, 0.03, 0.84)),
            BorderColor::all(Color::srgba(0.97, 0.95, 0.71, 0.25)),
        ));
    }

    let root = root_cmd
        .with_children(|panel| {
            // Header row: 62×62 medallion with live HP/Mana arcs + Name, Level, Classes
            panel
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(12.0),
                    margin: UiRect::bottom(Val::Px(4.0)),
                    ..default()
                })
                .with_children(|hdr| {
                    // Medallion
                    hdr.spawn(Node {
                        width: Val::Px(SHEET_PORTRAIT),
                        height: Val::Px(SHEET_PORTRAIT),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        ..default()
                    })
                    .with_children(|m| {
                        let inner = SHEET_PORTRAIT * 0.80;
                        if let Some(ref back) = spr_back {
                            m.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: Val::Px(inner),
                                    height: Val::Px(inner),
                                    ..default()
                                },
                                ImageNode::new(back.clone()),
                            ));
                        }
                        if let Some(ref p) = portrait {
                            m.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: Val::Px(inner),
                                    height: Val::Px(inner),
                                    ..default()
                                },
                                ImageNode::new(p.clone()),
                            ));
                        }
                        let track_spr = if facts.is_mage {
                            &spr_mana_track
                        } else {
                            &spr_stam_track
                        };
                        if let Some(track) = track_spr {
                            m.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: Val::Px(SHEET_PORTRAIT),
                                    height: Val::Px(SHEET_PORTRAIT),
                                    ..default()
                                },
                                ImageNode::new(track.clone()),
                            ));
                        }
                        if let Some(ref hp) = hp_arc {
                            m.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: Val::Px(SHEET_PORTRAIT),
                                    height: Val::Px(SHEET_PORTRAIT),
                                    ..default()
                                },
                                ImageNode::new(hp.clone()),
                            ));
                        }
                        if let Some(ref en) = en_arc {
                            m.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: Val::Px(SHEET_PORTRAIT),
                                    height: Val::Px(SHEET_PORTRAIT),
                                    ..default()
                                },
                                ImageNode::new(en.clone()),
                            ));
                        }
                        if let Some(ref ring) = spr_ring {
                            m.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    width: Val::Px(SHEET_PORTRAIT),
                                    height: Val::Px(SHEET_PORTRAIT),
                                    ..default()
                                },
                                ImageNode::new(ring.clone()),
                            ));
                        }
                    });

                    // Name, Level, Classes
                    hdr.spawn(Node {
                        flex_direction: FlexDirection::Column,
                        row_gap: Val::Px(2.0),
                        flex_grow: 1.0,
                        ..default()
                    })
                    .with_children(|meta| {
                        meta.spawn((
                            Text::new(facts.name.clone()),
                            ModUiArt::make_text_font(font_heading.as_ref(), 17.5),
                            TextColor(title_color),
                        ));
                        meta.spawn((
                            Text::new(level_line),
                            ModUiArt::make_text_font(body_font.as_ref(), 12.0),
                            TextColor(text_color),
                        ));
                        if !class_icons.is_empty() {
                            meta.spawn(Node {
                                flex_direction: FlexDirection::Row,
                                flex_wrap: FlexWrap::Wrap,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(10.0),
                                row_gap: Val::Px(4.0),
                                margin: UiRect::top(Val::Px(2.0)),
                                ..default()
                            })
                            .with_children(|row| {
                                for (cname, icon_handle) in &class_icons {
                                    row.spawn(Node {
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(4.0),
                                        ..default()
                                    })
                                    .with_children(|chip| {
                                        if let Some(img) = icon_handle {
                                            chip.spawn((
                                                Node {
                                                    width: Val::Px(20.0),
                                                    height: Val::Px(20.0),
                                                    ..default()
                                                },
                                                ImageNode::new(img.clone()),
                                            ));
                                        }
                                        chip.spawn((
                                            Text::new(cname.clone()),
                                            ModUiArt::make_text_font(body_font.as_ref(), 11.5),
                                            TextColor(text_color),
                                        ));
                                    });
                                }
                            });
                        }
                    });
                });

            // Character Record sections: Stats, Attributes, Offense, Defense, Resistances
            for section in &sections {
                if section.rows.is_empty() {
                    continue;
                }
                // Subtle gold horizontal rule
                panel.spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(1.0),
                        margin: UiRect::vertical(Val::Px(2.0)),
                        ..default()
                    },
                    BackgroundColor(rule_color),
                ));
                panel.spawn((
                    Text::new(section.title),
                    ModUiArt::make_text_font(font_heading.as_ref(), 13.5),
                    TextColor(title_color),
                ));

                let left_rows = &section.rows[..section.left_count.min(section.rows.len())];
                let right_rows = &section.rows[section.left_count.min(section.rows.len())..];

                if right_rows.is_empty() {
                    // Single-column section (Stats, Defense, single-hand Offense)
                    panel
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            width: Val::Percent(52.0),
                            row_gap: Val::Px(2.0),
                            ..default()
                        })
                        .with_children(|col| {
                            for row in left_rows {
                                spawn_stat_row(col, row, body_font.as_ref(), text_color);
                            }
                        });
                } else {
                    // Two-column section (Attributes, dual-wield Offense, Resistances)
                    panel
                        .spawn(Node {
                            flex_direction: FlexDirection::Row,
                            width: Val::Percent(100.0),
                            column_gap: Val::Px(16.0),
                            ..default()
                        })
                        .with_children(|cols| {
                            cols.spawn(Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.0,
                                flex_basis: Val::Percent(50.0),
                                row_gap: Val::Px(2.0),
                                ..default()
                            })
                            .with_children(|col| {
                                for row in left_rows {
                                    spawn_stat_row(col, row, body_font.as_ref(), text_color);
                                }
                            });
                            cols.spawn(Node {
                                flex_direction: FlexDirection::Column,
                                flex_grow: 1.0,
                                flex_basis: Val::Percent(50.0),
                                row_gap: Val::Px(2.0),
                                ..default()
                            })
                            .with_children(|col| {
                                for row in right_rows {
                                    spawn_stat_row(col, row, body_font.as_ref(), text_color);
                                }
                            });
                        });
                }
            }
        })
        .id();

    let mut hud = world.resource_mut::<TurnHudState>();
    hud.sheet_root = Some(root);
    hud.last_sheet_id = Some(target_id);
    hud.hovered_sheet = Some(facts);
}

fn spawn_stat_row(parent: &mut ChildSpawner, row: &StatRow, font: Option<&Handle<Font>>, plain: Color) {
    let val_color = match row.tone {
        StatTone::Plain => plain,
        StatTone::Raised => Color::srgb(0.333, 1.0, 0.133), // #55FF22
        StatTone::Lowered => Color::srgb(0.80, 0.0, 0.0),   // #CC0000
    };
    parent
        .spawn(Node {
            flex_direction: FlexDirection::Row,
            justify_content: JustifyContent::SpaceBetween,
            width: Val::Percent(100.0),
            column_gap: Val::Px(6.0),
            ..default()
        })
        .with_children(|r| {
            r.spawn((
                Text::new(row.label.clone()),
                ModUiArt::make_text_font(font, 11.5),
                TextColor(plain),
            ));
            r.spawn((
                Text::new(row.value.clone()),
                ModUiArt::make_text_font(font, 11.5),
                TextColor(val_color),
            ));
        });
}

fn find_prop(facts: &CreatureSheetFacts, id: i32) -> Option<&SheetPropertyValue> {
    facts.properties.iter().find(|p| p.id == id)
}

fn clean_label(raw: &str) -> String {
    raw.replace("<percent/>", "").trim().to_owned()
}

fn format_num(value: f32, precision: i32) -> String {
    let p = precision.clamp(0, 2) as usize;
    if p == 0 {
        format!("{}", value.round() as i32)
    } else {
        format!("{value:.p$}")
    }
}

fn tone_of(value: f32, precision: i32) -> StatTone {
    let scale = 10.0f32.powi(precision.clamp(0, 2));
    let rounded = (value * scale).round();
    if rounded > 0.0 {
        StatTone::Raised
    } else if rounded < 0.0 {
        StatTone::Lowered
    } else {
        StatTone::Plain
    }
}

fn push_stat(rows: &mut Vec<StatRow>, facts: &CreatureSheetFacts, id: i32) {
    if let Some(p) = find_prop(facts, id) {
        rows.push(StatRow {
            label: clean_label(&p.label),
            value: format_num(p.total, p.precision),
            tone: tone_of(p.modifier, p.precision),
        });
    }
}

fn build_sections(facts: &CreatureSheetFacts) -> Vec<SheetSection> {
    // 1. Stats (Health, Mana/Stamina)
    let mut stats_rows = Vec::new();
    if let Some(hp) = find_prop(facts, PROP_HEALTH) {
        stats_rows.push(StatRow {
            label: clean_label(&hp.label),
            value: format!(
                "{} / {}",
                format_num(hp.current, hp.precision),
                format_num(hp.total, hp.precision)
            ),
            tone: StatTone::Plain,
        });
    }
    if let Some(en) = find_prop(facts, PROP_ENERGY) {
        stats_rows.push(StatRow {
            label: facts.energy_word.clone(),
            value: format!(
                "{} / {}",
                format_num(en.current, en.precision),
                format_num(en.total, en.precision)
            ),
            tone: StatTone::Plain,
        });
    }
    let stats = SheetSection {
        title: "Stats",
        left_count: stats_rows.len(),
        rows: stats_rows,
    };

    // 2. Attributes (exact DAOTurnBased column order: STR/DEX/MAG | CON/CUN/WIL)
    let mut attr_rows = Vec::new();
    for id in [
        PROP_STRENGTH,
        PROP_DEXTERITY,
        PROP_MAGIC,
        PROP_CONSTITUTION,
        PROP_CUNNING,
        PROP_WILLPOWER,
    ] {
        push_stat(&mut attr_rows, facts, id);
    }
    let attributes = SheetSection {
        title: "Attributes",
        left_count: 3,
        rows: attr_rows,
    };

    // 3. Offense
    let dual = facts.off_hand_kind != WeaponKind::None;
    let crits = facts.main_hand_kind != WeaponKind::Magic;
    let crit_id = if facts.main_hand_kind == WeaponKind::Ranged {
        PROP_RANGED_CRIT
    } else {
        PROP_MELEE_CRIT
    };
    let mut main_rows = Vec::new();
    if find_prop(facts, PROP_MAIN_HAND_DAMAGE).is_some_and(|p| p.total > 0.0) {
        push_stat(&mut main_rows, facts, PROP_MAIN_HAND_DAMAGE);
    }
    if crits && let Some(p) = find_prop(facts, crit_id) {
        main_rows.push(StatRow {
            label: clean_label(&facts.crit_word),
            value: format!("{}%", format_num(p.total, p.precision)),
            tone: StatTone::Plain,
        });
    }
    if let Some(p) = find_prop(facts, PROP_PENETRATION) {
        main_rows.push(StatRow {
            label: clean_label(&facts.penetration_word),
            value: format_num(p.total, p.precision),
            tone: StatTone::Plain,
        });
    }
    push_stat(
        &mut main_rows,
        facts,
        if facts.is_mage { PROP_SPELLPOWER } else { PROP_ATTACK },
    );
    let left_offense = main_rows.len();
    if dual && find_prop(facts, PROP_OFF_HAND_DAMAGE).is_some_and(|p| p.total > 0.0) {
        push_stat(&mut main_rows, facts, PROP_OFF_HAND_DAMAGE);
    }
    let offense = SheetSection {
        title: "Offense",
        left_count: left_offense,
        rows: main_rows,
    };

    // 4. Defense
    let mut def_rows = Vec::new();
    push_stat(&mut def_rows, facts, PROP_ARMOR);
    push_stat(&mut def_rows, facts, PROP_DEFENSE);
    let defense = SheetSection {
        title: "Defense",
        left_count: def_rows.len(),
        rows: def_rows,
    };

    // 5. Resistances (Mental/Physical checks on left, Elemental % on right)
    let mut res_rows = Vec::new();
    for p in &facts.properties {
        if p.ui_mapping == UI_MAP_RESIST_CHECKS {
            res_rows.push(StatRow {
                label: clean_label(&p.label),
                value: format_num(p.total, p.precision),
                tone: StatTone::Plain,
            });
        }
    }
    let left_res = res_rows.len();
    for p in &facts.properties {
        if p.ui_mapping == UI_MAP_ELEMENTAL {
            res_rows.push(StatRow {
                label: clean_label(&p.label),
                value: format!("{}%", format_num(p.total, p.precision)),
                tone: tone_of(p.total, p.precision),
            });
        }
    }
    let resistances = SheetSection {
        title: "Resistances",
        left_count: left_res,
        rows: res_rows,
    };

    vec![stats, attributes, offense, defense, resistances]
}
