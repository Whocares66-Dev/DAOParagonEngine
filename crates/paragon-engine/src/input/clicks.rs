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
//!   `MoveCharacterToLocationMessage` (0x0070C9A0), the walk to the ground under the cursor (grid_overlay.rs `click_route`).
//! - The select button's release: `SelectPartyMemberUnderCursorMessage` (0x0070C0B0, `1` with Shift adding),
//!   `SelectHostileUnderCursorMessage` (0x00712DE0); its double click: `CenterOnObjectUnderCursorMessage` (0x0070C100).
//! - While an ability is aimed: `PerformAbilityOnTargetUnderCursorMessage` (0x007116C0) on the select button's release,
//!   `CancelAbilityTargetingMessage` (0x00711AC0) on the act button's release and Escape.

use crate::audio::gamesound::InterfaceSounds;
use crate::input::KeyMessage;
use crate::input::controls::{MouseButtons, UnderCursor};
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
pub(crate) struct ClickFrame<'w> {
    buttons: Res<'w, MouseButtons>,
    gui: Res<'w, GuiTaken>,
    under: Res<'w, UnderCursor>,
    over: Res<'w, crate::ui::hud::PointerOverGui>,
}

/// InputMapper::Dispatch (0x0087D690) sends party keys, quickslots and clicks in the same message stream.
/// Keep that order across rebindings. Only clicks need a pick and the interface resources.
pub(crate) fn handle(
    mut commands: Commands,
    mut messages: MessageReader<KeyMessage>,
    install: Option<Res<crate::world::level::Install>>,
    object_table: Option<Res<Objects>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    frame: Option<ClickFrame>,
    sounds: Option<Res<InterfaceSounds>>,
) {
    if object_table.is_none() {
        return;
    }
    let frame = frame.filter(|_| install.is_some() && sounds.is_some());
    for &message in messages.read() {
        if party.is_some() && crate::movement::follow::queue_party_message(message, &mut commands) {
            continue;
        }
        if matches!(message, KeyMessage::ActivateQuickslot(_) | KeyMessage::SwitchWeaponSet) {
            commands.queue(move |world: &mut World| crate::ui::hud::quickbar_key(world, message));
            continue;
        }
        let Some(frame) = &frame else { continue };
        let under = *frame.under;
        let portrait = frame.over.targeted_player;
        // The cursor's object is a portrait's creature: the press was on the interface, and the message is the mode's.
        let on_portrait = portrait.is_some() && under.object() == portrait;
        if !on_portrait && released_by(message, *frame.buttons).is_some_and(|button| frame.gui.took_press(button)) {
            continue;
        }
        if matches!(
            message,
            KeyMessage::CancelAbilityTargeting
                | KeyMessage::PreMoveCharacterToLocation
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

/// Apply each click before the next. A click can run NSS and change the mode, selection or aim seen by later clicks.
fn apply_click(world: &mut World, message: KeyMessage, under: UnderCursor, portrait: Option<u32>) {
    if !world.resource::<GameModeController>().mode().is_explore_or_combat() {
        return;
    }
    let object = under.object();
    match message {
        KeyMessage::CancelAbilityTargeting => {
            let (row, column) = world.resource_mut::<InputState>().aim.cancel();
            world.resource::<InterfaceSounds>().push(row, column);
        }
        KeyMessage::PreMoveCharacterToLocation => RulesWorld::from_ecs_mut(world).pre_move_character_to_location(),
        KeyMessage::MoveCharacterToLocation => {
            let record = under.ground().map(|(at, can_move)| (at.to_array(), can_move));
            match RulesWorld::from_ecs_mut(world).move_character_to_location(record) {
                MoveClick::Click => world.resource::<InterfaceSounds>().push(
                    paragon_core::game::party::follow::CLICK_SOUND_INDEX,
                    paragon_core::game::party::follow::CLICK_SOUND,
                ),
                MoveClick::Walk(at) => crate::movement::walk::grid_overlay::click_route(world, Vec3::from_array(at)),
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
                    crate::scripting::with_world_functions(rules, install, cache, talks, |f| {
                        paragon_core::gui::explore_actions::select_hostile_under_cursor(&mut f.game, target);
                    });
                });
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
pub(crate) mod tests {
    use super::*;

    /// Fixture: the object the last update's pick found, and the one this frame's pick finds.
    const LAST: u32 = 7;
    const THIS: u32 = 8;

    /// What the click's handling saw under the cursor.
    #[derive(Resource, Default)]
    struct Seen(Option<UnderCursor>);

    #[test]
    fn a_press_arms_movement_before_the_pick_systems_run() {
        let (mut app, _, _) = click_app();
        app.insert_resource(UnderCursor::Nothing).add_systems(
            PreUpdate,
            (|input: Res<InputState>| assert!(input.explore.move_armed())).after(ClickMessages),
        );
        app.world_mut().write_message(KeyMessage::PreMoveCharacterToLocation);
        app.world_mut().run_schedule(PreUpdate);
    }

    pub(crate) fn click_app() -> (App, u32, u32) {
        use crate::world::level::Install;
        use paragon_core::game::party::selection;
        use paragon_core::scripting::value::OBJECT_INVALID;
        use paragon_core::world::properties::PropertyValue;
        use paragon_core::world::state::object::ObjectType;

        let mut world = paragon_core::world::World::default();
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
        let mut app = click_app_in(world, Install(crate::test_support::empty_install()));
        app.insert_resource(UnderCursor::Object(member));
        (app, hero, member)
    }

    fn click_app_in(mut world: RulesWorld, install: crate::world::level::Install) -> App {
        world
            .game_mode_controller_mut()
            .set_mode_for_test(paragon_core::gui::GameMode::Explore);
        let mut app = App::new();
        rules::rules_into(app.world_mut(), world);
        app.insert_resource(install)
            .insert_resource(MouseButtons {
                act: MouseButton::Right,
                select: MouseButton::Left,
            })
            .init_resource::<GuiTaken>()
            .init_resource::<crate::scripting::ScriptCache>()
            .init_resource::<InterfaceSounds>()
            .init_resource::<crate::ui::hud::PointerOverGui>()
            .add_message::<KeyMessage>()
            .add_systems(PreUpdate, handle.in_set(ClickMessages));
        app
    }

    /// RawInputWin32::Poll (0x008804F0) reads the keyboard before the mouse. InputMapper::Dispatch
    /// (0x0087D690) sends those messages in order, so releasing the mouse on the hero's portrait
    /// after F2 in one poll selects the companion (0x00639FB0) and then the hero (0x0070C0B0).
    #[test]
    fn a_portrait_release_after_f2_in_one_poll_controls_the_hero() {
        use crate::ui::hud::PointerOverGui;
        use paragon_core::game::party::selection::{SelectionSet, controlled};

        let (mut app, hero, member) = click_app();
        app.insert_resource(GuiTaken(true, [true, true, false]))
            .add_message::<crate::camera::CameraTarget>();
        crate::movement::follow::register(&mut app);
        let slot = |index| KeyMessage::SelectPartyMember {
            index,
            inclusive: false,
        };
        let click = KeyMessage::SelectPartyMemberUnderCursor { inclusive: false };
        // Rebinding can also put the party slot after the click. Both orders select
        // the companion first and then the hero, using different portraits.
        for (portrait, messages) in [(hero, [slot(1), click]), (member, [click, slot(0)])] {
            app.insert_resource(UnderCursor::Object(portrait));
            app.world_mut().resource_mut::<PointerOverGui>().over = true;
            app.world_mut().resource_mut::<PointerOverGui>().targeted_player = Some(portrait);
            let mut changes = app.world().resource::<Messages<SelectionSet>>().get_cursor_current();
            for message in messages {
                app.world_mut().write_message(message);
            }
            app.update();

            assert_eq!(
                controlled(rules::rules(app.world()).party_state()),
                hero,
                "{messages:?}"
            );
            let sets = app.world().resource::<Messages<SelectionSet>>();
            assert_eq!(
                changes.read(sets).map(|set| (set.from, set.to)).collect::<Vec<_>>(),
                [(hero, member), (member, hero)],
                "{messages:?}"
            );
        }
    }

    /// Poll (0x008804F0) reads the keyboard at 0x00880501, then the mouse at 0x00880509.
    /// The same right press, right release and party-slot press thus send the slot first
    /// for F2, last for a binding to the mouse's side button. Dispatch sends each message
    /// before advancing to the next (0x0087D8E3, 0x0087D8EB).
    fn dispatch_ground_move(app: &mut App, hero: u32, member: u32, at: Vec3, select_with_mouse: bool) -> [bool; 2] {
        use crate::input::word::{mouse_code, scancode};
        use crate::vector::ToCore;
        use paragon_core::game::{commands::MOVE_TO_LOCATION, party::selection::controlled};
        use paragon_core::input::bindings::{ActionKeys, Mapper, RawInput, Record, Remapping};
        use paragon_core::input::modes::{InputModes, Slot};
        use paragon_core::input::tables::{Action, Group};
        use paragon_core::input::word::{InputWord, mouse};

        // The camera marker still identifies the previous selection when the click is dispatched.
        crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            hero,
            (
                crate::movement::follow::Controlled,
                crate::world::level::Walker::default(),
            ),
        );
        app.insert_resource(UnderCursor::Ground {
            at,
            walkable: true,
            can_move: true,
        });

        let mut keys = ActionKeys::load(Vec::<(String, String)>::new(), None);
        let select = if select_with_mouse {
            let code = mouse_code(MouseButton::Back).unwrap();
            keys.set_key(Action::SelectPartyMember2, 0, InputWord::mouse(code))
                .unwrap();
            Record::Button { code, down: true }
        } else {
            Record::Key {
                code: scancode(KeyCode::F2).unwrap(),
                down: true,
            }
        };
        let right = |down| Record::Button {
            code: mouse::RIGHT,
            down,
        };
        let events = RawInput::default().poll(&[right(true), right(false), select], false, (false, false), 1000);
        let mut modes = InputModes::default();
        modes.activate(Slot::GameMode, Group::GameModeExplore);
        modes.activate(Slot::Cursor, Group::CursorOverStaticGeometry);
        let dispatched = Mapper::build(&keys).dispatch(&events, &modes, &mut Remapping::default(), &mut keys);
        for message in dispatched.messages.into_iter().filter_map(KeyMessage::from_text) {
            app.world_mut().write_message(message);
        }
        // DispatchInput already queued the order before FrameUpdate starts the world pass.
        app.world_mut().run_schedule(PreUpdate);

        let w = rules::rules(app.world());
        assert_eq!(controlled(w.party_state()), member);
        [hero, member].map(|id| {
            w.orders(id).is_some_and(|orders| {
                orders
                    .commands
                    .iter()
                    .chain(&orders.current)
                    .any(|c| c.kind == MOVE_TO_LOCATION && c.location().is_some_and(|dest| dest.position == at.core()))
            })
        })
    }

    fn ground_move_recipients(select_with_mouse: bool) -> [bool; 2] {
        use crate::world::level::Walker;
        use paragon_core::game::combat::HEALTH;
        use paragon_core::world::properties::PropertyValue;

        let (mut app, hero, member) = click_app();
        crate::scripting::objects::spawn_drawing(app.world_mut(), member, Walker::default());
        if !select_with_mouse {
            // As the old controller falls, F2 selects the living companion before the release.
            rules::rules_mut(app.world_mut()).store_property(hero, HEALTH, PropertyValue::Current, 0.0);
        }
        dispatch_ground_move(&mut app, hero, member, Vec3::new(2.0, 1.0, 0.0), select_with_mouse)
    }

    /// MoveTo (0x0070BE80) uses the selected creature's steering, created by InitMembers
    /// (0x006B4070) before its model has appeared.
    #[test]
    fn selecting_an_undrawn_follower_orders_it_before_its_figure_arrives() {
        use crate::movement::walk::{LevelGrid, grid_overlay::Route, install_level_grid};
        use crate::vector::ToGlam;
        use crate::world::level::{Install, ShownArea};
        use paragon_core::game::combat::HEALTH;
        use paragon_core::game::commands::Location;
        use paragon_core::game::party::{membership, selection};
        use paragon_core::world::properties::PropertyValue;
        use paragon_core::world::state::object::ObjectType;

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let grid = crate::movement::walkgrid::tests::test_grid(vec![1; 16 * 16], 16);
        let (from, at) = (grid.centre(5, 4), grid.centre(5, 11));
        let mut w = crate::scripting::world_of_campaign(&crate::test_support::game().unwrap(), &install);
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), from);
        install_level_grid(&mut w, &mut LevelGrid(Some(grid)), &install, Some(area));
        w.place_mut(hero).unwrap().area = area;
        w.place_mut(hero).unwrap().position = from;
        w.store_property(hero, HEALTH, PropertyValue::Current, 5.0);
        let mut app = click_app_in(w, Install(install));
        app.init_resource::<Route>().insert_resource(ShownArea(Some(area)));
        crate::scripting::refresh_script_host_now(app.world_mut());
        membership::join_new_game(rules::rules_mut(app.world_mut()));
        let member = rules::with_game(app.world_mut(), |f| {
            let loc = Location {
                area,
                position: from,
                facing: 0.0,
                orientation: None,
            };
            paragon_core::world::objects::create::create_object(&mut f.game, 32, "gen00fl_alistair", loc, "", true, 0)
        })
        .unwrap();
        assert_ne!(member, paragon_core::scripting::value::OBJECT_INVALID);
        let w = rules::rules_mut(app.world_mut());
        w.store_property(member, HEALTH, PropertyValue::Current, 5.0);
        membership::set_follower_state(w, member, 1);
        assert_eq!(selection::controlled(w.party_state()), hero);
        assert!(crate::movement::follow::live_controller(w, member).is_none());

        assert_eq!(
            dispatch_ground_move(&mut app, hero, member, at.glam(), false),
            [false, true]
        );
        assert_eq!(
            selection::get_controlled_creature_area(rules::rules(app.world())),
            Some(area)
        );
    }

    /// MoveToPoint calls MoveGroupTo synchronously (0x0076412C), using the selection at
    /// release (0x00638A48) even if the next message changes it.
    #[test]
    fn a_later_party_slot_cannot_redirect_a_ground_release() {
        assert_eq!(ground_move_recipients(true), [true, false]);
    }

    /// MoveCharacterToLocation reads the controlled creature at 0x0070CA1F and checks
    /// that creature's IsDead at 0x0070CA4A, before MoveTo at 0x0070CA70.
    #[test]
    fn f2_then_ground_release_does_not_test_the_previous_members_health() {
        assert_eq!(ground_move_recipients(false), [false, true]);
    }

    #[test]
    fn primary_and_secondary_clicks_use_only_the_picked_creatures_dialogue() {
        use paragon_core::game::commands::START_CONVERSATION;
        use paragon_core::world::{properties::PropertyValue, state::object::ObjectType};

        for message in [
            KeyMessage::PerformPrimaryActionUnderCursor,
            KeyMessage::PerformSecondaryActionUnderCursor,
        ] {
            let (mut app, hero, _) = click_app();
            let world = rules::rules_mut(app.world_mut());
            let area = world.place(hero).unwrap().area;
            let [silent, talker] = ["silent", "talker"].map(|tag| {
                let id = world.add(ObjectType::Creature, tag, tag, area, paragon_core::math::Vec3::ZERO);
                world.store_property(id, paragon_core::game::combat::HEALTH, PropertyValue::Current, 5.0);
                id
            });
            world.get_mut(talker).unwrap().dialog.conversation = "greeting".into();

            for (target, expected) in [(silent, None), (talker, Some(talker))] {
                app.insert_resource(UnderCursor::Object(target));
                app.world_mut().write_message(message);
                app.update();
                let orders = rules::rules(app.world()).orders(hero).unwrap();
                let talk = orders
                    .commands
                    .iter()
                    .chain(&orders.current)
                    .find(|c| c.kind == START_CONVERSATION);
                assert_eq!(talk.map(|c| c.objects[0]), expected);
            }
        }
    }

    /// A click on a portrait is the mode's, on the portrait's creature (`UpdateCursor` 0x0070F270 makes the targeted
    /// player the cursor's object; the cursor's group `CursorOverPortrait` lets the messages through): the press is on
    /// the interface, and still a right click orders the controlled creature to talk to the member (`Orders::Talk`
    /// 0x007F64C0: the START_CONVERSATION command, the member the target) and a left click selects the member
    /// (0x0070C0B0). A press the interface took with no portrait under the cursor stays the interface's.
    #[test]
    fn a_click_on_a_portrait_is_the_modes_on_its_creature() {
        use crate::ui::hud::PointerOverGui;
        use paragon_core::game::commands::START_CONVERSATION;
        use paragon_core::game::party::selection;

        let (mut app, hero, member) = click_app();
        // Both buttons' presses were the interface's: the pointer is on a portrait's movie.
        app.insert_resource(GuiTaken(true, [true, true, false]));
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

    /// `GameModeExplore::HandleMessage(CancelAbilityTargetingMessage)` (0x00711AC0) is registered only on explore and
    /// combat modes (`GameModeGUI` handles `PerformAbilityMessage` by closing the screen back to explore/combat and has
    /// no cancel handler).
    #[test]
    fn cancel_ability_targeting_runs_only_in_explore_or_combat() {
        use paragon_core::gui::GameMode;

        let (mut app, _, _) = click_app();
        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Gui);
        app.world_mut().write_message(KeyMessage::CancelAbilityTargeting);
        app.world_mut().run_schedule(PreUpdate);
        assert!(
            app.world_mut()
                .resource_mut::<InputState>()
                .aim
                .take_ended_cursor()
                .is_none(),
            "GUI mode must not handle CancelAbilityTargetingMessage"
        );

        app.world_mut()
            .resource_mut::<GameModeController>()
            .set_mode_for_test(GameMode::Explore);
        app.world_mut().write_message(KeyMessage::CancelAbilityTargeting);
        app.world_mut().run_schedule(PreUpdate);
        assert_eq!(
            app.world_mut().resource_mut::<InputState>().aim.take_ended_cursor(),
            Some(paragon_core::input::cursor::STANDARD),
            "Explore mode cancels targeting and resets the cursor to standard"
        );
    }
}
