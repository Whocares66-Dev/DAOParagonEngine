//! Authentic `DAOTurnBased` `"Use when turn-based"` checkbox embedded right beside `"Disable tactics"`
//! on Dragon Age's Tactics book screen (`ModScreenState.tactics_creature`).

use paragon_plugin::prelude::*;

use crate::core::types::PartyControl;
use crate::plugin::state::TurnBasedState;

#[derive(Component)]
pub struct TacticsCheckboxRoot;

#[derive(Component)]
pub struct UseWhenTurnBasedButton {
    tag: String,
    is_hero: bool,
}

#[derive(Resource, Default)]
pub struct TacticsUiState {
    root: Option<Entity>,
    rendered_creature: Option<u32>,
    rendered_checked: bool,
    rendered_has_fonts: bool,
}

/// Syncs the `"Use when turn-based"` checkbox inside the Tactics book whenever a party member's
/// Tactics page is open.
pub fn sync_tactics_checkbox(world: &mut World) {
    if !world.contains_resource::<ActiveModule>() {
        return;
    }

    // Handle clicks on the checkbox before deciding whether to rebuild.
    let mut clicked: Option<(String, bool)> = None;
    {
        let mut q = world.query::<(&UseWhenTurnBasedButton, &ModInteractive)>();
        for (btn, inter) in q.iter(world) {
            if inter.just_clicked {
                clicked = Some((btn.tag.clone(), btn.is_hero));
                break;
            }
        }
    }
    if let Some((tag, is_hero)) = clicked {
        let state = world.resource::<TurnBasedState>().clone();
        let mut m = state.machine.lock().unwrap();
        let default_ctrl = m.settings.party_control;
        m.party_tactics.toggle(&tag, is_hero, default_ctrl);
        world.resource_mut::<TacticsUiState>().rendered_creature = None;
    }

    let creature_id = world.resource::<ModScreenState>().tactics_creature;
    let Some(creature_id) = creature_id else {
        if let Some(root) = world.resource_mut::<TacticsUiState>().root.take() {
            world.despawn(root);
        }
        world.resource_mut::<TacticsUiState>().rendered_creature = None;
        return;
    };

    let (tag, is_hero) = {
        let rules = ParagonWorld::from_ecs(world);
        let tag = rules.get(creature_id).map_or_else(String::new, |o| o.tag.clone());
        (tag, rules.is_hero(creature_id))
    };

    let checked = {
        let state = world.resource::<TurnBasedState>();
        let m = state.machine.lock().unwrap();
        m.party_tactics
            .effective_control(&tag, is_hero, m.settings.party_control)
            == PartyControl::Tactics
    };
    let has_fonts = world.resource::<ModUiArt>().has_fonts();
    {
        let ui = world.resource::<TacticsUiState>();
        if ui.root.is_some()
            && ui.rendered_creature == Some(creature_id)
            && ui.rendered_checked == checked
            && ui.rendered_has_fonts == has_fonts
        {
            return;
        }
    }

    if let Some(old) = world.resource_mut::<TacticsUiState>().root.take() {
        world.despawn(old);
    }

    let font_body = {
        let art = world.resource::<ModUiArt>();
        art.font_body().or_else(|| art.font_heading())
    };

    // Positioned at the bottom-left parchment of the centered Tactics book right next to
    // `"Disable tactics"`, matching `DAOTurnBased/ui/tactics`.
    let root = world
        .spawn((
            TacticsCheckboxRoot,
            GlobalZIndex(190),
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Percent(31.2),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                justify_content: JustifyContent::Center,
                align_items: AlignItems::Center,
                ..default()
            },
        ))
        .with_children(|wrap| {
            wrap.spawn(Node {
                width: Val::Px(468.0),
                padding: UiRect::left(Val::Px(108.0)),
                ..default()
            })
            .with_children(|offset| {
                offset
                    .spawn((
                        UseWhenTurnBasedButton { tag, is_hero },
                        BlocksWorldPointer,
                        ModInteractive::default(),
                        Node {
                            flex_direction: FlexDirection::Row,
                            align_items: AlignItems::Center,
                            column_gap: Val::Px(6.0),
                            padding: UiRect::axes(Val::Px(3.0), Val::Px(1.0)),
                            ..default()
                        },
                    ))
                    .with_children(|btn| {
                        // Authentic parchment-styled square checkbox matching `Disable tactics`
                        btn.spawn((
                            Node {
                                width: Val::Px(15.0),
                                height: Val::Px(15.0),
                                justify_content: JustifyContent::Center,
                                align_items: AlignItems::Center,
                                border: UiRect::all(Val::Px(1.5)),
                                ..default()
                            },
                            BackgroundColor(Color::srgba(0.16, 0.12, 0.08, 0.92)),
                            BorderColor::all(Color::srgba(0.42, 0.31, 0.18, 0.95)),
                        ))
                        .with_children(|box_el| {
                            if checked {
                                box_el.spawn((
                                    Text::new("+"),
                                    ModUiArt::make_text_font(font_body.as_ref(), 13.0),
                                    TextColor(Color::srgb(0.95, 0.87, 0.62)),
                                ));
                            }
                        });
                        btn.spawn((
                            Text::new("Use when turn-based"),
                            ModUiArt::make_text_font(font_body.as_ref(), 10.5),
                            TextColor(if is_hero {
                                Color::srgb(0.36, 0.30, 0.24)
                            } else {
                                Color::srgb(0.18, 0.13, 0.08)
                            }),
                        ));
                    });
            });
        })
        .id();

    let mut ui = world.resource_mut::<TacticsUiState>();
    ui.root = Some(root);
    ui.rendered_creature = Some(creature_id);
    ui.rendered_checked = checked;
    ui.rendered_has_fonts = has_fonts;
}
