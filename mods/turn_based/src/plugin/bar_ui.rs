//! Authentic Dragon Age: Origins Turn Order Bar ported directly from `DAOTurnBased`.
//!
//! Uses Dragon Age's own UI atlas sprites (`Portraits_I3C`, `Portraits_I60`, `Portraits_IC2`,
//! `Portraits_I41`, `Portraits_I52`, `Portraits_I55`, `Portraits_I58`, `Portraits_I5B`,
//! `Portraits_IF1`, `PopupLayer_I4D`, `inventory_I2EC`/`I2EE`/`I2F4`, `levelUp_I9B`/`I94`,
//! `CharacterRecord_I114`/`I117`) and authentic game serif fonts (`nogard.ttf`, `nogard_text.ttf`)
//! through [`ModUiArt`] and [`ModPortraits`].

use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::f32::consts::PI;
use std::hash::{Hash, Hasher};

use paragon_plugin::prelude::*;

use crate::core::types::{OrderSlot, PartyControl, TurnPhase};
use crate::plugin::state::{TurnBasedState, TurnHudState};

const MAX_VISIBLE_SLOTS: usize = 10;
const CARD_ACTIVE_PX: f32 = 76.0;
const CARD_PX: f32 = 60.0;
const HALO_EXTRA_PX: f32 = 14.0;
const TIME_BAR_W: f32 = 280.0;
const TIME_BAR_H: f32 = 13.0;

const REQUIRED_SPRITES: [&str; 17] = [
    "Portraits_IC2",
    "Portraits_I60",
    "Portraits_I3C",
    "Portraits_I41",
    "Portraits_I52",
    "Portraits_I55",
    "Portraits_I58",
    "Portraits_I5B",
    "Portraits_IF1",
    "PopupLayer_I4D",
    "inventory_I2EC",
    "inventory_I2EE",
    "inventory_I2F4",
    "levelUp_I9B",
    "levelUp_I9E",
    "levelUp_I94",
    "levelUp_I96",
];

const EXTRA_SPRITES: [&str; 3] = ["CharacterRecord_I114", "CharacterRecord_I117", "Tooltips_I26"];

#[derive(Component)]
pub struct TurnBarRoot;

#[derive(Component)]
pub struct FighterCardButton {
    pub fighter_id: u32,
}

#[derive(Component)]
pub struct EndTurnButton;

#[derive(Component)]
pub struct DelayTurnButton;

#[derive(Component)]
pub struct ScrollBarButton {
    pub delta: isize,
}

/// Cached procedural radial glow halos and quantized curved HP/energy arc textures.
#[derive(Default)]
pub struct BarArtCache {
    requested: bool,
    party_halo: Option<Handle<Image>>,
    enemy_halo: Option<Handle<Image>>,
    /// Quantized (sprite_name, steps_0_to_24, is_left_side) -> Handle<Image>
    arc_cache: HashMap<(&'static str, u8, bool), Handle<Image>>,
}

/// Processes clicks/hovers on the Turn Order Bar and renders the authentic DAO medallion bar.
pub fn sync_turn_order_bar(
    mut commands: Commands,
    state: Res<TurnBasedState>,
    mut hud: ResMut<TurnHudState>,
    mut ui_art: ResMut<ModUiArt>,
    mut images: Option<ResMut<Assets<Image>>>,
    portraits: Res<ModPortraits>,
    mut camera: ResMut<ModCameraDirector>,
    mut cache: Local<BarArtCache>,
    card_buttons: Query<(&FighterCardButton, &ModInteractive)>,
    end_buttons: Query<&ModInteractive, With<EndTurnButton>>,
    delay_buttons: Query<&ModInteractive, With<DelayTurnButton>>,
    scroll_buttons: Query<(&ScrollBarButton, &ModInteractive)>,
) {
    // Request all DAO atlas sprites once.
    if !cache.requested {
        cache.requested = true;
        for name in REQUIRED_SPRITES.iter().chain(EXTRA_SPRITES.iter()) {
            ui_art.request_sprite(name);
        }
    }
    if let Some(ref mut imgs) = images {
        if cache.party_halo.is_none() {
            cache.party_halo = Some(imgs.add(make_radial_halo(96, [238, 198, 72], 0.92)));
        }
        if cache.enemy_halo.is_none() {
            cache.enemy_halo = Some(imgs.add(make_radial_halo(96, [215, 42, 30], 0.92)));
        }
    }

    // Process interactive button events first.
    let mut hovered_card = None;
    for (card, inter) in &card_buttons {
        if inter.hovered {
            hovered_card = Some(card.fighter_id);
        }
        if inter.just_clicked {
            camera.focus_creature(card.fighter_id);
        }
        if inter.just_right_clicked {
            state.machine.lock().unwrap().toggle_companion_control(card.fighter_id);
        }
    }
    hud.hovered_fighter = hovered_card;

    let end_inter = end_buttons.iter().next().copied().unwrap_or_default();
    let delay_inter = delay_buttons.iter().next().copied().unwrap_or_default();
    if end_inter.just_clicked {
        state.machine.lock().unwrap().request_end_turn();
    }
    if delay_inter.just_clicked {
        state.machine.lock().unwrap().request_delay_turn();
    }
    for (btn, inter) in &scroll_buttons {
        if inter.just_clicked {
            let next = (hud.scroll_offset as isize + btn.delta).max(0) as usize;
            hud.scroll_offset = next;
        }
    }

    // Read combat snapshot from TurnMachine.
    let (budget, all_slots, fighter_cards) = {
        let m = state.machine.lock().unwrap();
        let Some(budget) = m.budget_view() else {
            drop(m);
            if let Some(root) = hud.bar_root.take() {
                commands.entity(root).despawn();
                hud.last_bar_fingerprint = 0;
                hud.hovered_fighter = None;
            }
            return;
        };
        let slots = m.upcoming_slots(24);
        let cards: Vec<CardInfo> = m
            .order
            .fighters()
            .iter()
            .map(|f| {
                let s = &f.last_snapshot;
                let ctrl = m
                    .party_tactics
                    .effective_control(&f.tag, f.is_hero, m.settings.party_control);
                CardInfo {
                    id: f.id,
                    name: f.name.clone(),
                    is_party: f.is_party,
                    is_hero: f.is_hero,
                    control: ctrl,
                    hp_frac: (s.health_current / s.health_total.max(1.0)).clamp(0.0, 1.0),
                    energy_frac: if s.energy_total > 0.0 {
                        (s.energy_current / s.energy_total).clamp(0.0, 1.0)
                    } else {
                        0.0
                    },
                    is_mage: s.is_mage,
                    disabled: s.disabled,
                    portrait: portraits.circular_image(f.id),
                }
            })
            .collect();
        (budget, slots, cards)
    };

    let max_offset = all_slots.len().saturating_sub(MAX_VISIBLE_SLOTS);
    hud.scroll_offset = hud.scroll_offset.min(max_offset);
    let visible_slots: Vec<OrderSlot> = all_slots
        .iter()
        .skip(hud.scroll_offset)
        .take(MAX_VISIBLE_SLOTS)
        .copied()
        .collect();

    let art_loaded_count = REQUIRED_SPRITES
        .iter()
        .chain(EXTRA_SPRITES.iter())
        .filter(|n| ui_art.sprite(n).is_some())
        .count();

    let fp = compute_fingerprint(
        &budget,
        &visible_slots,
        &fighter_cards,
        &hud.preview,
        hud.scroll_offset,
        max_offset,
        hovered_card,
        end_inter.hovered,
        end_inter.pressed,
        delay_inter.hovered,
        delay_inter.pressed,
        art_loaded_count,
        ui_art.has_fonts(),
    );
    if hud.bar_root.is_some() && hud.last_bar_fingerprint == fp {
        return;
    }
    hud.last_bar_fingerprint = fp;

    if let Some(old) = hud.bar_root.take() {
        commands.entity(old).despawn();
    }

    let font_heading = ui_art.font_heading();
    let font_body = ui_art.font_body().or_else(|| font_heading.clone());
    let text_gold = Color::srgb(0.95, 0.85, 0.56);
    let text_ivory = Color::srgb(0.94, 0.91, 0.84);
    let text_muted = Color::srgb(0.58, 0.54, 0.48);

    let spr_back = ui_art.sprite("Portraits_IC2");
    let spr_active_glow = ui_art.sprite("Portraits_I60");
    let spr_ring = ui_art.sprite("Portraits_I3C");
    let spr_round_ring = ui_art.sprite("Portraits_IF1");
    let spr_rule = ui_art.sprite("PopupLayer_I4D");
    let spr_mana_track = ui_art.sprite("Portraits_I58");
    let spr_stam_track = ui_art.sprite("Portraits_I55");
    let spr_btn_norm = ui_art.sprite("inventory_I2EC");
    let spr_btn_hover = ui_art.sprite("inventory_I2EE");
    let spr_btn_down = ui_art.sprite("inventory_I2F4");
    let spr_arrow_l = ui_art.sprite("levelUp_I9B");
    let spr_arrow_r = ui_art.sprite("levelUp_I94");
    let spr_bar_frame = ui_art.sprite("CharacterRecord_I114");
    let spr_bar_fill = ui_art.sprite("CharacterRecord_I117");

    let can_act = matches!(budget.phase, TurnPhase::AwaitingPlayer | TurnPhase::ExecutingPlayer);
    let active_name = fighter_cards
        .iter()
        .find(|c| c.id == budget.active_id)
        .map_or("Active", |c| c.name.as_str());

    // Pre-build radial arc handles for visible cards.
    let mut hp_arcs: HashMap<u32, Handle<Image>> = HashMap::new();
    let mut en_arcs: HashMap<u32, Handle<Image>> = HashMap::new();
    if let Some(ref mut imgs) = images {
        for card in &fighter_cards {
            if let Some(h) = swept_arc_handle(&ui_art, imgs, &mut cache.arc_cache, "Portraits_I41", card.hp_frac, true)
            {
                hp_arcs.insert(card.id, h);
            }
            let en_sprite = if card.is_mage { "Portraits_I52" } else { "Portraits_I5B" };
            if let Some(h) = swept_arc_handle(&ui_art, imgs, &mut cache.arc_cache, en_sprite, card.energy_frac, false) {
                en_arcs.insert(card.id, h);
            }
        }
    }

    let root = commands
        .spawn((
            TurnBarRoot,
            GlobalZIndex(100),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(40.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(5.0),
                ..default()
            },
        ))
        .with_children(|top_wrap| {
            // Row 1: Translucent rounded dark backdrop behind medallions + arrows ONLY (`DoAction.as:1184-1198`),
            // with stacked leather Delay & End buttons standing cleanly outside to the right.
            top_wrap
                .spawn(Node {
                    flex_direction: FlexDirection::Row,
                    align_items: AlignItems::Center,
                    column_gap: Val::Px(14.0),
                    ..default()
                })
                .with_children(|outer_row| {
                    // Translucent rounded dark plate behind the portraits strip alone
                    outer_row
                        .spawn((
                            Node {
                                flex_direction: FlexDirection::Row,
                                align_items: AlignItems::Center,
                                column_gap: Val::Px(6.0),
                                padding: UiRect::axes(Val::Px(14.0), Val::Px(6.0)),
                                border_radius: BorderRadius::all(Val::Px(12.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.02, 0.02, 0.02, 0.58)),
                        ))
                        .with_children(|row| {
                            if max_offset > 0 {
                                spawn_arrow_button(
                                    row,
                                    spr_arrow_l.clone(),
                                    "<",
                                    -1,
                                    hud.scroll_offset > 0,
                                    font_heading.as_ref(),
                                );
                            }

                            for slot in &visible_slots {
                                match *slot {
                                    OrderSlot::RoundDivider { round } => {
                                        row.spawn(Node {
                                            width: Val::Px(28.0),
                                            height: Val::Px(CARD_PX),
                                            justify_content: JustifyContent::Center,
                                            align_items: AlignItems::Center,
                                            ..default()
                                        })
                                        .with_children(|div| {
                                            if let Some(ref rule) = spr_rule {
                                                div.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(2.0),
                                                        height: Val::Px(52.0),
                                                        ..default()
                                                    },
                                                    ImageNode::new(rule.clone()),
                                                ));
                                            } else {
                                                div.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(2.0),
                                                        height: Val::Px(52.0),
                                                        ..default()
                                                    },
                                                    BackgroundColor(Color::srgba(0.72, 0.58, 0.30, 0.85)),
                                                ));
                                            }
                                            let mut badge = div.spawn(Node {
                                                width: Val::Px(26.0),
                                                height: Val::Px(26.0),
                                                justify_content: JustifyContent::Center,
                                                align_items: AlignItems::Center,
                                                ..default()
                                            });
                                            if let Some(ref ring) = spr_round_ring {
                                                badge.insert(ImageNode::new(ring.clone()));
                                            } else {
                                                badge.insert(BackgroundColor(Color::srgba(0.12, 0.10, 0.08, 0.95)));
                                            }
                                            badge.with_children(|b| {
                                                b.spawn((
                                                    Text::new(round.to_string()),
                                                    make_font(font_heading.as_ref(), 13.0),
                                                    TextColor(text_gold),
                                                ));
                                            });
                                        });
                                    }
                                    OrderSlot::Fighter { id, is_active } => {
                                        let Some(card) = fighter_cards.iter().find(|c| c.id == id) else {
                                            continue;
                                        };
                                        let size = if is_active { CARD_ACTIVE_PX } else { CARD_PX };
                                        let halo_size = size + HALO_EXTRA_PX;
                                        let halo_img = if card.is_party {
                                            cache.party_halo.clone()
                                        } else {
                                            cache.enemy_halo.clone()
                                        };

                                        row.spawn((
                                            FighterCardButton { fighter_id: id },
                                            BlocksWorldPointer,
                                            ModInteractive::default(),
                                            GlobalZIndex(105),
                                            Node {
                                                width: Val::Px(size),
                                                height: Val::Px(size),
                                                justify_content: JustifyContent::Center,
                                                align_items: AlignItems::Center,
                                                ..default()
                                            },
                                        ))
                                        .with_children(|med| {
                                            // Layer 0: Party gold / enemy crimson radial glow halo
                                            if let Some(halo) = halo_img {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(halo_size),
                                                        height: Val::Px(halo_size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(halo),
                                                ));
                                            }
                                            // Layer 1: Active turn pointed gold glow ring (`Portraits_I60`)
                                            if is_active && let Some(ref glow) = spr_active_glow {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(size * 1.14),
                                                        height: Val::Px(size * 1.14),
                                                        ..default()
                                                    },
                                                    ImageNode::new(glow.clone()),
                                                ));
                                            }
                                            // Layer 2: Medallion backplate (`Portraits_IC2`)
                                            if let Some(ref back) = spr_back {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(size),
                                                        height: Val::Px(size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(back.clone()),
                                                ));
                                            }
                                            // Layer 3: Circularly-masked live portrait (or initials fallback)
                                            let p_size = size * 0.74;
                                            if let Some(ref portrait) = card.portrait {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(p_size),
                                                        height: Val::Px(p_size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(portrait.clone()),
                                                ));
                                            } else {
                                                med.spawn((
                                                    Text::new(initials_of(&card.name)),
                                                    make_font(
                                                        font_heading.as_ref(),
                                                        if is_active { 18.0 } else { 15.0 },
                                                    ),
                                                    TextColor(text_ivory),
                                                ));
                                            }
                                            // Layer 4: Curved left HP arc (`Portraits_I41`)
                                            if let Some(hp_img) = hp_arcs.get(&id) {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(size),
                                                        height: Val::Px(size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(hp_img.clone()),
                                                ));
                                            }
                                            // Layer 5: Curved right Mana/Stamina track + fill (`Portraits_I58/55` + `I52/5B`)
                                            if let Some(track) =
                                                if card.is_mage { &spr_mana_track } else { &spr_stam_track }
                                            {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(size),
                                                        height: Val::Px(size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(track.clone()),
                                                ));
                                            }
                                            if let Some(en_img) = en_arcs.get(&id) {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(size),
                                                        height: Val::Px(size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(en_img.clone()),
                                                ));
                                            }
                                            // Layer 6: Ornate Dragon Age gold medallion ring (`Portraits_I3C`)
                                            if let Some(ref ring) = spr_ring {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        width: Val::Px(size),
                                                        height: Val::Px(size),
                                                        ..default()
                                                    },
                                                    ImageNode::new(ring.clone()),
                                                ));
                                            }
                                            // Companion Manual/Tactics tiny gold badge (bottom-right)
                                            if card.is_party && !card.is_hero {
                                                let tag = match card.control {
                                                    PartyControl::Manual => "M",
                                                    PartyControl::Tactics => "T",
                                                };
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        right: Val::Px(1.0),
                                                        bottom: Val::Px(0.0),
                                                        padding: UiRect::axes(Val::Px(3.0), Val::Px(0.5)),
                                                        ..default()
                                                    },
                                                    BackgroundColor(Color::srgba(0.08, 0.06, 0.04, 0.88)),
                                                ))
                                                .with_children(|b| {
                                                    b.spawn((
                                                        Text::new(tag),
                                                        make_font(font_heading.as_ref(), 10.0),
                                                        TextColor(text_gold),
                                                    ));
                                                });
                                            }
                                            if card.disabled {
                                                med.spawn((
                                                    Node {
                                                        position_type: PositionType::Absolute,
                                                        top: Val::Px(0.0),
                                                        right: Val::Px(0.0),
                                                        padding: UiRect::axes(Val::Px(3.0), Val::Px(0.5)),
                                                        ..default()
                                                    },
                                                    BackgroundColor(Color::srgba(0.55, 0.10, 0.08, 0.92)),
                                                ))
                                                .with_children(|b| {
                                                    b.spawn((
                                                        Text::new("!"),
                                                        make_font(font_heading.as_ref(), 11.0),
                                                        TextColor(text_ivory),
                                                    ));
                                                });
                                            }
                                        });
                                    }
                                }
                            }

                            if max_offset > 0 {
                                spawn_arrow_button(
                                    row,
                                    spr_arrow_r.clone(),
                                    ">",
                                    1,
                                    hud.scroll_offset < max_offset,
                                    font_heading.as_ref(),
                                );
                            }
                        });

                    // Stacked DAO leather Delay & End buttons cleanly outside the portraits backdrop
                    outer_row
                        .spawn(Node {
                            flex_direction: FlexDirection::Column,
                            row_gap: Val::Px(6.0),
                            ..default()
                        })
                        .with_children(|col| {
                            // `Delay` on top, `End` on bottom (matching `DAOTurnBased` reference)
                            let delay_face = pick_button_face(
                                budget.can_delay,
                                delay_inter.hovered,
                                delay_inter.pressed,
                                spr_btn_norm.as_ref(),
                                spr_btn_hover.as_ref(),
                                spr_btn_down.as_ref(),
                            );
                            spawn_leather_button(
                                col,
                                DelayTurnButton,
                                "Delay",
                                budget.can_delay,
                                delay_face,
                                font_heading.as_ref(),
                                text_gold,
                                text_muted,
                            );

                            let end_face = pick_button_face(
                                can_act,
                                end_inter.hovered,
                                end_inter.pressed,
                                spr_btn_norm.as_ref(),
                                spr_btn_hover.as_ref(),
                                spr_btn_down.as_ref(),
                            );
                            spawn_leather_button(
                                col,
                                EndTurnButton,
                                "End",
                                can_act,
                                end_face,
                                font_heading.as_ref(),
                                text_gold,
                                text_muted,
                            );
                        });
                });

            // Row 2: Metallic gold segmented time bar (`CharacterRecord_I114` + `CharacterRecord_I117`)
            // Exact match to `DAOTurnBased/ui/turnorder/frame_1/DoAction.as:1305-1340`:
            // - Draw the full remaining metallic gold bar (`fill_w`) underneath.
            // - Overlay translucent white (`#FFFFFF` at 62% alpha) over the hovered affordable cost
            //   portion, or translucent crimson (`#D8402A` at 70% alpha) over the entire remaining bar
            //   when the action spills past remaining time.
            let inner_w = TIME_BAR_W - 4.0;
            let fill_frac = (budget.remaining_secs() / budget.total_secs()).clamp(0.0, 1.0);
            let fill_w = fill_frac * inner_w;
            let preview_frac = if hud.preview.active && hud.preview.cost_ms > 0 {
                ((hud.preview.cost_ms as f32 / 1000.0) / budget.total_secs()).min(fill_frac)
            } else {
                0.0
            };
            let spills = hud.preview.active && hud.preview.cost_ms > 0 && !hud.preview.affordable;
            let mark_from_frac = if spills {
                0.0
            } else {
                (fill_frac - preview_frac).max(0.0)
            };
            let mark_left = 2.0 + mark_from_frac * inner_w;
            let mark_w = (fill_frac - mark_from_frac).max(0.0) * inner_w;
            let whole_secs = budget.total_secs().ceil() as i32;

            top_wrap
                .spawn((
                    BlocksWorldPointer,
                    Node {
                        width: Val::Px(TIME_BAR_W),
                        height: Val::Px(TIME_BAR_H),
                        justify_content: JustifyContent::FlexStart,
                        align_items: AlignItems::Center,
                        ..default()
                    },
                ))
                .with_children(|bar| {
                    // Track background (`CharacterRecord_I114`)
                    if let Some(ref frame) = spr_bar_frame {
                        bar.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                width: Val::Px(TIME_BAR_W),
                                height: Val::Px(TIME_BAR_H),
                                ..default()
                            },
                            ImageNode::new(frame.clone()).with_mode(NodeImageMode::Stretch),
                        ));
                    } else {
                        bar.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                width: Val::Px(TIME_BAR_W),
                                height: Val::Px(TIME_BAR_H),
                                border: UiRect::all(Val::Px(1.0)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.10, 0.08, 0.06, 0.90)),
                            BorderColor::all(Color::srgba(0.62, 0.49, 0.27, 0.9)),
                        ));
                    }

                    // Full remaining metallic gold fill (`CharacterRecord_I117` stretched cleanly)
                    if fill_w > 0.5 {
                        let mut fill = bar.spawn(Node {
                            position_type: PositionType::Absolute,
                            left: Val::Px(2.0),
                            top: Val::Px(2.0),
                            width: Val::Px(fill_w),
                            height: Val::Px(TIME_BAR_H - 4.0),
                            ..default()
                        });
                        if let Some(ref gold) = spr_bar_fill {
                            fill.insert(ImageNode::new(gold.clone()).with_mode(NodeImageMode::Stretch));
                        } else {
                            fill.insert(BackgroundColor(Color::srgb(0.84, 0.68, 0.28)));
                        }
                    }

                    // Hovered action cost highlight overlaid on top of the gold fill
                    // (`#FFFFFF` at 62% alpha when affordable, `#D8402A` at 70% alpha when spilling)
                    if mark_w > 0.5 && hud.preview.active && hud.preview.cost_ms > 0 {
                        bar.spawn((
                            Node {
                                position_type: PositionType::Absolute,
                                left: Val::Px(mark_left),
                                top: Val::Px(2.0),
                                width: Val::Px(mark_w),
                                height: Val::Px(TIME_BAR_H - 4.0),
                                ..default()
                            },
                            BackgroundColor(if spills {
                                Color::srgba(0.847, 0.251, 0.165, 0.70)
                            } else {
                                Color::srgba(1.0, 1.0, 1.0, 0.62)
                            }),
                        ));
                    }

                    // 1-second vertical segment dividers matching `DAOTurnBased`
                    for s in 1..whole_secs {
                        let x = (s as f32 / budget.total_secs()) * TIME_BAR_W;
                        if x > 3.0 && x < TIME_BAR_W - 3.0 {
                            bar.spawn((
                                Node {
                                    position_type: PositionType::Absolute,
                                    left: Val::Px(x),
                                    top: Val::Px(1.0),
                                    width: Val::Px(1.5),
                                    height: Val::Px(TIME_BAR_H - 2.0),
                                    ..default()
                                },
                                BackgroundColor(Color::srgba(0.06, 0.04, 0.03, 0.85)),
                            ));
                        }
                    }
                });

            // Row 3: Authentic caption text on subtle translucent dark pill
            let caption = if let Some(hid) = hovered_card
                && let Some(card) = fighter_cards.iter().find(|c| c.id == hid)
            {
                if card.is_party && !card.is_hero {
                    let mode_word = match card.control {
                        PartyControl::Manual => "Manual",
                        PartyControl::Tactics => "Tactics",
                    };
                    format!("{} ({mode_word} — right-click to switch)", card.name)
                } else {
                    card.name.clone()
                }
            } else if hud.preview.active && !hud.preview.label.is_empty() {
                if hud.preview.affordable {
                    let cost_s = hud.preview.cost_ms as f32 / 1000.0;
                    let left_s = (budget.remaining_secs() - cost_s).max(0.0);
                    format!("Costs {cost_s:.1} s, leaving {left_s:.1} s")
                } else {
                    hud.preview.label.clone()
                }
            } else if budget.phase == TurnPhase::AwaitingPlayer {
                format!(
                    "{:.1} s left, {:.1} m to walk",
                    budget.remaining_secs(),
                    budget.remaining_meters()
                )
            } else if budget.player_paused {
                format!("{active_name}'s turn (Paused)")
            } else {
                format!("{active_name}'s turn")
            };

            top_wrap
                .spawn((
                    Node {
                        padding: UiRect::axes(Val::Px(14.0), Val::Px(3.0)),
                        ..default()
                    },
                    BackgroundColor(Color::srgba(0.04, 0.03, 0.025, 0.62)),
                ))
                .with_children(|cap| {
                    cap.spawn((
                        Text::new(caption),
                        make_font(font_body.as_ref(), 14.5),
                        TextColor(if hud.preview.active && !hud.preview.affordable {
                            Color::srgb(0.98, 0.48, 0.38)
                        } else {
                            text_ivory
                        }),
                    ));
                });
        })
        .id();

    hud.bar_root = Some(root);
}

struct CardInfo {
    id: u32,
    name: String,
    is_party: bool,
    is_hero: bool,
    control: PartyControl,
    hp_frac: f32,
    energy_frac: f32,
    is_mage: bool,
    disabled: bool,
    portrait: Option<Handle<Image>>,
}

fn make_font(handle: Option<&Handle<Font>>, size: f32) -> TextFont {
    ModUiArt::make_text_font(handle, size)
}

fn pick_button_face(
    enabled: bool,
    hovered: bool,
    pressed: bool,
    norm: Option<&Handle<Image>>,
    hover: Option<&Handle<Image>>,
    down: Option<&Handle<Image>>,
) -> Option<Handle<Image>> {
    if !enabled {
        return down.or(norm).cloned();
    }
    if pressed {
        down.or(norm).cloned()
    } else if hovered {
        hover.or(norm).cloned()
    } else {
        norm.cloned()
    }
}

fn spawn_leather_button<M: Component>(
    parent: &mut ChildSpawnerCommands,
    marker: M,
    label: &str,
    enabled: bool,
    face: Option<Handle<Image>>,
    font: Option<&Handle<Font>>,
    text_gold: Color,
    text_muted: Color,
) {
    // Exact `DAOTurnBased` button size (`END_W = 78, END_H = 30` at `LOOK = 1.25` -> `96 × 34`),
    // stretched so the 190×32 leather texture fills the full height cleanly behind the 15px serif text!
    let mut btn = parent.spawn((
        marker,
        BlocksWorldPointer,
        ModInteractive::default(),
        GlobalZIndex(106),
        Node {
            width: Val::Px(96.0),
            height: Val::Px(34.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
    ));
    if let Some(img) = face {
        let tint = if enabled {
            Color::WHITE
        } else {
            Color::srgba(0.55, 0.52, 0.48, 0.45)
        };
        btn.insert(ImageNode::new(img).with_mode(NodeImageMode::Stretch).with_color(tint));
    } else {
        btn.insert(BackgroundColor(Color::srgba(0.18, 0.13, 0.08, 0.94)));
        btn.insert(BorderColor::all(Color::srgba(0.62, 0.49, 0.27, 0.90)));
    }
    btn.with_children(|b| {
        b.spawn((
            Text::new(label),
            make_font(font, 15.0),
            TextColor(if enabled { text_gold } else { text_muted }),
        ));
    });
}

fn spawn_arrow_button(
    parent: &mut ChildSpawnerCommands,
    sprite: Option<Handle<Image>>,
    fallback: &str,
    delta: isize,
    enabled: bool,
    font: Option<&Handle<Font>>,
) {
    let mut btn = parent.spawn((
        ScrollBarButton { delta },
        BlocksWorldPointer,
        ModInteractive::default(),
        GlobalZIndex(106),
        Node {
            width: Val::Px(26.0),
            height: Val::Px(34.0),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
    ));
    if let Some(img) = sprite {
        let tint = if enabled {
            Color::WHITE
        } else {
            Color::srgba(0.45, 0.42, 0.38, 0.45)
        };
        btn.insert(ImageNode::new(img).with_color(tint));
    } else {
        btn.with_children(|b| {
            b.spawn((
                Text::new(fallback),
                make_font(font, 16.0),
                TextColor(if enabled {
                    Color::srgb(0.95, 0.85, 0.56)
                } else {
                    Color::srgb(0.45, 0.42, 0.38)
                }),
            ));
        });
    }
}

/// Generates a smooth radial aura texture matching `DAOTurnBased`'s soft gold (party) and crimson
/// (hostile) medallion glow halos.
fn make_radial_halo(size: u32, rgb: [u8; 3], peak_alpha: f32) -> Image {
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    let c = (size as f32 - 1.0) * 0.5;
    let r_outer = size as f32 * 0.5;
    let r_inner = r_outer * 0.68;
    for y in 0..size {
        for x in 0..size {
            let d = (x as f32 - c).hypot(y as f32 - c);
            let alpha = if d >= r_outer {
                0.0
            } else if d <= r_inner {
                peak_alpha * 0.72
            } else {
                let t = ((r_outer - d) / (r_outer - r_inner)).clamp(0.0, 1.0);
                peak_alpha * t * t * (3.0 - 2.0 * t)
            };
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = rgb[0];
            rgba[i + 1] = rgb[1];
            rgba[i + 2] = rgb[2];
            rgba[i + 3] = (alpha * 255.0).round() as u8;
        }
    }
    rgba_image(size, size, rgba)
}

/// Returns a cached Bevy `Image` of `sprite_name` radially masked bottom-to-top to `frac` (matching
/// DAO's curved health and mana/stamina medallion arcs).
pub(super) fn swept_arc_handle(
    ui_art: &ModUiArt,
    images: &mut Assets<Image>,
    cache: &mut HashMap<(&'static str, u8, bool), Handle<Image>>,
    sprite_name: &'static str,
    frac: f32,
    left_side: bool,
) -> Option<Handle<Image>> {
    let steps = (frac.clamp(0.0, 1.0) * 24.0).round() as u8;
    if steps == 0 {
        return None;
    }
    if steps == 24 {
        return ui_art.sprite(sprite_name);
    }
    if let Some(existing) = cache.get(&(sprite_name, steps, left_side)) {
        return Some(existing.clone());
    }
    let pix = ui_art.sprite_pixels(sprite_name)?;
    let f = f32::from(steps) / 24.0;
    let mut out = pix.rgba.clone();
    let cx = (pix.width as f32 - 1.0) * 0.5;
    let cy = (pix.height as f32 - 1.0) * 0.5;
    for y in 0..pix.height {
        for x in 0..pix.width {
            let idx = ((y * pix.width + x) * 4) as usize;
            if out[idx + 3] == 0 {
                continue;
            }
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            // Angle from bottom (0 = 6 o'clock, PI = 12 o'clock) on left or right semicircle.
            let progress = if left_side {
                let ang = (-dx).atan2(dy);
                (ang / PI).clamp(0.0, 1.0)
            } else {
                let ang = dx.atan2(dy);
                (ang / PI).clamp(0.0, 1.0)
            };
            if progress > f {
                out[idx + 3] = 0;
            }
        }
    }
    let handle = images.add(rgba_image(pix.width, pix.height, out));
    cache.insert((sprite_name, steps, left_side), handle.clone());
    Some(handle)
}

fn initials_of(name: &str) -> String {
    let mut out = String::new();
    for word in name.split_whitespace().take(2) {
        if let Some(ch) = word.chars().next() {
            out.push(ch.to_ascii_uppercase());
        }
    }
    if out.is_empty() { "?".to_owned() } else { out }
}

fn compute_fingerprint(
    budget: &crate::core::types::TurnBudgetView,
    slots: &[OrderSlot],
    cards: &[CardInfo],
    preview: &crate::core::types::HoverPreview,
    scroll: usize,
    max_scroll: usize,
    hovered_card: Option<u32>,
    end_hover: bool,
    end_press: bool,
    delay_hover: bool,
    delay_press: bool,
    art_loaded_count: usize,
    has_fonts: bool,
) -> u64 {
    let mut h = DefaultHasher::new();
    budget.active_id.hash(&mut h);
    budget.round.hash(&mut h);
    (budget.phase as u8).hash(&mut h);
    (budget.remaining_ms / 50).hash(&mut h);
    (budget.total_ms / 50).hash(&mut h);
    budget.can_delay.hash(&mut h);
    budget.player_paused.hash(&mut h);
    scroll.hash(&mut h);
    max_scroll.hash(&mut h);
    hovered_card.hash(&mut h);
    end_hover.hash(&mut h);
    end_press.hash(&mut h);
    delay_hover.hash(&mut h);
    delay_press.hash(&mut h);
    art_loaded_count.hash(&mut h);
    has_fonts.hash(&mut h);
    preview.active.hash(&mut h);
    preview.affordable.hash(&mut h);
    preview.label.hash(&mut h);
    for slot in slots {
        match *slot {
            OrderSlot::RoundDivider { round } => {
                0u8.hash(&mut h);
                round.hash(&mut h);
            }
            OrderSlot::Fighter { id, is_active } => {
                1u8.hash(&mut h);
                id.hash(&mut h);
                is_active.hash(&mut h);
                if let Some(c) = cards.iter().find(|c| c.id == id) {
                    c.name.hash(&mut h);
                    (c.control as u8).hash(&mut h);
                    ((c.hp_frac * 24.0) as i32).hash(&mut h);
                    ((c.energy_frac * 24.0) as i32).hash(&mut h);
                    c.disabled.hash(&mut h);
                    c.portrait.is_some().hash(&mut h);
                }
            }
        }
    }
    h.finish()
}
