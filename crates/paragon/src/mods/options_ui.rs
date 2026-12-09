//! Native Dragon Age Options integration (`Options → Game` and `Options → Controls`) plus
//! automatic per-mod INI persistence for [`ModOptionsRegistry`].
//!
//! Any mod registering a [`ModOptionSection`] automatically appears right inside Dragon Age's own
//! Options screen (zero conflicting hotkeys — `F9` stays vanilla Quick Load!):
//! - **Options → Game tab**: renders each mod's toggles (authentic DAO checkboxes) and choices
//!   (authentic DAO stepped sliders matching `DAOTurnBased`) under a gold-gradient section header.
//! - **Options → Controls tab**: renders each mod's keybinds under a `Key Bindings` mod section
//!   with live key capture (Backspace/Delete clears, Escape cancels).

use std::collections::HashSet;
use std::path::PathBuf;

use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::PartyData;
use paragon_core::world::state::object_table::Objects;
use paragon_plugin::options::{KeyChord, ModOptionValue, ModOptionsRegistry};
use paragon_plugin::ui::{BlocksWorldPointer, ModInteractive, ModScreenState, ModUiArt, rgba_image};

/// Active UI state for embedded mod options inside Dragon Age's `Options` screen.
#[derive(Resource, Default)]
pub(super) struct ModOptionsOverlayState {
    pub root: Option<Entity>,
    pub checkmark_img: Option<Handle<Image>>,
    pub rendered_tab: Option<i32>,
    pub rendered_version: u64,
    pub rendered_in_combat: bool,
    pub rendered_has_fonts: bool,
    pub rendered_listening: Option<(String, String)>,
    pub listening: Option<(String, String)>,
    pub loaded_mods: HashSet<String>,
}

#[derive(Component)]
struct OptionsEmbeddedRoot;

#[derive(Component)]
pub(super) struct OptionToggleButton {
    mod_id: String,
    key: String,
}

#[derive(Component)]
pub(super) struct OptionSliderStopButton {
    mod_id: String,
    key: String,
    stop_index: usize,
}

#[derive(Component)]
pub(super) struct OptionKeybindButton {
    mod_id: String,
    key: String,
}

/// Directory storing per-mod INI files (`<settings>/mods/`).
fn mods_ini_dir() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("PARAGON_OPTIONS") {
        return PathBuf::from(p).parent().map(|d| d.join("mods"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        return Some(PathBuf::from(local).join("Paragon").join("mods"));
    }
    std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config").join("paragon").join("mods"))
}

/// Loads saved INI files for any newly-registered mod sections, and persists dirty changes.
pub(super) fn load_and_persist_mod_options(
    mut registry: ResMut<ModOptionsRegistry>,
    mut state: ResMut<ModOptionsOverlayState>,
) {
    let Some(dir) = mods_ini_dir() else {
        return;
    };

    let mod_ids: Vec<String> = registry
        .sections()
        .iter()
        .map(|s| s.mod_id.clone())
        .filter(|id| !state.loaded_mods.contains(id))
        .collect();
    for id in mod_ids {
        let path = dir.join(format!("{id}.ini"));
        if let Ok(text) = std::fs::read_to_string(&path) {
            registry.apply_ini(&id, &text);
            info!("mod options loaded: {}", path.display());
        }
        state.loaded_mods.insert(id);
    }

    if registry.take_dirty() {
        if let Err(err) = std::fs::create_dir_all(&dir) {
            warn!("mod options mkdir failed ({}): {err}", dir.display());
            return;
        }
        for section in registry.sections() {
            if let Some(ini) = registry.serialize_ini(&section.mod_id) {
                let path = dir.join(format!("{}.ini", section.mod_id));
                if let Err(err) = std::fs::write(&path, ini) {
                    warn!("mod options write failed ({}): {err}", path.display());
                }
            }
        }
    }
}

/// Captures live keybind chords when the user clicked a mod keybind slot in Options → Controls.
pub(super) fn toggle_mod_options_overlay(
    keys: Res<ButtonInput<KeyCode>>,
    screen: Res<ModScreenState>,
    mut registry: ResMut<ModOptionsRegistry>,
    mut state: ResMut<ModOptionsOverlayState>,
) {
    if screen.options_tab != Some(2) {
        state.listening = None;
        return;
    }
    let Some((mod_id, key_name)) = state.listening.clone() else {
        return;
    };
    if keys.just_pressed(KeyCode::Escape) {
        state.listening = None;
        return;
    }
    if keys.just_pressed(KeyCode::Backspace) || keys.just_pressed(KeyCode::Delete) {
        registry.set_keybind(&mod_id, &key_name, KeyChord::NONE);
        state.listening = None;
        return;
    }
    if let Some(pressed) = first_non_modifier_just_pressed(&keys) {
        let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
        let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
        let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
        registry.set_keybind(&mod_id, &key_name, KeyChord::with_modifiers(pressed, ctrl, alt, shift));
        state.listening = None;
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct OptionsCombatQueries<'w, 's> {
    party: Option<Res<'w, PartyData>>,
    objects: Option<Res<'w, Objects>>,
    creatures: Query<'w, 's, &'static CreatureData>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct OptionsButtonQueries<'w, 's> {
    toggles: Query<'w, 's, (&'static OptionToggleButton, &'static ModInteractive)>,
    sliders: Query<'w, 's, (&'static OptionSliderStopButton, &'static ModInteractive)>,
    keybinds: Query<'w, 's, (&'static OptionKeybindButton, &'static ModInteractive)>,
}

/// Embeds mod toggles & sliders directly inside `Options → Game` (tab 0) and mod keybindings
/// inside `Options → Controls` (tab 2), styled to match Dragon Age's native Options screen.
pub(super) fn sync_mod_options_overlay(
    mut commands: Commands,
    screen: Res<ModScreenState>,
    ui_art: Res<ModUiArt>,
    mut images: ResMut<Assets<Image>>,
    mut registry: ResMut<ModOptionsRegistry>,
    mut state: ResMut<ModOptionsOverlayState>,
    combat: OptionsCombatQueries,
    buttons: OptionsButtonQueries,
) {
    let active_tab = match screen.options_tab {
        Some(0 | 2) if !registry.sections().is_empty() => screen.options_tab,
        _ => None,
    };
    let in_combat = party_in_combat(combat.party.as_deref(), combat.objects.as_deref(), &combat.creatures);

    // Handle clicks on embedded controls before rebuilding.
    if active_tab == Some(0) {
        for (btn, inter) in &buttons.toggles {
            if !inter.just_clicked {
                continue;
            }
            let Some(entry) = registry
                .sections()
                .iter()
                .find(|s| s.mod_id == btn.mod_id)
                .and_then(|s| s.entries.iter().find(|e| e.key == btn.key))
            else {
                continue;
            };
            if entry.out_of_combat_only && in_combat {
                continue;
            }
            if let ModOptionValue::Toggle(v) = entry.value {
                registry.set_bool(&btn.mod_id, &btn.key, !v);
            }
        }
        for (stop, inter) in &buttons.sliders {
            if !inter.just_clicked {
                continue;
            }
            let Some(entry) = registry
                .sections()
                .iter()
                .find(|s| s.mod_id == stop.mod_id)
                .and_then(|s| s.entries.iter().find(|e| e.key == stop.key))
            else {
                continue;
            };
            if entry.out_of_combat_only && in_combat {
                continue;
            }
            registry.set_choice(&stop.mod_id, &stop.key, stop.stop_index);
        }
    } else if active_tab == Some(2) {
        for (btn, inter) in &buttons.keybinds {
            if inter.just_clicked {
                state.listening = Some((btn.mod_id.clone(), btn.key.clone()));
            }
        }
    }

    let Some(tab) = active_tab else {
        if let Some(root) = state.root.take() {
            commands.entity(root).despawn();
        }
        state.rendered_tab = None;
        state.listening = None;
        return;
    };

    let version = registry.version();
    let has_fonts = ui_art.has_fonts();
    if state.root.is_some()
        && state.rendered_tab == Some(tab)
        && state.rendered_version == version
        && state.rendered_in_combat == in_combat
        && state.rendered_has_fonts == has_fonts
        && state.rendered_listening == state.listening
    {
        return;
    }
    state.rendered_tab = Some(tab);
    state.rendered_version = version;
    state.rendered_in_combat = in_combat;
    state.rendered_has_fonts = has_fonts;
    state.rendered_listening = state.listening.clone();

    if let Some(old) = state.root.take() {
        commands.entity(old).despawn();
    }

    let font_heading = ui_art.font_heading();
    let font_body = ui_art.font_body().or_else(|| font_heading.clone());
    let checkmark = state
        .checkmark_img
        .get_or_insert_with(|| images.add(build_checkmark_image()))
        .clone();

    let root = if tab == 0 {
        spawn_game_tab_sections(
            &mut commands,
            &registry,
            in_combat,
            font_heading.as_ref(),
            font_body.as_ref(),
            &checkmark,
        )
    } else {
        spawn_controls_tab_keybinds(
            &mut commands,
            &registry,
            state.listening.as_ref(),
            font_heading.as_ref(),
            font_body.as_ref(),
        )
    };
    state.root = Some(root);
}

/// Crisp 16×16 gold-cream checkmark icon matching Dragon Age's native Options checkboxes
/// (`nogard_text.ttf` lacks Unicode `✓`).
fn build_checkmark_image() -> Image {
    let size = 16usize;
    let mut rgba = vec![0u8; size * size * 4];
    let seg_dist = |px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32| -> f32 {
        let vx = bx - ax;
        let vy = by - ay;
        let len2 = (vx * vx + vy * vy).max(1e-6);
        let t = (((px - ax) * vx + (py - ay) * vy) / len2).clamp(0.0, 1.0);
        (px - (ax + vx * t)).hypot(py - (ay + vy * t))
    };
    for y in 0..size {
        for x in 0..size {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let d1 = seg_dist(px, py, 2.5, 8.2, 6.2, 12.6);
            let d2 = seg_dist(px, py, 6.2, 12.6, 13.8, 3.2);
            let d = d1.min(d2);
            let alpha = (1.0 - ((d - 0.85) / 1.05).clamp(0.0, 1.0)).powf(1.2);
            let idx = (y * size + x) * 4;
            rgba[idx] = 246;
            rgba[idx + 1] = 232;
            rgba[idx + 2] = 178;
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    rgba_image(size as u32, size as u32, rgba)
}

/// Renders mod toggles & stepped sliders inside the open lower-right column of `Options → Game`
/// (directly below `Feedback` / `Show tutorials` and above `Restore Defaults`), styled to match
/// Dragon Age's native `Gameplay` & `Feedback` sections (`DAOTurnBased` reference).
fn spawn_game_tab_sections(
    commands: &mut Commands,
    registry: &ModOptionsRegistry,
    in_combat: bool,
    font_heading: Option<&Handle<Font>>,
    font_body: Option<&Handle<Font>>,
    checkmark: &Handle<Image>,
) -> Entity {
    let header_bg = Color::srgba(0.55, 0.48, 0.32, 0.88);
    let header_ink = Color::srgb(0.08, 0.06, 0.04);
    let text_gold = Color::srgb(0.84, 0.76, 0.50);
    let text_muted = Color::srgb(0.50, 0.46, 0.36);
    let border_gold = Color::srgba(0.64, 0.55, 0.35, 0.88);
    let track_bg = Color::srgba(0.04, 0.04, 0.03, 0.94);

    // Centered container aligned to the right-hand column inside Dragon Age's Options panel
    // (`Feedback` ends at ~50.5%, `Restore Defaults` begins at ~67.5% — zero overlap!).
    commands
        .spawn((
            OptionsEmbeddedRoot,
            GlobalZIndex(190),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(52.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::FlexStart,
                ..default()
            },
        ))
        .with_children(|wrap| {
            wrap.spawn(Node {
                width: Val::Px(460.0),
                justify_content: JustifyContent::FlexEnd,
                ..default()
            })
            .with_children(|columns| {
                for section in registry.sections() {
                    let toggles: Vec<_> = section
                        .entries
                        .iter()
                        .filter(|e| matches!(e.value, ModOptionValue::Toggle(_)))
                        .collect();
                    let choices: Vec<_> = section
                        .entries
                        .iter()
                        .filter(|e| matches!(e.value, ModOptionValue::Choice { .. }))
                        .collect();
                    if toggles.is_empty() && choices.is_empty() {
                        continue;
                    }

                    columns
                        .spawn((
                            BlocksWorldPointer,
                            Node {
                                width: Val::Px(216.0),
                                flex_direction: FlexDirection::Column,
                                row_gap: Val::Px(5.0),
                                ..default()
                            },
                        ))
                        .with_children(|col| {
                            // Gold section header bar matching `Gameplay` / `Feedback`
                            col.spawn((
                                Node {
                                    width: Val::Percent(100.0),
                                    height: Val::Px(18.0),
                                    padding: UiRect::horizontal(Val::Px(7.0)),
                                    align_items: AlignItems::Center,
                                    border: UiRect::bottom(Val::Px(1.0)),
                                    ..default()
                                },
                                BackgroundColor(header_bg),
                                BorderColor::all(Color::srgba(0.82, 0.72, 0.45, 0.90)),
                            ))
                            .with_children(|hdr| {
                                hdr.spawn((
                                    Text::new(section.title.clone()),
                                    ModUiArt::make_text_font(font_heading, 12.0),
                                    TextColor(header_ink),
                                ));
                            });

                            // Toggles (authentic DAO square gold-bordered checkboxes with drawn checkmark)
                            for entry in &toggles {
                                let ModOptionValue::Toggle(checked) = entry.value else {
                                    continue;
                                };
                                let locked = entry.out_of_combat_only && in_combat;
                                col.spawn((
                                    OptionToggleButton {
                                        mod_id: section.mod_id.clone(),
                                        key: entry.key.clone(),
                                    },
                                    BlocksWorldPointer,
                                    ModInteractive::default(),
                                    Node {
                                        flex_direction: FlexDirection::Row,
                                        align_items: AlignItems::Center,
                                        column_gap: Val::Px(7.0),
                                        padding: UiRect::vertical(Val::Px(1.0)),
                                        ..default()
                                    },
                                ))
                                .with_children(|row| {
                                    row.spawn((
                                        Node {
                                            width: Val::Px(15.0),
                                            height: Val::Px(15.0),
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            border: UiRect::all(Val::Px(1.0)),
                                            ..default()
                                        },
                                        BackgroundColor(track_bg),
                                        BorderColor::all(if locked { text_muted } else { border_gold }),
                                    ))
                                    .with_children(|chk| {
                                        if checked {
                                            chk.spawn((
                                                Node {
                                                    width: Val::Px(13.0),
                                                    height: Val::Px(13.0),
                                                    ..default()
                                                },
                                                ImageNode::new(checkmark.clone()).with_color(if locked {
                                                    Color::srgba(0.55, 0.50, 0.42, 0.85)
                                                } else {
                                                    Color::WHITE
                                                }),
                                            ));
                                        }
                                    });
                                    let lbl = if locked {
                                        format!("{} (in combat)", entry.label)
                                    } else {
                                        entry.label.clone()
                                    };
                                    row.spawn((
                                        Text::new(lbl),
                                        ModUiArt::make_text_font(font_body, 11.0),
                                        TextColor(if locked { text_muted } else { text_gold }),
                                    ));
                                });
                            }

                            // Stepped horizontal sliders matching DAO's Damage scaling / Fight speed sliders
                            for entry in &choices {
                                let ModOptionValue::Choice {
                                    labels: ref options,
                                    selected,
                                } = entry.value
                                else {
                                    continue;
                                };
                                if options.is_empty() {
                                    continue;
                                }
                                let current_label =
                                    options.get(selected).cloned().unwrap_or_else(|| options[0].clone());
                                let locked = entry.out_of_combat_only && in_combat;

                                col.spawn(Node {
                                    flex_direction: FlexDirection::Column,
                                    width: Val::Percent(100.0),
                                    row_gap: Val::Px(2.0),
                                    ..default()
                                })
                                .with_children(|slider| {
                                    slider
                                        .spawn(Node {
                                            flex_direction: FlexDirection::Row,
                                            justify_content: JustifyContent::SpaceBetween,
                                            width: Val::Percent(100.0),
                                            padding: UiRect::horizontal(Val::Px(2.0)),
                                            ..default()
                                        })
                                        .with_children(|top| {
                                            top.spawn((
                                                Text::new(entry.label.clone()),
                                                ModUiArt::make_text_font(font_body, 10.5),
                                                TextColor(if locked { text_muted } else { text_gold }),
                                            ));
                                            top.spawn((
                                                Text::new(current_label),
                                                ModUiArt::make_text_font(font_body, 10.5),
                                                TextColor(if locked {
                                                    text_muted
                                                } else {
                                                    Color::srgb(0.96, 0.90, 0.68)
                                                }),
                                            ));
                                        });

                                    slider
                                        .spawn((
                                            Node {
                                                width: Val::Percent(100.0),
                                                height: Val::Px(12.0),
                                                flex_direction: FlexDirection::Row,
                                                align_items: AlignItems::Center,
                                                border: UiRect::all(Val::Px(1.0)),
                                                padding: UiRect::all(Val::Px(1.0)),
                                                ..default()
                                            },
                                            BackgroundColor(track_bg),
                                            BorderColor::all(border_gold),
                                        ))
                                        .with_children(|track| {
                                            for idx in 0..options.len() {
                                                let is_sel = idx == selected;
                                                track
                                                    .spawn((
                                                        OptionSliderStopButton {
                                                            mod_id: section.mod_id.clone(),
                                                            key: entry.key.clone(),
                                                            stop_index: idx,
                                                        },
                                                        BlocksWorldPointer,
                                                        ModInteractive::default(),
                                                        Node {
                                                            flex_grow: 1.0,
                                                            height: Val::Percent(100.0),
                                                            justify_content: JustifyContent::Center,
                                                            align_items: AlignItems::Center,
                                                            ..default()
                                                        },
                                                        BackgroundColor(Color::NONE),
                                                    ))
                                                    .with_children(|cell| {
                                                        if is_sel {
                                                            cell.spawn((
                                                                Node {
                                                                    width: Val::Px(9.0),
                                                                    height: Val::Px(8.0),
                                                                    border: UiRect::all(Val::Px(1.0)),
                                                                    ..default()
                                                                },
                                                                BackgroundColor(Color::srgba(0.16, 0.14, 0.09, 0.96)),
                                                                BorderColor::all(Color::srgb(0.92, 0.84, 0.56)),
                                                            ));
                                                        }
                                                    });
                                            }
                                        });
                                });
                            }
                        });
                }
            });
        })
        .id()
}

/// Renders mod keybindings inside `Options → Controls` (tab 2), styled to match Dragon Age's
/// native Key Bindings list (`Turn-based` header + dark-gold gradient keybind rows).
fn spawn_controls_tab_keybinds(
    commands: &mut Commands,
    registry: &ModOptionsRegistry,
    listening: Option<&(String, String)>,
    font_heading: Option<&Handle<Font>>,
    font_body: Option<&Handle<Font>>,
) -> Entity {
    let text_gold = Color::srgb(0.86, 0.78, 0.52);
    let text_bright = Color::srgb(0.98, 0.95, 0.78);
    let border_gold = Color::srgba(0.66, 0.57, 0.36, 0.88);
    let row_bg = Color::srgba(0.28, 0.24, 0.16, 0.76);
    let box_bg = Color::srgba(0.05, 0.04, 0.03, 0.92);

    // Docked neatly to the right of the Options Controls panel so it never obscures vanilla rows.
    commands
        .spawn((
            OptionsEmbeddedRoot,
            BlocksWorldPointer,
            GlobalZIndex(190),
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(22.0),
                top: Val::Percent(29.0),
                width: Val::Px(310.0),
                flex_direction: FlexDirection::Column,
                padding: UiRect::all(Val::Px(12.0)),
                row_gap: Val::Px(6.0),
                border: UiRect::all(Val::Px(1.5)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.04, 0.035, 0.03, 0.92)),
            BorderColor::all(border_gold),
        ))
        .with_children(|panel| {
            // Gold header strip matching `Key Bindings`
            panel
                .spawn((
                    Node {
                        width: Val::Percent(100.0),
                        height: Val::Px(22.0),
                        padding: UiRect::horizontal(Val::Px(8.0)),
                        align_items: AlignItems::Center,
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.55, 0.48, 0.32, 0.88)),
                ))
                .with_children(|hdr| {
                    hdr.spawn((
                        Text::new("Mod Key Bindings"),
                        ModUiArt::make_text_font(font_heading, 13.5),
                        TextColor(Color::srgb(0.08, 0.06, 0.04)),
                    ));
                });

            for section in registry.sections() {
                let binds: Vec<_> = section
                    .entries
                    .iter()
                    .filter(|e| matches!(e.value, ModOptionValue::Keybind(_)))
                    .collect();
                if binds.is_empty() {
                    continue;
                }

                // Centered section subtitle (`Turn-based`)
                panel
                    .spawn(Node {
                        width: Val::Percent(100.0),
                        justify_content: JustifyContent::Center,
                        margin: UiRect::vertical(Val::Px(2.0)),
                        ..default()
                    })
                    .with_children(|sub| {
                        sub.spawn((
                            Text::new(section.title.clone()),
                            ModUiArt::make_text_font(font_heading, 13.5),
                            TextColor(text_gold),
                        ));
                    });

                for entry in binds {
                    let ModOptionValue::Keybind(chord) = entry.value else {
                        continue;
                    };
                    let is_listening = listening
                        .as_ref()
                        .is_some_and(|(m, k)| m == &section.mod_id && k == &entry.key);
                    let key_text = if is_listening {
                        "Press key...".to_owned()
                    } else if chord == KeyChord::NONE {
                        String::new()
                    } else {
                        chord.display()
                    };

                    panel
                        .spawn((
                            OptionKeybindButton {
                                mod_id: section.mod_id.clone(),
                                key: entry.key.clone(),
                            },
                            BlocksWorldPointer,
                            ModInteractive::default(),
                            Node {
                                width: Val::Percent(100.0),
                                height: Val::Px(26.0),
                                flex_direction: FlexDirection::Row,
                                justify_content: JustifyContent::SpaceBetween,
                                align_items: AlignItems::Center,
                                padding: UiRect::horizontal(Val::Px(8.0)),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(row_bg),
                            BorderColor::all(border_gold),
                        ))
                        .with_children(|row| {
                            row.spawn((
                                Text::new(entry.label.clone()),
                                ModUiArt::make_text_font(font_body, 11.5),
                                TextColor(text_bright),
                            ));
                            row.spawn((
                                Node {
                                    width: Val::Px(96.0),
                                    height: Val::Px(18.0),
                                    justify_content: JustifyContent::Center,
                                    align_items: AlignItems::Center,
                                    border: UiRect::all(Val::Px(1.0)),
                                    ..default()
                                },
                                BackgroundColor(box_bg),
                                BorderColor::all(if is_listening { text_bright } else { border_gold }),
                            ))
                            .with_children(|slot| {
                                slot.spawn((
                                    Text::new(key_text),
                                    ModUiArt::make_text_font(font_body, 11.5),
                                    TextColor(if is_listening { text_bright } else { text_gold }),
                                ));
                            });
                        });
                }
            }
        })
        .id()
}

fn party_in_combat(party: Option<&PartyData>, objects: Option<&Objects>, creatures: &Query<&CreatureData>) -> bool {
    let (Some(party), Some(objects)) = (party, objects) else {
        return false;
    };
    party.membership.active().iter().any(|&id| {
        objects
            .entity(id)
            .and_then(|e| creatures.get(e).ok())
            .is_some_and(|c| c.combat.is_in_combat())
    })
}

fn first_non_modifier_just_pressed(keys: &ButtonInput<KeyCode>) -> Option<KeyCode> {
    keys.get_just_pressed().copied().find(|k| {
        !matches!(
            k,
            KeyCode::ShiftLeft
                | KeyCode::ShiftRight
                | KeyCode::ControlLeft
                | KeyCode::ControlRight
                | KeyCode::AltLeft
                | KeyCode::AltRight
                | KeyCode::SuperLeft
                | KeyCode::SuperRight
        )
    })
}
