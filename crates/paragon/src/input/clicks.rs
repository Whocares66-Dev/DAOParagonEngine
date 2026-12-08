//! What a click in the world does: the messages the mapper sends for the mouse's buttons, which the cursor's group let
//! through, handled as the explore mode's (and the combat mode's, which derives from it) handlers handle them, at their
//! dispatch, before the mode's update. The cursor's object and ground are the last update's pick ([`UnderCursor`]).
//!
//! Each message goes to the game mode controller, which offers it to the interface first and to the current mode only
//! if the interface declines it (0x00640080): here a release whose press the interface took is the interface's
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
use crate::input::controls::{GroundClick, MouseButtons, UnderCursor};
use crate::scripting::rules;
use crate::ui::hud::GuiTaken;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::input::{InputState, explore::MoveClick};
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::object_table::Objects;

/// The click messages' handling, after the frame's dispatch and before the mode's update.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClickMessages;

/// Which button's release a message comes from, for the interface's first refusal.
fn released_by(message: KeyMessage, buttons: MouseButtons) -> Option<MouseButton> {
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
}

/// Read the frame's clicks in dispatch order, on the pick the frame began with.
pub(crate) fn handle(
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    object_table: Option<Res<Objects>>,
    frame: Option<ClickFrame>,
    sounds: Option<Res<crate::audio::gamesound::InterfaceSounds>>,
) {
    let Some(mut frame) = frame.filter(|_| install.is_some() && object_table.is_some() && sounds.is_some()) else {
        return;
    };
    frame.ground.0 = None;
    let under = *frame.under;
    let portrait = frame.over.targeted_player;
    for &message in frame.messages.read() {
        if released_by(message, *frame.buttons).is_some_and(|button| frame.gui.took_press(button)) {
            continue;
        }
        if matches!(
            message,
            KeyMessage::CancelAbilityTargeting
                | KeyMessage::PreMoveCharacterToLocation
                | KeyMessage::MoveCharacterToLocation
                | KeyMessage::PerformPrimaryActionUnderCursor
                | KeyMessage::SelectPartyMemberUnderCursor { .. }
                | KeyMessage::SelectHostileUnderCursor
                | KeyMessage::CenterOnObjectUnderCursor
                | KeyMessage::PerformAbilityOnTargetUnderCursor
        ) {
            commands.queue(move |world: &mut World| apply_click(world, message, under, portrait));
        }
    }
}

/// Apply each click before the next. A click can run NSS and change the mode, selection or aim seen by later clicks.
fn apply_click(world: &mut World, message: KeyMessage, under: UnderCursor, portrait: Option<u32>) {
    // An aim begun in the GUI mode lives on there (`GameModeGUI::PerformAbility` 0x00718110), and Escape cancels
    // it.
    if message == KeyMessage::CancelAbilityTargeting {
        let (row, column) = world.resource_mut::<InputState>().aim.cancel();
        world
            .resource::<crate::audio::gamesound::InterfaceSounds>()
            .push(row, column);
        return;
    }
    if !world.resource::<GameModeController>().mode().is_explore_or_combat() {
        return;
    }
    let object = under.object();
    match message {
        KeyMessage::PreMoveCharacterToLocation => RulesWorld::from_ecs_mut(world).pre_move_character_to_location(),
        KeyMessage::MoveCharacterToLocation => {
            let record = match under {
                UnderCursor::Ground { at, walkable } => Some((at.to_array(), walkable)),
                _ => None,
            };
            match RulesWorld::from_ecs_mut(world).move_character_to_location(record) {
                MoveClick::Click => world.resource::<crate::audio::gamesound::InterfaceSounds>().push(
                    paragon_core::game::party::follow::CLICK_SOUND_INDEX,
                    paragon_core::game::party::follow::CLICK_SOUND,
                ),
                MoveClick::Walk(at) => {
                    world.resource_mut::<GroundClick>().0 = Some(Vec3::from_array(at));
                }
                MoveClick::Nothing => {}
            }
        }
        KeyMessage::PerformPrimaryActionUnderCursor => {
            if let Some(target) = object {
                let talkers = paragon_core::conversation::asking::with_conversation(RulesWorld::from_ecs(world));
                rules::with_scripts(world, |rules, install, cache, talks| {
                    crate::input::controls::act_on(rules, install, cache, talks, target, talkers);
                });
            }
        }
        KeyMessage::SelectPartyMemberUnderCursor { inclusive } => {
            if let Some(target) = object {
                let mut f = paragon_core::scripting::delivery::functions(RulesWorld::from_ecs_mut(world));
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
                        paragon_core::gui::explore_actions::select_hostile_under_cursor(f, &host, target);
                    });
                });
                if let Some(mut selected) = world.get_resource_mut::<crate::ui::hud::Selected>() {
                    selected.0 = Some(target);
                }
            }
        }
        KeyMessage::CenterOnObjectUnderCursor => {
            if let Some(target) = object {
                let snap = crate::ui::hud::center_on_object(RulesWorld::from_ecs_mut(world), target);
                world.write_message(snap);
            }
        }
        KeyMessage::PerformAbilityOnTargetUnderCursor => {
            rules::with_scripts(world, |rules, install, cache, talks| {
                crate::input::aim::perform_on_target_under_cursor(rules, install, cache, talks, &under, portrait);
            });
        }
        _ => {}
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

    #[test]
    fn a_press_arms_movement_before_the_pick_systems_run() {
        use crate::audio::gamesound::InterfaceSounds;
        use crate::ui::hud::PointerOverGui;
        use crate::world::level::Install;
        use paragon_core::input::InputState;

        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        rules::rules_into(app.world_mut(), world);
        let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
        let install = paragon_assets::Index::build(&empty, None, None).expect("empty install index");
        app.insert_resource(Install(std::sync::Arc::new(install)))
            .insert_resource(MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            .init_resource::<GuiTaken>()
            .init_resource::<GroundClick>()
            .init_resource::<UnderCursor>()
            .init_resource::<PointerOverGui>()
            .init_resource::<InterfaceSounds>()
            .add_message::<KeyMessage>()
            .add_systems(PreUpdate, handle.in_set(ClickMessages))
            .add_systems(
                PreUpdate,
                (|input: Res<InputState>| assert!(input.explore.move_armed())).after(ClickMessages),
            );
        app.world_mut().write_message(KeyMessage::PreMoveCharacterToLocation);
        app.world_mut().run_schedule(PreUpdate);
    }

    /// A click acts on the pick its frame began with: the frame's click messages are handled as the input is
    /// dispatched, before the mode's update makes the frame's pick. [`EclipseGame::Update` 0x00412EB0: the dispatch,
    /// then `FrameUpdate`; `GameModeExplore::Update` 0x00712F90 calls `UpdateCursor` 0x0070F270 at 0x0071306A]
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
