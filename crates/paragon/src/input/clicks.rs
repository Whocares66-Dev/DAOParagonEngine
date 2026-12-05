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
use crate::scripting::ScriptWorld;
use crate::ui::hud::GuiTaken;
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

/// The frame's click messages, in the order they were sent.
pub(crate) fn handle(
    mut messages: MessageReader<KeyMessage>,
    buttons: Res<MouseButtons>,
    gui: Res<GuiTaken>,
    under: Res<UnderCursor>,
    over: Res<crate::ui::hud::PointerOverGui>,
    mut ground: ResMut<GroundClick>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    (mut cache, talks, sounds, mut selected, mut camera): (
        ResMut<crate::scripting::ScriptCache>,
        Option<Res<crate::conversation::dialogue::talks::Talks>>,
        Res<crate::audio::gamesound::InterfaceSounds>,
        ResMut<crate::ui::hud::Selected>,
        MessageWriter<crate::camera::CameraTarget>,
    ),
) {
    ground.0 = None;
    for &message in messages.read() {
        if released_by(message, &buttons).is_some_and(|button| gui.took_press(button)) {
            continue;
        }
        // An aim begun in the GUI mode lives on there (`GameModeGUI::PerformAbility` 0x00718110), and Escape cancels it.
        if message == KeyMessage::CancelAbilityTargeting {
            let (row, column) = world.0.input.aim.cancel();
            sounds.push(row, column);
            continue;
        }
        if !world.0.game_mode_controller.mode().is_explore_or_combat() {
            continue;
        }
        let object = match *under {
            UnderCursor::Object(id) => Some(id),
            _ => None,
        };
        match message {
            KeyMessage::PreMoveCharacterToLocation => world.0.pre_move_character_to_location(),
            KeyMessage::MoveCharacterToLocation => {
                let record = match *under {
                    UnderCursor::Ground { at, walkable } => Some((at.to_array(), walkable)),
                    _ => None,
                };
                match world.0.move_character_to_location(record) {
                    MoveClick::Click => sounds.push(
                        paragon_core::game::party::follow::CLICK_SOUND_INDEX,
                        paragon_core::game::party::follow::CLICK_SOUND,
                    ),
                    MoveClick::Walk(at) => ground.0 = Some(Clicked::At(Vec3::from_array(at))),
                    MoveClick::Nothing => {}
                }
            }
            KeyMessage::PerformPrimaryActionUnderCursor => {
                if let Some(target) = object {
                    let talkers = paragon_core::conversation::asking::with_conversation(&world.0);
                    crate::input::controls::act_on(
                        &mut world,
                        &install.0,
                        &mut cache,
                        talks.as_deref(),
                        target,
                        talkers,
                    );
                }
            }
            KeyMessage::SelectPartyMemberUnderCursor { inclusive } => {
                if let Some(target) = object {
                    let mut f = paragon_core::scripting::delivery::functions(&mut world.0);
                    paragon_core::game::party::selection::handle_message_select_party_member_under_cursor_message(
                        &mut f.game,
                        target,
                        inclusive,
                    );
                }
            }
            KeyMessage::SelectHostileUnderCursor => {
                if let Some(target) = object {
                    let host = crate::input::controls::ClickHost::new(&install.0, Vec::new());
                    crate::input::controls::order_functions(
                        &mut world,
                        &install.0,
                        &mut cache,
                        talks.as_deref(),
                        |f| paragon_core::gui::explore_actions::select_hostile_under_cursor(f, &host, target),
                    );
                    selected.0 = Some(target);
                }
            }
            KeyMessage::CenterOnObjectUnderCursor => {
                if let Some(target) = object {
                    crate::ui::hud::center_on_object(&mut world.0, target, &mut camera);
                }
            }
            KeyMessage::PerformAbilityOnTargetUnderCursor => {
                let portrait = over.targeted_player;
                crate::input::aim::perform_on_target_under_cursor(
                    &mut world,
                    &install.0,
                    &mut cache,
                    talks.as_deref(),
                    &under,
                    portrait,
                );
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
