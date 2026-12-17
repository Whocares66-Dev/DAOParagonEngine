//! What a click in the world does: the messages the mapper sends for the mouse's buttons, which the cursor's group let
//! through, handled as the explore mode's (and the combat mode's, which derives from it) handlers handle them, at their
//! dispatch, before the mode's update. The cursor's object and ground are the last update's pick ([`UnderCursor`]).
//!
//! Each message goes to the game mode controller, which offers it to the interface first and to the current mode only
//! if the interface declines it (0x00640080): here a release whose press the interface took is the interface's
//! ([`GuiTaken::took_press`], #253), and only the explore and combat modes take the world's clicks. A portrait is the
//! exception the exe makes: its rollover names its creature as the interface's targeted player, which `UpdateCursor`
//! (0x0070F270) makes the cursor's object whatever the pick met, the cursor's group is then `CursorOverPortrait`
//! (`UpdateInputContext` 0x00710120), whose rules let the select, centre and action messages through, and the interface
//! has no handler for them, so the mode acts on the portrait's creature as on one clicked in the world: a left click
//! selects it (0x0070C0B0), a right click is the primary action (0x007132B0), which for another member of the party is
//! `Orders::Talk` (0x007F64C0).
//!
//! - The act button's press: `PreMoveCharacterToLocationMessage` (0x0070AAF0) arms the move; its release:
//!   the primary action (0x007132B0) or, with Shift, the secondary (0x00713300) on the cursor's object, and
//!   `MoveCharacterToLocationMessage` (0x0070C9A0), the walk to the ground under the cursor (walk.rs `click_route`).
//! - The select button's release: `SelectPartyMemberUnderCursorMessage` (0x0070C0B0, `1` with Shift adding),
//!   `SelectHostileUnderCursorMessage` (0x00712DE0); its double click: `CenterOnObjectUnderCursorMessage` (0x0070C100).
//! - While an ability is aimed: `PerformAbilityOnTargetUnderCursorMessage` (0x007116C0) on the select button's release,
//!   `CancelAbilityTargetingMessage` (0x00711AC0) on the act button's release and Escape.

use crate::audio::gamesound::InterfaceSounds;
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
        KeyMessage::MoveCharacterToLocation
        | KeyMessage::PerformPrimaryActionUnderCursor
        | KeyMessage::PerformSecondaryActionUnderCursor => Some(buttons.act),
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
    sounds: Option<Res<InterfaceSounds>>,
) {
    let Some(mut frame) = frame.filter(|_| install.is_some() && object_table.is_some() && sounds.is_some()) else {
        return;
    };
    frame.ground.0 = None;
    let under = *frame.under;
    let portrait = frame.over.targeted_player;
    // The cursor's object is a portrait's creature: the press was on the interface, and the message is the mode's.
    let on_portrait = portrait.is_some() && under.object() == portrait;
    for &message in frame.messages.read() {
        if !on_portrait && released_by(message, *frame.buttons).is_some_and(|button| frame.gui.took_press(button)) {
            continue;
        }
        if message == KeyMessage::CancelAbilityTargeting {
            // A GUI-mode aim can be canceled and an earlier click may have replaced it.
            commands.run_system_cached(cancel_aim);
        } else if matches!(
            message,
            KeyMessage::PreMoveCharacterToLocation
                | KeyMessage::MoveCharacterToLocation
                | KeyMessage::PerformPrimaryActionUnderCursor
                | KeyMessage::PerformSecondaryActionUnderCursor
                | KeyMessage::SelectPartyMemberUnderCursor { .. }
                | KeyMessage::SelectHostileUnderCursor
                | KeyMessage::CenterOnObjectUnderCursor
                | KeyMessage::PerformAbilityOnTargetUnderCursor
        ) {
            commands.queue(move |world: &mut World| apply_click(world, message, under, portrait));
        }
    }
}

fn cancel_aim(mut input: ResMut<InputState>, sounds: Res<InterfaceSounds>) {
    let (row, column) = input.aim.cancel();
    sounds.push(row, column);
}

/// Apply each click before the next. A click can run NSS and change the mode, selection or aim seen by later clicks.
fn apply_click(world: &mut World, message: KeyMessage, under: UnderCursor, portrait: Option<u32>) {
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
                MoveClick::Click => world.resource::<InterfaceSounds>().push(
                    paragon_core::game::party::follow::CLICK_SOUND_INDEX,
                    paragon_core::game::party::follow::CLICK_SOUND,
                ),
                MoveClick::Walk(at) => {
                    world.resource_mut::<GroundClick>().0 = Some(Vec3::from_array(at));
                }
                MoveClick::Nothing => {}
            }
        }
        KeyMessage::PerformPrimaryActionUnderCursor | KeyMessage::PerformSecondaryActionUnderCursor => {
            if let Some(target) = object {
                crate::input::controls::act_on(world, target, message == KeyMessage::PerformSecondaryActionUnderCursor);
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
                        paragon_core::gui::explore_actions::select_hostile_under_cursor(&mut f.game, &host, target);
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

    /// A click on a portrait is the mode's, on the portrait's creature (`UpdateCursor` 0x0070F270 makes the targeted
    /// player the cursor's object; the cursor's group `CursorOverPortrait` lets the messages through): the press is on
    /// the interface, and still a right click orders the controlled creature to talk to the member (`Orders::Talk`
    /// 0x007F64C0: the START_CONVERSATION command, the member the target) and a left click selects the member
    /// (0x0070C0B0). A press the interface took with no portrait under the cursor stays the interface's.
    #[test]
    fn a_click_on_a_portrait_is_the_modes_on_its_creature() {
        use crate::audio::gamesound::InterfaceSounds;
        use crate::ui::hud::PointerOverGui;
        use crate::world::level::Install;
        use paragon_core::game::commands::START_CONVERSATION;
        use paragon_core::game::party::selection;
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::properties::PropertyValue;
        use paragon_core::world::state::object::ObjectType;

        let mut world = paragon_core::world::World::default();
        world
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let hero = world.hero();
        selection::restore_selected(&mut world, hero, OBJECT_INVALID);
        let area = world.place(hero).map_or(0, |o| o.area);
        let member = world.add(
            ObjectType::Creature,
            "member",
            "member",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        for id in [hero, member] {
            world.store_property(id, paragon_core::game::combat::HEALTH, PropertyValue::Current, 5.0);
        }
        paragon_core::game::party::membership::set_follower_state(&mut world, member, 1);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("test-empty-install");
        let install = paragon_assets::Index::build(&empty, None, None).expect("empty install index");
        app.insert_resource(Install(std::sync::Arc::new(install)))
            .insert_resource(MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            // Both buttons' presses were the interface's: the pointer is on a portrait's movie.
            .insert_resource(GuiTaken(true, [true, true, false]))
            .init_resource::<GroundClick>()
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<InterfaceSounds>()
            .insert_resource(UnderCursor::Object(member))
            .init_resource::<PointerOverGui>()
            .add_message::<KeyMessage>()
            .add_systems(PreUpdate, handle.in_set(ClickMessages));
        let talks_to = |app: &App| {
            rules::rules(app.world()).orders(hero).is_some_and(|o| {
                o.commands
                    .iter()
                    .chain(&o.current)
                    .any(|c| c.kind == START_CONVERSATION && c.objects == [member])
            })
        };

        // No portrait under the cursor (the object is the world's, the press the interface's): nothing.
        app.world_mut()
            .write_message(KeyMessage::PerformPrimaryActionUnderCursor);
        app.update();
        assert!(!talks_to(&app), "a press the interface took is not the world's");

        app.world_mut().resource_mut::<PointerOverGui>().over = true;
        app.world_mut().resource_mut::<PointerOverGui>().targeted_player = Some(member);
        app.world_mut()
            .write_message(KeyMessage::PerformPrimaryActionUnderCursor);
        app.update();
        assert!(
            talks_to(&app),
            "the controlled creature is ordered to talk to the portrait's member"
        );

        assert_eq!(selection::controlled(rules::rules(app.world()).party_state()), hero);
        app.world_mut()
            .write_message(KeyMessage::SelectPartyMemberUnderCursor { inclusive: false });
        app.update();
        assert_eq!(
            selection::controlled(rules::rules(app.world()).party_state()),
            member,
            "a left click on the portrait selects its member"
        );
    }

    /// A click acts on the pick its frame began with: the frame's click messages are handled as the input is
    /// dispatched, before the mode's update makes the frame's pick. [`EclipseGame::Update` 0x00412EB0: the dispatch,
    /// then `FrameUpdate`; `GameModeExplore::Update` 0x00712F90 calls `UpdateCursor` 0x0070F270 at 0x0071306A]
    #[test]
    fn a_click_acts_on_the_pick_its_frame_began_with() {
        let mut app = App::new();
        // The order alone is asked: the input's own systems, which need the install, are passed over.
        app.set_error_handler(bevy::ecs::error::ignore);
        app.add_plugins(crate::input::InputPlugin)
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
