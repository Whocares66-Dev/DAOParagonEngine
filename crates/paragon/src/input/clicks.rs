//! What a click in the world does: the messages the mapper sends for the mouse's buttons, which the cursor's group let
//! through, handled as the explore mode's (and the combat mode's, which derives from it) handlers handle them, at their
//! dispatch, before the mode's update. The cursor's object and ground are the last update's pick ([`UnderCursor`]).
//!
//! Each message goes to the game mode controller, which offers it to the interface first and to the current mode only if
//! the interface declines it (0x00640080): here a release whose press the interface took is the interface's
//! ([`GuiTaken::took_press`], #253), and only the explore and combat modes take the world's clicks.
//!
//! - The act button's press: `PreMoveCharacterToLocationMessage` (0x0070AAF0) arms the move; its release:
//!   `PerformPrimaryActionOnTargetUnderCursorMessage` (0x007132B0) on the cursor's object, and
//!   `MoveCharacterToLocationMessage` (0x0070C9A0), the walk to the ground under the cursor (walk.rs `click_route`).
//! - The select button's release: `SelectPartyMemberUnderCursorMessage` (0x0070C0B0, `1` with Shift adding),
//!   `SelectHostileUnderCursorMessage` (0x00712DE0); its double click: `CenterOnObjectUnderCursorMessage` (0x0070C100).
//! - While an ability is aimed: `PerformAbilityOnTargetUnderCursorMessage` (0x007116C0) on the select button's release,
//!   `CancelAbilityTargetingMessage` (0x00711AC0) on the act button's release and Escape.

use crate::input::KeyMessage;
use crate::input::controls::{Clicked, GroundClick, MouseButtons, UnderCursor};
use crate::scripting::rules;
use crate::ui::hud::GuiTaken;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_core::input::explore::MoveClick;

/// The click messages' handling, after the frame's dispatch and before the mode's update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClickMessages;

/// Which button's release a message comes from, for the interface's first refusal.
fn released_by(message: KeyMessage, buttons: &MouseButtons) -> Option<MouseButton> {
    match message {
        KeyMessage::MoveCharacterToLocation | KeyMessage::PerformPrimaryActionUnderCursor => Some(buttons.act),
        KeyMessage::SelectPartyMemberUnderCursor { .. }
        | KeyMessage::SelectHostileUnderCursor
        | KeyMessage::PerformAbilityOnTargetUnderCursor => Some(buttons.select),
        _ => None,
    }
}

/// What the clicks' handling reads of the app, and the pick it acts on.
#[derive(SystemParam)]
pub(crate) struct ClickFrame<'w, 's> {
    messages: MessageReader<'w, 's, KeyMessage>,
    buttons: Res<'w, MouseButtons>,
    gui: Res<'w, GuiTaken>,
    under: Res<'w, UnderCursor>,
    over: Res<'w, crate::ui::hud::PointerOverGui>,
    ground: ResMut<'w, GroundClick>,
    sounds: Res<'w, crate::audio::gamesound::InterfaceSounds>,
}

/// The frame's click messages, in the order they were sent. Exclusive: each click runs the rules whole (an order's events
/// at once on the scripts), between which the app's own answers are kept.
pub(crate) fn handle(world: &mut World, frame: &mut SystemState<ClickFrame>) {
    if !rules::has_rules(world) || !world.contains_resource::<crate::world::level::Install>() {
        return;
    }
    let (messages, under, portrait, sounds) = {
        let Ok(mut f) = frame.get_mut(world) else {
            return;
        };
        f.ground.0 = None;
        let buttons = *f.buttons;
        let gui = &f.gui;
        // A release whose press the interface took is the interface's.
        let messages: Vec<KeyMessage> = f
            .messages
            .read()
            .copied()
            .filter(|&message| !released_by(message, &buttons).is_some_and(|button| gui.took_press(button)))
            .collect();
        (messages, *f.under, f.over.targeted_player, f.sounds.clone())
    };
    for message in messages {
        // An aim begun in the GUI mode lives on there (`GameModeGUI::PerformAbility` 0x00718110), and Escape cancels it.
        if message == KeyMessage::CancelAbilityTargeting {
            let (row, column) = rules::rules_mut(world).input_mut().aim.cancel();
            sounds.push(row, column);
            continue;
        }
        if !rules::rules(world).game_mode_controller().mode().is_explore_or_combat() {
            continue;
        }
        let object = match under {
            UnderCursor::Object(id) => Some(id),
            _ => None,
        };
        match message {
            KeyMessage::PreMoveCharacterToLocation => rules::rules_mut(world).pre_move_character_to_location(),
            KeyMessage::MoveCharacterToLocation => {
                let record = match under {
                    UnderCursor::Ground { at, walkable } => Some((at.to_array(), walkable)),
                    _ => None,
                };
                match rules::rules_mut(world).move_character_to_location(record) {
                    MoveClick::Click => sounds.push(
                        paragon_core::game::party::follow::CLICK_SOUND_INDEX,
                        paragon_core::game::party::follow::CLICK_SOUND,
                    ),
                    MoveClick::Walk(at) => {
                        world.resource_mut::<GroundClick>().0 = Some(Clicked::At(Vec3::from_array(at)));
                    }
                    MoveClick::Nothing => {}
                }
            }
            KeyMessage::PerformPrimaryActionUnderCursor => {
                if let Some(target) = object {
                    let talkers = paragon_core::conversation::asking::with_conversation(rules::rules(world));
                    rules::with_scripts(world, |rules, install, cache, talks| {
                        crate::input::controls::act_on(rules, install, cache, talks, target, talkers)
                    });
                }
            }
            KeyMessage::SelectPartyMemberUnderCursor { inclusive } => {
                if let Some(target) = object {
                    let mut f = paragon_core::scripting::delivery::functions(rules::rules_mut(world));
                    paragon_core::game::party::selection::handle_message_select_party_member_under_cursor_message(
                        &mut f.game,
                        target,
                        inclusive,
                    );
                }
            }
            KeyMessage::SelectHostileUnderCursor => {
                if let Some(target) = object {
                    rules::with_scripts(world, |rules, install, cache, talks| {
                        let host = crate::input::controls::ClickHost::new(install, Vec::new());
                        crate::scripting::with_world_functions(rules, install, cache, talks, |f| {
                            paragon_core::gui::explore_actions::select_hostile_under_cursor(f, &host, target)
                        })
                    });
                    if let Some(mut selected) = world.get_resource_mut::<crate::ui::hud::Selected>() {
                        selected.0 = Some(target);
                    }
                }
            }
            KeyMessage::CenterOnObjectUnderCursor => {
                if let Some(target) = object {
                    let snap = crate::ui::hud::center_on_object(rules::rules_mut(world), target);
                    world.write_message(snap);
                }
            }
            KeyMessage::PerformAbilityOnTargetUnderCursor => {
                rules::with_scripts(world, |rules, install, cache, talks| {
                    crate::input::aim::perform_on_target_under_cursor(rules, install, cache, talks, &under, portrait)
                });
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: the object the last update's pick found, and the one this frame's pick finds.
    const LAST: u32 = 7;
    const THIS: u32 = 8;

    /// What the click's handling saw under the cursor.
    #[derive(Resource, Default)]
    struct Seen(Option<UnderCursor>);

    /// A click acts on the pick its frame began with: the frame's click messages are handled as the input is dispatched,
    /// before the mode's update makes the frame's pick. [`EclipseGame::Update` 0x00412EB0: the dispatch, then
    /// `FrameUpdate`; `GameModeExplore::Update` 0x00712F90 calls `UpdateCursor` 0x0070F270 at 0x0071306A]
    #[test]
    fn a_click_acts_on_the_pick_its_frame_began_with() {
        let mut app = App::new();
        // The order alone is asked: the input's own systems, which need the install, are passed over.
        app.set_error_handler(bevy::ecs::error::ignore);
        app.add_plugins((crate::input::InputPlugin, crate::input::controls::ControlsPlugin))
            .init_resource::<Seen>()
            .insert_resource(UnderCursor::Object(LAST))
            .add_systems(
                PreUpdate,
                (|under: Res<UnderCursor>, mut seen: ResMut<Seen>| seen.0 = Some(*under)).in_set(ClickMessages),
            )
            .add_systems(
                PreUpdate,
                (|mut under: ResMut<UnderCursor>| *under = UnderCursor::Object(THIS))
                    .in_set(crate::input::controls::Pick),
            );
        app.world_mut().run_schedule(PreUpdate);
        assert_eq!(app.world().resource::<Seen>().0, Some(UnderCursor::Object(LAST)));
        assert_eq!(*app.world().resource::<UnderCursor>(), UnderCursor::Object(THIS));
    }
}
