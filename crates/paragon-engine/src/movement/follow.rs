//! The party following its controlled creature (#34; issue #22 before it), the host's side of the
//! engine's rule. paragon-core's follow.rs is the rule, as lib-agent-2 read the exe: every 0.5 s
//! each member and non-party follower is given (or has retargeted) a MoveToLocation, run, to its
//! slot of the walking formation, or a jump when the controlled creature no longer perceives it;
//! `carry_out` (scripting/commands.rs) carries those out as any command. Here, each frame:
//!
//! - the creatures walking a path give the script world their movement (`Motion`: the path's end
//!   and the way), which turns the formation and sets the start distance;
//! - the follow's clock is moved on (`party_follow`), with the walk grid's nearest walkable ground
//!   as the free-cell cleanup;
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
use crate::scripting::Draws;
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::party::PartyData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World as ScriptWorld;
use paragon_core::world::state::object_table::Objects;

/// A formation spot on free ground (`paragon_core::game::party::follow::Ground`): the engine's cleanup takes the spot
/// if it is free (IsFree 0x00A46FC0, `WalkGrid::is_free`), else the nearest free ground within 2 m back toward the
/// leader (NearestFree 0x0073E7F0, `WalkGrid::nearest_free`), and makes no reachability test: its mover then finds a
/// way, as `WalkGrid::find_route_with` does for this host's (RequestPath's ends). None where nothing is free within 2
/// m. On the grid's height.
pub fn free_toward(
    grid: &paragon_core::ai::pathfinding::grid::WalkGrid,
    spot: CoreVec3,
    toward: CoreVec3,
) -> Option<CoreVec3> {
    let (from, to) = (spot.xy(), toward.xy());
    let mover = paragon_core::ai::pathfinding::Mover::default();
    let at = if grid.is_free(from, mover.stamp_radius()) {
        from
    } else {
        let probe = paragon_core::world::placement::SafeProbe {
            half: mover.stamp_radius(),
            ..Default::default()
        };
        grid.nearest_free(
            None,
            from.extend(grid.cell_height(from)),
            to - from,
            paragon_core::ai::pathfinding::request_path::GOAL_REACH,
            &probe,
        )?
        .xy()
    };
    // The spot's z as the engine puts a creature there (SetPosition's snap, 0x006B1790): GroundHeight,
    // seeded by the grid's height as GetSafeLocation seeds its candidates; never the grid's alone
    // (lib-agent-2, #72).
    let grid_z = grid.cell_height(at);
    let z = crate::movement::ground::walk_scene().map_or(grid_z, |g| g.height([at.x, at.y, grid_z]));
    Some(CoreVec3::new(at.x, at.y, z))
}

pub(crate) fn register(app: &mut App) {
    // The follow is the controlled creature's update's (paragon_core::game::party::follow::party_follow): run at
    // its turn in the world pass (`CreatureStatue`, the host's part of its statue block), before the commands it
    // gives are carried out. What a conversation's end asks of the party is the dialogue mode's leave's
    // (`GameModeDialog::Leave` 0x006910D0, at 0x006911B2), inside the frame's switch (0x00641F9A): right after it,
    // before the client pass (0x00641FC0). The keys' messages are handled as the input is dispatched, before the
    // world's frame (0x00412EB0).
    app.add_systems(
        Update,
        (party_keys, mark_controlled)
            .chain()
            .in_set(crate::frame::InputDispatchSet),
    )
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
fn party_keys(input: Option<(Res<Objects>, ResMut<PartyData>, MessageReader<KeyMessage>)>, mut commands: Commands) {
    use paragon_core::game::party::selection;
    let Some((_, mut party, mut messages)) = input else {
        return;
    };
    for &message in messages.read() {
        match message {
            KeyMessage::SelectPartyMember { index, inclusive } => commands.queue(move |world: &mut World| {
                let mut f = paragon_core::scripting::delivery::functions(ScriptWorld::from_ecs_mut(world));
                selection::handle_message_select_party_member_index_message(&mut f.game, u16::from(index), inclusive);
            }),
            KeyMessage::ToggleFullPartySelect => commands.queue(|world: &mut World| {
                selection::select_all(ScriptWorld::from_ecs_mut(world));
            }),
            KeyMessage::SelectAdjacentCharacter(next) => commands.queue(move |world: &mut World| {
                selection::select_next(
                    ScriptWorld::from_ecs_mut(world),
                    if next {
                        selection::CYCLE_NEXT
                    } else {
                        selection::CYCLE_PREVIOUS
                    },
                );
            }),
            KeyMessage::ToggleHoldParty => {
                party.hold = !party.hold;
            }
            KeyMessage::ToggleRunWalk => {
                party.run = !party.run;
            }
            _ => {}
        }
    }
}

/// The creature the player controls: what the camera follows and the player's orders move. The script world's
/// controlled creature where it is drawn as a walker; none stands in for it while it is not (`RetargetCamera` 0x0070BDF0
/// targets the controlled object by its id).
#[derive(Component)]
pub struct Controlled;

pub(crate) fn mark_controlled(
    mut commands: Commands,
    party: Res<paragon_core::game::party::PartyData>,
    mut targets: MessageWriter<CameraTarget>,
    mut sets: MessageReader<paragon_core::game::party::selection::SelectionSet>,
    objects: crate::scripting::ObjectDrawings,
    mut walkers: Query<&mut Walker>,
    marked: Query<(Entity, &Transform), With<Controlled>>,
) {
    // Each `SetSelection` whose first creature left (0x00636A61) resets its steering (`PlayerSteering::Reset`
    // 0x00763830), in the calls' order.
    for set in sets.read().filter(|s| s.from != s.to) {
        if let Some(mut walker) = objects.entity(set.from).and_then(|e| walkers.get_mut(e).ok()) {
            walker.reset_steering();
        }
    }
    let controlled = paragon_core::game::party::selection::controlled(&party);
    // Nobody controlled (the engine's -1: a load's saved none, SetControllable(false) leaving none):
    // nothing is the one the camera follows or the orders move.
    if controlled == paragon_core::scripting::value::OBJECT_INVALID {
        for (e, _) in &marked {
            commands.entity(e).remove::<Controlled>();
        }
        return;
    }
    // Its entity where it is drawn as a walker; not yet drawn, the mark waits for it.
    let Some(entity) = objects.entity(controlled).filter(|&e| walkers.contains(e)) else {
        return;
    };
    let mut was = None;
    let mut already_marked = false;
    for (e, at) in &marked {
        if e == entity {
            already_marked = true;
        } else {
            commands.entity(e).remove::<Controlled>();
            was = Some(at.translation);
        }
    }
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

/// What the follow reads of a creature's own movement (`PartyFollow::ShouldMove` 0x00760980, `WouldBeLocation`
/// 0x00760810): it stands while its controller's state (+0xB20) is idle or turning in place (0 or 4); else it moves,
/// and the start distance is measured from the end of its path (`MovementPath` +0x30) only when the path has more than
/// one waypoint and the creature is not driven (+0xB24), else from its own place (0x00760A06..0x00760A33). The
/// formation is turned by its direction (+0xAB0, the controller's desired direction) where that is a unit vector, else
/// by its facing: a driven creature's direction is the drive's, a walker's the way to its next waypoint; the direction
/// a stopping creature keeps (+0xAB0 is never cleared) is not kept here, so its formation turns by its facing
/// (INFERRED, #169).
pub(crate) fn leader_motion(walker: &Walker, at: Vec3) -> Option<paragon_core::game::party::follow::Motion> {
    use paragon_core::ai::movement::Motion as State;
    if !matches!(walker.motion, State::Moving | State::Stopping) {
        return None;
    }
    if let Some(direction) = walker.driving() {
        return Some(paragon_core::game::party::follow::Motion {
            destination: at.core(),
            direction,
        });
    }
    // The path's end while the path has its waypoints (`waypoints.size() > 1` at 0x00760A06, whatever the follower's
    // index): a leader stopping at its last waypoint is still measured from there until the stop clears the path.
    let (destination, direction) = if walker.path.len() > 1 {
        let way = walker
            .path
            .get(walker.next)
            .map_or(Vec2::ZERO, |next| (next.glam() - at).truncate().normalize_or_zero());
        (walker.path[walker.path.len() - 1].glam(), way)
    } else {
        (at, Vec2::ZERO)
    };
    Some(paragon_core::game::party::follow::Motion {
        destination: destination.core(),
        direction: direction.core(),
    })
}

/// Place the party as the conversation's mode leaves, on the frame it ends.
fn party_after_talk(
    object_table: Option<Res<Objects>>,
    dialogue: Option<Res<crate::conversation::dialogue::open_conversation::Dialogue>>,
    level: Option<Res<crate::movement::ground::Ground>>,
    mut talking: Local<bool>,
    mut commands: Commands,
) {
    let (Some(_), Some(dialogue)) = (object_table, dialogue) else {
        return;
    };
    let playing = dialogue.is_playing();
    if *talking && !playing {
        let level = level
            .as_deref()
            .and_then(crate::movement::ground::Ground::walk)
            .cloned();
        commands.queue(move |world: &mut World| {
            let ground = |grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>, spot, toward| {
                free_toward(grid?, spot, toward)
            };
            // IsStillPerceived asks the rooms' view and the eye-to-eye ray alone.
            let view = |w: &ScriptWorld, a, b| level.as_ref().is_none_or(|g| g.views(w, a, b));
            let ray = |w: &ScriptWorld, a, b| level.as_ref().is_none_or(|g| g.sees(w, a, b));
            ScriptWorld::from_ecs_mut(world).with_installed_tables(|f| {
                paragon_core::game::party::follow::party_after_conversation(f, Some(&ground), &view, &ray);
            });
        });
    }
    *talking = playing;
}

/// What the party's update reads of the app: the clock, the creature whose turn it is, the walkers as they stand and
/// the camera that shows them.
#[derive(SystemParam)]
struct FollowScene<'w, 's> {
    time: Res<'w, Time>,
    pass: Res<'w, crate::scripting::world_pass::PassCreature>,
    walkers: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static Transform,
            &'static Walker,
            Has<ChildOf>,
        ),
        With<GlobalTransform>,
    >,
    /// Each walker's place as it stands at its turn, its transforms brought up to date
    /// ([`crate::transforms::world_transform`]): the world pass runs before the frame's propagation.
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    camera: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
}

/// The party's update runs at the controlled creature's turn, with the walkers as they stand then.
fn follow_party(
    scene: Option<FollowScene>,
    party: Option<ResMut<PartyData>>,
    scripts: Option<(Res<crate::world::level::Install>, Res<crate::scripting::ScriptCache>)>,
    mut scratch_on_screen: Local<std::collections::HashSet<u32>>,
    mut scratch_motion: Local<std::collections::HashMap<u32, paragon_core::game::party::follow::Motion>>,
    mut commands: Commands,
) {
    let (Some(scene), Some(mut party)) = (scene, party) else {
        return;
    };
    if !scene.pass.turn.party_update() {
        return;
    }
    // IsObjectOnScreen checks the object's own place against the camera last drawn.
    let view = scene
        .camera
        .iter()
        .find(|(c, _)| c.is_active)
        .and_then(|(c, eye)| Some((c, eye, c.physical_viewport_size()?.as_vec2())));
    scratch_on_screen.clear();
    scratch_motion.clear();
    for (entity, drawn, at, walker, parented) in &scene.walkers {
        let Some(id) = drawn.id_in(&scene.ids) else { continue };
        if view.is_some_and(|(camera, eye, size)| {
            let position = if parented {
                crate::transforms::world_transform(&scene.transforms, entity).map(|place| place.translation())
            } else {
                Some(at.translation)
            };
            position.is_some_and(|position| {
                crate::camera::projection::is_object_on_screen(camera, eye, size, position, [0.0; 2])
            })
        }) {
            scratch_on_screen.insert(id);
        }
        if let Some(motion) = leader_motion(walker, at.translation) {
            scratch_motion.insert(id, motion);
        }
    }
    if *scratch_on_screen != party.on_screen {
        std::mem::swap(&mut party.on_screen, &mut *scratch_on_screen);
    }
    if *scratch_motion != party.motion {
        std::mem::swap(&mut party.motion, &mut *scratch_motion);
    }
    if scripts.is_none() {
        return;
    }
    let seconds = scene.time.delta_secs();
    commands.queue(move |world: &mut World| {
        let ground = |grid: Option<&paragon_core::ai::pathfinding::grid::WalkGrid>, spot, toward| {
            free_toward(grid?, spot, toward)
        };
        rules::with_game(world, |f| {
            paragon_core::game::party::follow::party_follow(&mut f.game, seconds, Some(&ground));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::objects::spawn_drawing;
    use crate::world::level::hero::Player;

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
        {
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
        }
        app.update();
        assert!(app.world().get::<Controlled>(hero_drawn).is_none());
    }

    /// The follow measures a driven leader from its own place and counts it as moving (0x00760A06: +0xB24 set skips the
    /// path's end), a walking one from its path's end; a standing one (idle or turning) is not in the map.
    #[test]
    fn the_follow_reads_the_leaders_own_movement() {
        use paragon_core::ai::movement::Motion as State;
        let at = Vec3::new(1.0, 2.0, 0.0);
        let mut walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                motion: State::Moving,
                driven: true,
                desired: Some(Vec2::X.core()),
                path: vec![at.core(), Vec3::new(9.0, 2.0, 0.0).core()],
                next: 1,
                ..Default::default()
            },
            ..Default::default()
        };
        let m = leader_motion(&walker, at).unwrap();
        assert_eq!((m.destination, m.direction), (at.core(), Vec2::X.core()));
        walker.driven = false;
        let m = leader_motion(&walker, at).unwrap();
        assert_eq!(
            (m.destination, m.direction),
            (Vec3::new(9.0, 2.0, 0.0).core(), Vec2::X.core())
        );
        // Stopping past its last waypoint with the path still held, it is measured from the path's end yet.
        walker.next = 2;
        walker.motion = State::Stopping;
        let m = leader_motion(&walker, at).unwrap();
        assert_eq!(
            (m.destination, m.direction),
            (Vec3::new(9.0, 2.0, 0.0).core(), Vec2::ZERO.core())
        );
        // Stopping with its path done is still moving to the follow (state 3), standing (0 or 4) is not.
        walker.path.clear();
        walker.motion = State::Stopping;
        let m = leader_motion(&walker, at).unwrap();
        assert_eq!((m.destination, m.direction), (at.core(), Vec2::ZERO.core()));
        for state in [State::Idle, State::Turning] {
            walker.motion = state;
            assert!(leader_motion(&walker, at).is_none());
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
}
