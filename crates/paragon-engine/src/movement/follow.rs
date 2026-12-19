//! The party following its controlled creature (#34; issue #22 before it), the host's side of the
//! engine's rule. paragon-core's follow.rs is the rule, as lib-agent-2 read the exe: every 0.5 s
//! each member and non-party follower is given (or has retargeted) a MoveToLocation, run, to its
//! slot of the walking formation, or a jump when the controlled creature no longer perceives it;
//! `carry_out` (scripting/commands.rs) carries those out as any command. Here, each frame:
//!
//! - the controller's last movement direction turns the formation, and its destination sets the start distance;
//! - the follow's clock is moved on (`party_follow`), its slots' free ground the tables' NearestFree over the
//!   area's scene (`Data::nearest_free`);
//! - at a conversation's end, the members out of reach are put on their slots;
//! - the controlled creature (the selection's first) carries `Controlled`, which the camera follows
//!   and the clicks and keys order (the exe's observer 0x00637220 focuses the camera on it: eased
//!   over max(0.3, 0.6 (1 - d / 15)) s within 15 m, cut beyond; camera.rs).
//!
//! This replaced paragon-agent's stand-in, which walked followers directly to 2 m of the leader.
//! A move that runs (the follow's always; a click's as the party's run/walk toggle says) runs at
//! the appearance's Game_RunSpeed with its runf cycle (walk.rs, scripting/performer.rs's `runs`).

use crate::camera::CameraTarget;
use crate::input::KeyMessage;
use crate::scripting::ObjectDrawings;
use crate::scripting::rules;
use crate::vector::ToGlam;
use crate::world::level::hero::Walker;
use bevy::prelude::*;
use paragon_core::game::party::{PartyData, follow::Motion as FollowMotion};
use paragon_core::world::World as ScriptWorld;
use paragon_core::world::state::object_table::Objects;

pub(crate) fn register(app: &mut App) {
    // The follow is the controlled creature's update's (paragon_core::game::party::follow::party_follow): run at
    // its turn in the world pass (`CreatureStatue`, the host's part of its statue block), before the commands it
    // gives are carried out. What a conversation's end asks of the party is the dialogue mode's leave's
    // (`GameModeDialog::Leave` 0x006910D0, at 0x006911B2), inside the frame's switch (0x00641F9A): right after it,
    // before the client pass (0x00641FC0). Input dispatch has already applied the party keys and clicks in order.
    app.add_systems(Update, mark_controlled.in_set(crate::frame::InputDispatchSet))
        .add_systems(
            crate::scripting::world_pass::FrameSwitched,
            party_after_talk.before(crate::conversation::dialogue::DialogueEntry),
        )
        .add_systems(crate::scripting::world_pass::CreatureStatue, follow_party);
}

/// The party's keys, as keymap.gda binds them by default (DAOLib dev/GUI.md, the table of bindings; #34):
///
/// - F1 to F4, `SelectPartyMember1..4`: `SelectPartyMemberIndexMessage` (0x00639FB0) selects the party bar's slot
///   (CCParty+0xC8, the bar 0x00635B60 builds; `party_bar`) as a click does (`Party::Select` 0x00639E50: control passes
///   to it, ON_SELECT), Shift (the "Inclusive" bindings, the message's add byte, inferred) adding it to the selection
///   instead;
/// - `=` (Button_Equals) or Control+A, `ToggleFullPartySelect` (0x00636E40): select all, or back to the first selected;
/// - `SelectNextCharacterMessage` and `SelectPreviousCharacterMessage` (`CCParty`'s handlers 0x00636E20 and 0x00636E30,
///   which write 1 or -1 over the message and jump to `CCParty::CycleSelection` 0x00636CD0): the next or previous
///   character along the bar made the selection;
/// - H, `ToggleHoldParty` (0x0062F1F0): the party's HoldPositions;
/// - the keypad's `/` (Divide), `ToggleRunWalk` (0x0062EC60): the party's run/walk toggle.
///
/// The keys' messages (input.rs: `SelectPartyMember1Inclusive`, Shift+F1, sends `SelectPartyMemberIndexMessage 0 1`),
/// let through by the modes that take them (Input::RegisterInputMessages 0x006DC900).
pub(crate) fn queue_party_message(message: KeyMessage, commands: &mut Commands) -> bool {
    use paragon_core::game::party::{options, selection};
    match message {
        KeyMessage::SelectPartyMember { index, inclusive } => commands.queue(move |world: &mut World| {
            let mut f = paragon_core::scripting::delivery::functions(ScriptWorld::from_ecs_mut(world));
            selection::handle_message_select_party_member_index_message(&mut f.game, u16::from(index), inclusive);
        }),
        KeyMessage::ToggleFullPartySelect => commands.queue(|world: &mut World| {
            selection::select_all(ScriptWorld::from_ecs_mut(world));
        }),
        KeyMessage::SelectAdjacentCharacter(next) => commands.queue(move |world: &mut World| {
            let direction = if next {
                selection::CYCLE_NEXT
            } else {
                selection::CYCLE_PREVIOUS
            };
            selection::select_next(ScriptWorld::from_ecs_mut(world), direction);
        }),
        KeyMessage::ToggleHoldParty => commands.queue(|world: &mut World| {
            options::handle_message_toggle_hold_party_message(&mut world.resource_mut::<PartyData>());
        }),
        KeyMessage::ToggleRunWalk => commands.queue(|world: &mut World| {
            options::handle_message_toggle_run_walk_message(&mut world.resource_mut::<PartyData>());
        }),
        _ => return false,
    }
    true
}

/// The creature the player controls: what the camera follows and the player's orders move. The script world's
/// controlled creature where it is drawn as a walker; none stands in for it while it is not (`RetargetCamera` 0x0070BDF0
/// targets the controlled object by its id).
#[derive(Component)]
pub struct Controlled;

pub(crate) fn mark_controlled(
    mut commands: Commands,
    party: Res<PartyData>,
    rules_replaced: Option<Res<rules::RulesReplaced>>,
    mut targets: MessageWriter<CameraTarget>,
    mut sets: MessageReader<paragon_core::game::party::selection::SelectionSet>,
    objects: ObjectDrawings,
    mut walkers: Query<&mut Walker>,
    marked: Query<(Entity, &Transform), With<Controlled>>,
    mut pending_switch: Local<Option<(u32, Vec3)>>,
) {
    if rules_replaced.is_some_and(|r| r.is_changed()) {
        *pending_switch = None;
    }
    // Each `SetSelection` whose first creature left (0x00636A61) resets its steering (`PlayerSteering::Reset`
    // 0x00763830), in the calls' order.
    for set in sets.read().filter(|s| s.from != s.to) {
        if let Some(mut walker) = objects.entity(set.from).and_then(|e| walkers.get_mut(e).ok()) {
            walker.reset_steering();
        }
    }
    let controlled = paragon_core::game::party::selection::controlled(&party);
    if controlled == paragon_core::scripting::value::OBJECT_INVALID {
        *pending_switch = None;
        for (e, _) in &marked {
            commands.entity(e).remove::<Controlled>();
        }
        return;
    }
    let entity = objects.entity(controlled).filter(|&e| walkers.contains(e));
    let mut was = pending_switch
        .take()
        .filter(|(id, _)| *id == controlled)
        .map(|(_, from)| from);
    let mut already_marked = false;
    for (e, at) in &marked {
        if Some(e) == entity {
            already_marked = true;
        } else {
            commands.entity(e).remove::<Controlled>();
            was = Some(at.translation);
        }
    }
    let Some(entity) = entity else {
        // Drop the old driver's marker immediately. Keep only its position for SetTarget's
        // camera transition (0x007EE840) when the selected walker is drawn.
        *pending_switch = was.map(|from| (controlled, from));
        return;
    };
    if !already_marked {
        commands.entity(entity).insert(Controlled);
        // A switch of control, the camera moves to it from where it was; none before it, an area entered or a game
        // made, the view is reset behind it.
        targets.write(match was {
            Some(from) => CameraTarget::Switched { from },
            None => CameraTarget::Entered,
        });
    }
}

/// Place the party as the conversation's mode leaves (`GameModeDialog::Leave` 0x006910D0 -> `CatchUpMembers`
/// 0x00632740), including back-to-back `Dialog -> Dialog` transitions where `Dialogue::is_playing` stays true.
fn party_after_talk(
    object_table: Option<Res<Objects>>,
    switches: Option<MessageReader<StateTransitionEvent<paragon_core::gui::GameMode>>>,
    level: Option<Res<crate::movement::ground::Ground>>,
    mut commands: Commands,
) {
    let (Some(_), Some(mut switches)) = (object_table, switches) else {
        return;
    };
    let left_dialog = switches
        .read()
        .filter(|s| s.exited == Some(paragon_core::gui::GameMode::Dialog))
        .count()
        > 0;
    if left_dialog {
        let level = level.as_deref().cloned();
        commands.queue(move |world: &mut World| {
            // IsStillPerceived (0x006A8D60) checks room visibility and `CCArea::LineOfSight` (0x0067C3F0) between
            // eyes, honouring placeables' `BlocksSight` flag.
            let view = |w: &ScriptWorld, a, b| level.as_ref().is_none_or(|g| g.views(w, a, b));
            let ray = |w: &ScriptWorld, a, b| {
                let (Some(g), Some(a), Some(b)) = (level.as_ref(), w.place(a), w.place(b)) else {
                    return true;
                };
                let eye = |p: [f32; 3]| [p[0], p[1], p[2] + paragon_core::game::combat::perception::EYE_HEIGHT];
                g.line_of_sight(eye(a.position.to_array()), eye(b.position.to_array()))
            };
            ScriptWorld::from_ecs_mut(world).with_installed_tables(|f| {
                paragon_core::game::party::follow::party_after_conversation(f, &view, &ray);
            });
        });
    }
}

/// The controller as the rules see it between a command's end and its delivery to the drawing.
pub(crate) fn live_controller(
    world: &ScriptWorld,
    id: u32,
) -> Option<(&Walker, paragon_core::ai::movement::Motion, bool)> {
    let drawing = crate::scripting::objects::drawing_in(world.ecs(), id)?;
    let walker = world.ecs().get::<Walker>(drawing)?;
    let (state, drop_walk) = super::command_end::projected_motion(world.command_ends(id), walker);
    Some((walker, state, drop_walk))
}

/// A command step can replace the route between the party update and the next input.
pub(crate) fn live_motion(world: &ScriptWorld, id: u32) -> Option<FollowMotion> {
    let (walker, state, drop_walk) = live_controller(world, id)?;
    let mut motion = FollowMotion::of(walker, world.place(id)?.position)?;
    if state == paragon_core::ai::movement::Motion::Idle {
        motion.destination = None;
    }
    // DropWalk clears the goal. TurnEnd keeps it. Both retain the last heading.
    if drop_walk {
        motion.path_goal = paragon_core::math::Vec3::ZERO;
    }
    Some(motion)
}

type FollowCamera =
    QueryState<(&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>;

/// IsObjectOnScreen projects the object's place (+0x120, 0x007C4D39) against the last drawn camera.
/// The drawing can still be at the previous position or not exist yet.
fn on_screen(cameras: &mut FollowCamera, world: &ScriptWorld, at: paragon_core::math::Vec3) -> bool {
    let Some((camera, eye)) = cameras.iter(world.ecs()).find(|(c, _)| c.is_active) else {
        return false;
    };
    camera.logical_viewport_size().is_some_and(|size| {
        crate::camera::projection::is_object_on_screen(camera, eye, size, crate::coords::to_bevy(at.glam()), [0.0; 2])
    })
}

/// The controlled creature's turn. Only a follow plan that needs a catch-up speed queries the camera.
fn follow_party(world: &mut World, cameras: &mut FollowCamera) {
    let Some(seconds) = world.get_resource::<Time>().map(Time::delta_secs) else {
        return;
    };
    rules::with_game(world, |f| {
        paragon_core::game::party::follow::party_follow(&mut f.game, seconds, &mut |world, at| {
            on_screen(cameras, world, at)
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::objects::spawn_drawing;
    use crate::vector::ToCore;
    use crate::world::level::hero::Player;
    use paragon_core::math::Vec3 as CoreVec3;

    /// MoveToPoint (0x007640AF) compares the click with the path at input time. A command step
    /// can replace that path after the previous frame's party update.
    #[test]
    fn a_click_reads_the_current_route_after_a_retarget_or_cancel() {
        use crate::scripting::install_data::InstallData;
        use paragon_core::game::commands::MOVE_TO_LOCATION;
        use paragon_core::game::party::follow::group_move;
        let index = paragon_assets::Index::build(&std::env::temp_dir().join("ecs-proof"), None, None).unwrap();
        let tables = InstallData::new(&index, None);
        let mut app = App::new();
        ScriptWorld::install(app.world_mut());
        app.init_resource::<Time>().add_systems(Update, follow_party);
        let w = rules::rules_mut(app.world_mut());
        let id = w.hero();
        let a = CoreVec3::X * 10.0;
        let b = CoreVec3::Y * 10.0;
        let mut walker = Walker::default();
        walker.set_moving(true);
        walker.path = vec![CoreVec3::ZERO, a];
        let drawing = spawn_drawing(app.world_mut(), id, (walker, Transform::default()));
        app.update();
        let click = |w: &mut ScriptWorld, point, us| {
            w.slice_mut().set_clock(move || us);
            let mut game = paragon_core::game::Game::bare(w);
            game.tables = &tables;
            group_move(&mut game, point, true);
        };
        let w = rules::rules_mut(app.world_mut());
        click(w, b, 0);
        assert_eq!(w.start_next(id, &tables).unwrap().location().unwrap().position, b);
        w.ecs_mut().get_mut::<Walker>(drawing).unwrap().path[1] = b;
        click(w, a, 10_000);
        let current = w.orders(id).unwrap().current.as_ref().unwrap();
        assert_eq!(current.location().unwrap().position, a);
        w.ecs_mut().get_mut::<Walker>(drawing).unwrap().path[1] = a;
        w.clear_all_commands(&tables, id);
        assert!(w.command_ends(id).iter().any(|end| end.drop_walk));
        click(w, a, 1_009_000);
        assert!(w.orders(id).unwrap().commands.is_empty());
        click(w, a, 1_010_000);
        assert_eq!(
            w.orders(id).unwrap().commands.back().map(|c| c.kind),
            Some(MOVE_TO_LOCATION)
        );
    }

    #[test]
    fn follow_projects_the_live_position_even_before_the_drawing_catches_up() {
        let mut app = App::new();
        let rules = ScriptWorld::install(app.world_mut());
        let id = rules.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "follower",
            "",
            rules.module(),
            CoreVec3::Y * 12.0,
        );
        let mut camera = Camera::default();
        camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
            physical_size: UVec2::new(800, 600),
            scale_factor: 1.0,
        });
        camera.computed.clip_from_view =
            bevy::camera::CameraProjection::get_clip_from_view(&PerspectiveProjection::default());
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            camera,
            GlobalTransform::IDENTITY,
        ));
        let mut cameras = FollowCamera::new(app.world_mut());
        let visible = |app: &App, cameras: &mut FollowCamera| {
            let world = rules::rules(app.world());
            on_screen(cameras, world, world.place(id).unwrap().position)
        };
        assert!(visible(&app, &mut cameras), "visible before the drawing spawns");
        spawn_drawing(
            app.world_mut(),
            id,
            (Walker::default(), Transform::from_xyz(0.0, 0.0, -5.0)),
        );
        rules::rules_mut(app.world_mut()).place_mut(id).unwrap().position = CoreVec3::Y * -12.0;
        assert!(
            !visible(&app, &mut cameras),
            "behind the camera despite a stale drawing in front"
        );
    }

    /// A stale drawing can still have a path when its replacement is already idle.
    #[test]
    fn party_follow_ignores_a_replaced_walker() {
        let mut app = App::new();
        let hero = ScriptWorld::install(app.world_mut()).hero();
        let walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                motion: paragon_core::ai::movement::Motion::Moving,
                move_dir: Vec2::X.core(),
                ..Default::default()
            },
            ..Default::default()
        };
        spawn_drawing(app.world_mut(), hero, (walker, Transform::from_xyz(0.0, 0.0, -5.0)));
        assert!(
            live_motion(rules::rules(app.world()), hero)
                .unwrap()
                .destination
                .is_some()
        );
        spawn_drawing(app.world_mut(), hero, (Walker::default(), Transform::default()));
        assert!(live_motion(rules::rules(app.world()), hero).is_none());
    }

    /// The hero drawn twice after a transition: the area left's stale drawing, marked and unseen,
    /// and the one walked in the area entered (`Player`): the mark moves to the walked one.
    #[test]
    fn the_mark_goes_to_the_drawing_seen() {
        let mut app = App::new();
        ScriptWorld::install(app.world_mut());
        app.add_message::<CameraTarget>().add_systems(Update, mark_controlled);
        let hero = app.world().resource::<paragon_core::world::ActiveHero>().0;
        let stale = spawn_drawing(
            app.world_mut(),
            hero,
            (
                Walker::default(),
                Controlled,
                InheritedVisibility::HIDDEN,
                Transform::default(),
            ),
        );
        let fresh = spawn_drawing(
            app.world_mut(),
            hero,
            (
                Walker::default(),
                Player,
                InheritedVisibility::VISIBLE,
                Transform::default(),
            ),
        );
        app.update();
        assert!(app.world().get::<Controlled>(fresh).is_some());
        assert!(app.world().get::<Controlled>(stale).is_none());
    }

    /// `GameModeExplore::RetargetCamera` (0x0070BDF0) targets the controlled object by its id: a follower made the
    /// controlled one before its figure is drawn leaves the camera on no other creature, not on the hero walked from
    /// clicks (`Player`), whose drawing stands in no longer.
    #[test]
    fn a_controlled_creature_not_yet_drawn_is_not_stood_in_for_by_the_hero() {
        let mut app = App::new();
        ScriptWorld::install(app.world_mut());
        app.add_message::<CameraTarget>().add_systems(Update, mark_controlled);
        let hero = app.world().resource::<paragon_core::world::ActiveHero>().0;
        let hero_drawn = spawn_drawing(
            app.world_mut(),
            hero,
            (
                Walker::default(),
                Player,
                InheritedVisibility::VISIBLE,
                Transform::default(),
            ),
        );
        app.update();
        assert!(app.world().get::<Controlled>(hero_drawn).is_some());
        let follower = {
            let w = crate::scripting::rules::rules_mut(app.world_mut());
            let area = w.module();
            let follower = w.add(
                paragon_core::world::state::object::ObjectType::Creature,
                "follower",
                "follower",
                area,
                CoreVec3::ZERO,
            );
            paragon_core::game::party::membership::set_follower_state(w, follower, 1);
            paragon_core::game::party::selection::set_selection_list(w, &[follower], true);
            follower
        };
        app.update();
        assert!(app.world().get::<Controlled>(hero_drawn).is_none());
        app.update();
        let drawn = spawn_drawing(
            app.world_mut(),
            follower,
            (Walker::default(), InheritedVisibility::VISIBLE, Transform::default()),
        );
        app.update();
        assert!(app.world().get::<Controlled>(drawn).is_some());
        let target = app.world_mut().resource_mut::<Messages<CameraTarget>>().drain().last();
        assert!(matches!(target, Some(CameraTarget::Switched { from }) if from == Vec3::ZERO));
    }

    /// Replacing the rules world (save load or module reset) must clear `mark_controlled`'s `pending_switch` so a
    /// stale `(object_id, old_position)` cannot trigger a camera switch from an old area when the new world draws a
    /// creature with the same id.
    #[test]
    fn rules_replaced_clears_pending_switch_before_next_controlled_drawing() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), ScriptWorld::default());
        app.add_message::<CameraTarget>().add_systems(Update, mark_controlled);

        let hero = app.world().resource::<paragon_core::world::ActiveHero>().0;
        let hero_drawn = spawn_drawing(
            app.world_mut(),
            hero,
            (
                Walker::default(),
                Player,
                InheritedVisibility::VISIBLE,
                Transform::from_xyz(10.0, 20.0, 0.0),
            ),
        );
        app.update();
        assert!(app.world().get::<Controlled>(hero_drawn).is_some());

        let follower = {
            let w = rules::rules_mut(app.world_mut());
            let area = w.module();
            let follower = w.add(
                paragon_core::world::state::object::ObjectType::Creature,
                "follower",
                "follower",
                area,
                CoreVec3::ZERO,
            );
            paragon_core::game::party::membership::set_follower_state(w, follower, 1);
            paragon_core::game::party::selection::set_selection_list(w, &[follower], true);
            follower
        };
        // Selecting an undrawn follower parks `(follower, (10, 20, 0))` in `pending_switch`.
        app.update();
        assert!(app.world().get::<Controlled>(hero_drawn).is_none());

        // Replace the rules world (simulating a save load) where a controlled creature reuses the same object id.
        app.world_mut().entity_mut(hero_drawn).despawn();
        let mut fresh = ScriptWorld::default();
        let area = fresh.module();
        let reloaded = fresh.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "follower",
            "follower",
            area,
            CoreVec3::ZERO,
        );
        assert_eq!(reloaded, follower);
        paragon_core::game::party::membership::set_follower_state(&mut fresh, reloaded, 1);
        paragon_core::game::party::selection::set_selection_list(&mut fresh, &[reloaded], true);
        rules::rules_into(app.world_mut(), fresh);
        app.world_mut().resource_mut::<Messages<CameraTarget>>().clear();

        let drawn = spawn_drawing(
            app.world_mut(),
            reloaded,
            (Walker::default(), InheritedVisibility::VISIBLE, Transform::default()),
        );
        app.update();
        assert!(app.world().get::<Controlled>(drawn).is_some());
        let target = app.world_mut().resource_mut::<Messages<CameraTarget>>().drain().last();
        assert!(
            matches!(target, Some(CameraTarget::Entered)),
            "expected CameraTarget::Entered after RulesReplaced, got {target:?}"
        );
    }

    /// WouldBeLocation (0x0076084C) uses the last movement direction even as the path bends or the leader
    /// turns in place. A follower still catching up must stay behind the last leg of the walk.
    #[test]
    fn the_walking_slot_stays_behind_the_last_step() {
        use paragon_core::ai::movement::Motion as State;
        use paragon_core::game::party::{follow::get_follower_would_be_location, membership};
        use paragon_core::world::state::object::ObjectType;

        let mut world = ScriptWorld::default();
        let hero = world.hero();
        let area = world.add(ObjectType::Area, "area", "", world.module(), CoreVec3::ZERO);
        world.put_in_area(hero, area);
        let follower = world.add(
            ObjectType::Creature,
            "follower",
            "",
            area,
            CoreVec3::new(0.0, -10.0, 0.0),
        );
        membership::set_follower_state(&mut world, follower, membership::ACTIVE);
        let mut walker = Walker::default();
        walker.set_state(State::Moving);
        walker.move_dir = Vec2::Y.core();
        walker.path = vec![CoreVec3::ZERO, CoreVec3::X];
        walker.next = 1;

        let mut slot = |walker: &Walker, facing: CoreVec3| {
            world.place_mut(hero).unwrap().orientation = facing;
            let motion = FollowMotion::of(walker, CoreVec3::ZERO);
            world.remove_part::<FollowMotion>(hero);
            if let Some(motion) = motion {
                world.insert_part(hero, motion);
            }
            world.with_installed_tables(|game| get_follower_would_be_location(game, follower, hero).unwrap())
        };
        let start = slot(&Walker::default(), -CoreVec3::Y);
        assert!(start.distance(CoreVec3::new(1.5, 1.0, 0.0)) < 0.0001);
        let corner = slot(&walker, CoreVec3::Y);
        walker.stop_movement(true);
        walker.set_state(State::Idle);
        let stopped = slot(&walker, -CoreVec3::Y);
        for spot in [corner, stopped] {
            assert!(
                spot.distance(CoreVec3::new(-1.5, -1.0, 0.0)) < 0.0001,
                "after walking north, turning east at {corner:?}, stopped at {stopped:?}"
            );
        }
    }

    /// The follow measures a driven leader from its own place and counts it as moving (0x00760A06: +0xB24 set skips the
    /// path's end), a walking one from its path's end; a standing one retains only its direction.
    #[test]
    fn the_follow_reads_the_leaders_own_movement() {
        use paragon_core::ai::movement::Motion as State;
        let at = Vec3::new(1.0, 2.0, 0.0);
        let mut walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                motion: State::Moving,
                driven: true,
                move_dir: Vec2::X.core(),
                path: vec![at.core(), Vec3::new(9.0, 2.0, 0.0).core()],
                next: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        let m = FollowMotion::of(&walker, at.core()).unwrap();
        assert_eq!((m.destination, m.direction), (Some(at.core()), Vec2::X.core()));
        walker.driven = false;
        let m = FollowMotion::of(&walker, at.core()).unwrap();
        assert_eq!(
            (m.destination, m.direction),
            (Some(Vec3::new(9.0, 2.0, 0.0).core()), Vec2::X.core())
        );
        // Stopping past its last waypoint with the path still held, it is measured from the path's end yet.
        walker.next = 2;
        walker.motion = State::Stopping;
        let m = FollowMotion::of(&walker, at.core()).unwrap();
        assert_eq!(
            (m.destination, m.direction),
            (Some(Vec3::new(9.0, 2.0, 0.0).core()), Vec2::X.core())
        );
        // Stopping with its path done is still moving to the follow (state 3), standing (0 or 4) is not.
        walker.path.clear();
        walker.motion = State::Stopping;
        let m = FollowMotion::of(&walker, at.core()).unwrap();
        assert_eq!((m.destination, m.direction), (Some(at.core()), Vec2::X.core()));
        for state in [State::Idle, State::Turning] {
            walker.motion = state;
            let m = FollowMotion::of(&walker, at.core()).unwrap();
            assert_eq!((m.destination, m.direction), (None, Vec2::X.core()));
        }
    }

    /// CCParty::SetSelection (0x006368F0) calls PlayerSteering::Reset (0x00763830) on each
    /// departure. Selecting the same creature again cannot cancel the stop.
    #[test]
    fn ecs_proof_reselecting_same_frame_still_stops_the_old_drive() {
        use paragon_core::ai::movement::Motion;
        use paragon_core::game::party::selection::set_selection;
        use paragon_core::world::state::object::ObjectType;

        let mut app = App::new();
        app.add_message::<CameraTarget>().add_systems(Update, mark_controlled);
        let w = ScriptWorld::install(app.world_mut());
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "other", "", w.module(), CoreVec3::ZERO);
        set_selection(w, hero, false);
        let mut walker = Walker::default();
        walker.controller.motion = Motion::Moving;
        walker.controller.driven = true;
        let drawing = spawn_drawing(
            app.world_mut(),
            hero,
            (walker, Controlled, InheritedVisibility::VISIBLE, Transform::default()),
        );
        let w = ScriptWorld::from_ecs_mut(app.world_mut());
        assert!(set_selection(w, other, false));
        assert!(set_selection(w, hero, false));
        app.update();
        assert_eq!(app.world().get::<Walker>(drawing).unwrap().motion, Motion::Stopping);
    }

    /// The selection's first leaving it resets that creature's steering (`CCParty::SetSelection` 0x00636A61,
    /// 0x00763830): the keys' drive stops.
    #[test]
    fn control_leaving_a_creature_stops_its_drive() {
        use paragon_core::ai::movement::Motion;
        use paragon_core::game::party::selection::set_selection;
        use paragon_core::world::state::object::ObjectType;
        let mut app = App::new();
        let w = ScriptWorld::install(app.world_mut());
        let hero = w.hero();
        let other = w.add(ObjectType::Creature, "other", "", w.module(), CoreVec3::ZERO);
        set_selection(w, hero, false);
        app.add_message::<CameraTarget>().add_systems(Update, mark_controlled);
        let driven = spawn_drawing(
            app.world_mut(),
            hero,
            (
                Walker {
                    controller: paragon_core::ai::movement::movement_controller::MovementController {
                        motion: Motion::Moving,
                        speed: 4.0,
                        path: vec![CoreVec3::ZERO, CoreVec3::X],
                        next: 1,
                        driven: true,
                        ..Default::default()
                    },
                    ..Default::default()
                },
                Controlled,
                InheritedVisibility::VISIBLE,
                Transform::default(),
            ),
        );
        assert!(set_selection(ScriptWorld::from_ecs_mut(app.world_mut()), other, false));
        app.update();
        let left = app.world().get::<Walker>(driven).unwrap();
        assert_eq!(left.motion, Motion::Stopping);
        assert!(left.path.is_empty());
    }

    /// Minimal GFF4 `.phy` with a single Placeables box centered at the origin with `half_extents`.
    fn single_placeable_box_phy(half_extents: [f32; 3]) -> Vec<u8> {
        const GFF_LIST: u32 = 0x8000;
        const GFF_STRUCT: u32 = 0x4000;
        const GFF_U8: u32 = 0;
        const GFF_U32: u32 = 4;
        const GFF_VECTOR3: u32 = 10;
        type Field = (u32, u32, u32);
        let templates: [(&[u8; 4], u32, &[Field]); 4] = [
            (b"ROOT", 4, &[(6999, 1 | ((GFF_LIST | GFF_STRUCT) << 16), 0)]),
            (b"cobj", 4, &[(6999, 2 | ((GFF_LIST | GFF_STRUCT) << 16), 0)]),
            (
                b"shap",
                32,
                &[
                    (6058, GFF_U32, 0),
                    (6061, GFF_VECTOR3, 4),
                    (6067, GFF_U8, 16),
                    (6998, 3 | (GFF_STRUCT << 16), 20),
                ],
            ),
            (b"boxs", 12, &[(6071, GFF_VECTOR3, 0)]),
        ];
        let mut data = Vec::new();
        for v in [4u32, 1, 12, 1, 2] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        for v in [0.0f32; 3] {
            data.extend_from_slice(&v.to_le_bytes());
        }
        data.extend_from_slice(&[1, 0, 0, 0]);
        for half in half_extents {
            data.extend_from_slice(&half.to_le_bytes());
        }
        let mut out = b"GFF V4.0PC  PHY V0.1".to_vec();
        out.extend_from_slice(&(templates.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        let mut fields_at = 28 + 16 * templates.len();
        let mut fields = Vec::new();
        for (label, size, list) in templates {
            out.extend_from_slice(label);
            out.extend_from_slice(&(list.len() as u32).to_le_bytes());
            out.extend_from_slice(&(fields_at as u32).to_le_bytes());
            out.extend_from_slice(&size.to_le_bytes());
            for (id, kind, offset) in list {
                for v in [id, kind, offset] {
                    fields.extend_from_slice(&v.to_le_bytes());
                }
            }
            fields_at += 12 * list.len();
        }
        out.extend_from_slice(&fields);
        let data_at = out.len() as u32;
        out[24..28].copy_from_slice(&data_at.to_le_bytes());
        out.extend_from_slice(&data);
        out
    }

    /// Back-to-back `Dialog -> Dialog` transitions still leave `GameModeDialog` (0x006910D0 -> `CatchUpMembers`
    /// 0x00632740), so `party_after_talk` must catch up out-of-range followers on `exited == Some(Dialog)`.
    #[test]
    fn party_after_talk_runs_on_back_to_back_dialog_reentry() {
        use crate::scripting::world_pass::FrameSwitched;
        use paragon_core::game::party::{membership, selection};
        use paragon_core::gui::GameMode;
        use paragon_core::world::state::object::ObjectType;

        let mut app = App::new();
        ScriptWorld::install(app.world_mut());
        app.add_plugins(crate::modes::ModesPlugin)
            .init_schedule(FrameSwitched)
            .add_systems(FrameSwitched, party_after_talk);

        let follower = {
            let w = ScriptWorld::from_ecs_mut(app.world_mut());
            let hero = w.hero();
            let area = w.add(ObjectType::Area, "area", "", w.module(), CoreVec3::ZERO);
            w.put_in_area(hero, area);
            w.place_mut(hero).unwrap().position = CoreVec3::ZERO;
            paragon_core::world::objects::script_commands::set_health(
                &mut paragon_core::scripting::delivery::functions(w).game,
                hero,
                10,
            );
            // The installed world's hero joined the empty party, which selected it (`CCParty::Add` 0x006376A3).
            assert_eq!(selection::selection(w), [hero]);
            let follower = w.add(
                ObjectType::Creature,
                "follower",
                "",
                area,
                CoreVec3::new(100.0, 0.0, 0.0),
            );
            paragon_core::world::objects::script_commands::set_health(
                &mut paragon_core::scripting::delivery::functions(w).game,
                follower,
                10,
            );
            membership::set_follower_state(w, follower, membership::ACTIVE);
            w.creature_mut(follower).unwrap().perception.set_range(30.0);
            follower
        };

        // Entering Dialog from Explore does not exit Dialog: follower stays where it is.
        crate::modes::enter_for_test(app.world_mut(), GameMode::Dialog);
        app.world_mut().run_schedule(FrameSwitched);
        assert_eq!(
            ScriptWorld::from_ecs(app.world()).place(follower).unwrap().position,
            CoreVec3::new(100.0, 0.0, 0.0)
        );

        // Back-to-back Dialog -> Dialog exits the first Dialog and must catch up the follower.
        crate::modes::enter_for_test(app.world_mut(), GameMode::Dialog);
        app.world_mut().run_schedule(FrameSwitched);
        let after = ScriptWorld::from_ecs(app.world()).place(follower).unwrap().position;
        assert!(
            after.distance(CoreVec3::ZERO) < 5.0,
            "expected follower caught up near hero on Dialog -> Dialog, got {after:?}"
        );
    }

    /// Conversation catch-up uses `CCArea::LineOfSight` (0x0067C3F0) with `BlocksSight` filtering: a placeable with
    /// `blocks_sight: false` between leader and follower must not trigger catch-up, while `blocks_sight: true` must.
    #[test]
    fn party_after_talk_honours_placeable_blocks_sight_flag() {
        use crate::scripting::world_pass::FrameSwitched;
        use paragon_core::game::party::{membership, selection};
        use paragon_core::gui::GameMode;
        use paragon_core::world::state::object::ObjectType;

        let phy = single_placeable_box_phy([0.5, 2.0, 2.0]);
        for blocks_sight in [false, true] {
            let mut app = App::new();
            ScriptWorld::install(app.world_mut());
            let ground = crate::movement::ground::Ground::empty_chunked();
            ground
                .add_placeable(
                    77,
                    &phy,
                    &[],
                    [5.0, 0.0, paragon_core::game::combat::perception::EYE_HEIGHT],
                    [0.0, 0.0, 0.0, 1.0],
                    true,
                    blocks_sight,
                )
                .expect("placeable shape added");
            app.add_plugins(crate::modes::ModesPlugin)
                .insert_resource(ground)
                .init_schedule(FrameSwitched)
                .add_systems(FrameSwitched, party_after_talk);

            let start = CoreVec3::new(10.0, 0.0, 0.0);
            let follower = {
                let w = ScriptWorld::from_ecs_mut(app.world_mut());
                let hero = w.hero();
                let area = w.add(ObjectType::Area, "area", "", w.module(), CoreVec3::ZERO);
                w.put_in_area(hero, area);
                w.place_mut(hero).unwrap().position = CoreVec3::ZERO;
                paragon_core::world::objects::script_commands::set_health(
                    &mut paragon_core::scripting::delivery::functions(w).game,
                    hero,
                    10,
                );
                // The installed world's hero joined the empty party, which selected it (`CCParty::Add` 0x006376A3).
                assert_eq!(selection::selection(w), [hero]);
                let follower = w.add(ObjectType::Creature, "follower", "", area, start);
                paragon_core::world::objects::script_commands::set_health(
                    &mut paragon_core::scripting::delivery::functions(w).game,
                    follower,
                    10,
                );
                membership::set_follower_state(w, follower, membership::ACTIVE);
                w.creature_mut(follower).unwrap().perception.set_range(30.0);
                follower
            };

            crate::modes::enter_for_test(app.world_mut(), GameMode::Dialog);
            app.world_mut().run_schedule(FrameSwitched);
            crate::modes::enter_for_test(app.world_mut(), GameMode::Explore);
            app.world_mut().run_schedule(FrameSwitched);

            let after = ScriptWorld::from_ecs(app.world()).place(follower).unwrap().position;
            if blocks_sight {
                assert!(
                    after.distance(CoreVec3::ZERO) < 5.0,
                    "blocks_sight=true must teleport follower near hero, got {after:?}"
                );
            } else {
                assert_eq!(
                    after, start,
                    "blocks_sight=false must not block sight or teleport follower"
                );
            }
        }
    }
}
