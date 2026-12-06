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

use crate::input::KeyMessage;
use crate::scripting::{Draws, rules};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{hero::Player, hero::Walker};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;

/// A formation spot on free ground (`paragon_core::game::party::follow::Ground`): the engine's cleanup takes the spot
/// if it is free (IsFree 0x00A46FC0, `WalkGrid::is_free`), else the nearest free ground within 2 m back toward the
/// leader (NearestFree 0x0073E7F0, `WalkGrid::nearest_free`), and makes no reachability test: its mover then finds a
/// way, as `WalkGrid::find_route_with` does for this host's (RequestPath's ends). None where nothing is free within 2 m.
/// On the grid's height.
pub fn free_toward(
    grid: &paragon_core::ai::pathfinding::grid::WalkGrid,
    spot: paragon_core::math::Vec3,
    toward: paragon_core::math::Vec3,
) -> Option<paragon_core::math::Vec3> {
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
    Some(paragon_core::math::Vec3::new(at.x, at.y, z))
}

pub struct FollowPlugin;

impl Plugin for FollowPlugin {
    fn build(&self, app: &mut App) {
        // The follow is the controlled creature's update's (paragon_core::game::party::follow::party_follow): run at
        // its turn in the world pass (`CreatureStatue`, the host's part of its statue block), before the commands it
        // gives are carried out. What a conversation's end asks of the party is the dialogue mode's leave's
        // (`GameModeDialog::Leave` 0x006910D0, at 0x006911B2), inside the frame's switch (0x00641F9A): right after it,
        // before the client pass (0x00641FC0). The keys' messages are handled as the input is dispatched, before the
        // world's frame (0x00412EB0).
        app.add_systems(
            Update,
            (party_keys.in_set(crate::frame::InputDispatchSet), mark_controlled).chain(),
        )
        .add_systems(
            crate::scripting::world_pass::FrameSwitched,
            party_after_talk.before(crate::conversation::dialogue::DialogueEntry),
        )
        .add_systems(crate::scripting::world_pass::CreatureStatue, follow_party);
    }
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
/// let through by the modes that take them (`Input::RegisterInputMessages` 0x006DC900). Exclusive: the selection and
/// the party's options are rules over the whole world.
fn party_keys(world: &mut World, messages: &mut SystemState<MessageReader<KeyMessage>>) {
    if !rules::has_rules(world) {
        return;
    }
    let keys: Vec<KeyMessage> = match messages.get_mut(world) {
        Ok(mut reader) => reader.read().copied().collect(),
        Err(_) => return,
    };
    for m in keys {
        // Borrowed to write only for a key's message: a frame with none leaves the world unchanged.
        let w = rules::rules_mut(world);
        match m {
            KeyMessage::SelectPartyMember { index, inclusive } => {
                paragon_core::game::party::selection::handle_message_select_party_member_index_message(
                    &mut paragon_core::scripting::delivery::functions(w).game,
                    u16::from(index),
                    inclusive,
                );
            }
            KeyMessage::ToggleFullPartySelect => paragon_core::game::party::selection::select_all(w),
            // JMP 0x00636CD0 at 0x00636E28 (next) and 0x00636E38 (previous).
            KeyMessage::SelectAdjacentCharacter(next) => paragon_core::game::party::selection::select_next(
                w,
                if next {
                    paragon_core::game::party::selection::CYCLE_NEXT
                } else {
                    paragon_core::game::party::selection::CYCLE_PREVIOUS
                },
            ),
            KeyMessage::ToggleHoldParty => {
                paragon_core::game::party::options::handle_message_toggle_hold_party_message(w);
            }
            KeyMessage::ToggleRunWalk => {
                paragon_core::game::party::options::handle_message_toggle_run_walk_message(w);
            }
            _ => {}
        }
    }
}

/// The creature the player controls: what the camera follows and the player's orders move. The
/// script world's controlled creature where it is drawn, else the creature walked from clicks
/// (`Player`, a level shown without scripts).
#[derive(Component)]
pub struct Controlled;

pub(crate) fn mark_controlled(
    mut commands: Commands,
    party: Res<paragon_core::game::party::PartyData>,
    mut targets: MessageWriter<crate::camera::CameraTarget>,
    objects: crate::scripting::ObjectDrawings,
    walkers: Query<(), With<Walker>>,
    players: Query<Entity, With<Player>>,
    mut marked: Query<(Entity, &Transform, &mut Walker), With<Controlled>>,
) {
    let controlled = paragon_core::game::party::selection::controlled(&party);
    // Nobody controlled (the engine's -1: a load's saved none, SetControllable(false) leaving none):
    // nothing is the one the camera follows or the orders move.
    if controlled == paragon_core::scripting::value::OBJECT_INVALID {
        for (e, _, mut walker) in &mut marked {
            commands.entity(e).remove::<Controlled>();
            walker.reset_steering();
        }
        return;
    }
    // Its entity where it is drawn as a walker, else the creature walked from clicks.
    let drawn = objects.entity(controlled).filter(|&e| walkers.contains(e));
    let Some(entity) = drawn.or_else(|| players.iter().next()) else {
        return;
    };
    let mut was = None;
    for (e, at, mut walker) in &mut marked {
        if e != entity {
            commands.entity(e).remove::<Controlled>();
            // The selection's first leaves it: `CCParty::SetSelection` (0x00636A61) resets its steering (0x00763830).
            walker.reset_steering();
            was = Some(at.translation);
        }
    }
    if marked.get(entity).is_err() {
        commands.entity(entity).insert(Controlled);
        // A switch of control, the camera moves to it from where it was; none before it, an area entered or a game
        // made, the view is reset behind it.
        targets.write(match was {
            Some(from) => crate::camera::CameraTarget::Switched { from },
            None => crate::camera::CameraTarget::Entered,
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

/// What a conversation's end asks of the party (`paragon_core::game::party::follow::party_after_conversation`), the
/// frame it ends. Exclusive: the party is placed by a rule over the whole world, the level's sight held apart for the
/// call (a copy of its scene's handle).
fn party_after_talk(world: &mut World, mut talking: Local<bool>) {
    if !rules::has_rules(world) {
        return;
    }
    let Some(playing) = world
        .get_resource::<crate::conversation::dialogue::open_conversation::Dialogue>()
        .map(|d| d.is_playing())
    else {
        return;
    };
    if *talking && !playing {
        let level = crate::movement::ground::Ground::walk_of(world).cloned();
        // The copy of the world's grid of the area shown ([`crate::movement::walk::current`]).
        let grid = crate::movement::walk::current();
        let ground = |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| {
            free_toward(grid.as_deref()?, spot, toward)
        };
        let ground: paragon_core::game::party::follow::Ground = &ground;
        // `IsStillPerceived` (0x006A8D60) asks the rooms' view and the eye-to-eye ray alone, not the room walk.
        let view = |w: &paragon_core::world::World, a: u32, b: u32| level.as_ref().is_none_or(|g| g.views(w, a, b));
        let ray = |w: &paragon_core::world::World, a: u32, b: u32| level.as_ref().is_none_or(|g| g.sees(w, a, b));
        let w = rules::rules_mut(world);
        paragon_core::game::party::follow::party_after_conversation(w, Some(ground), &view, &ray); // Leave: 0x006911B2
    }
    *talking = playing;
}

/// What the party's update reads of the app: the clock, the creature whose turn it is, the walkers as they stand and
/// the camera that shows them.
#[derive(SystemParam)]
struct FollowScene<'w, 's> {
    time: Res<'w, Time>,
    pass: Res<'w, crate::scripting::world_pass::PassCreature>,
    walkers: Query<'w, 's, (Entity, &'static Draws, &'static Transform, &'static Walker), With<GlobalTransform>>,
    /// Each walker's place as it stands at its turn, its transforms brought up to date
    /// ([`crate::transforms::world_transform`]): the world pass runs before the frame's propagation.
    transforms: bevy::transform::helper::TransformHelper<'w, 's>,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    camera: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<crate::render::render_path::PathCamera>>,
}

/// The party's update (`CCParty::Update` 0x00630F60), run by the controlled creature's at its turn in the world pass,
/// with the walkers as they stand then. Exclusive: the follow is a rule over the whole world; what it reads of the
/// walkers and the camera is taken first.
fn follow_party(world: &mut World, scene: &mut SystemState<FollowScene>) {
    if !rules::has_rules(world) {
        return;
    }
    let (on_screen, motion, seconds) = {
        let Ok(FollowScene {
            time,
            pass,
            walkers,
            transforms,
            ids,
            camera,
        }) = scene.get(world)
        else {
            return;
        };
        // The controlled creature's statue block (its turn's `party_update`, CALL 0x006BE876).
        if !pass.turn.party_update() {
            return;
        }
        // `IsObjectOnScreen` (0x007C4D20), for the catch-up: `SetCatchUp` asks it of the creature's place itself, no
        // offset or margins (0x007604DF-0x007604E6): the object's place (+0x120) as it stands, against the camera last
        // drawn.
        let view = camera
            .iter()
            .find(|(c, _)| c.is_active)
            .and_then(|(c, eye)| Some((c, eye, c.physical_viewport_size()?.as_vec2())));
        let id = |drawn: &Draws| ids.get(drawn.0).ok().map(|id| id.0);
        let on_screen: std::collections::HashSet<u32> = walkers
            .iter()
            .filter(|(entity, ..)| {
                let place = crate::transforms::world_transform(&transforms, *entity);
                view.zip(place).is_some_and(|((c, eye, size), place)| {
                    crate::camera::projection::is_object_on_screen(c, eye, size, place.translation(), [0.0; 2])
                })
            })
            .filter_map(|(_, drawn, ..)| id(drawn))
            .collect();
        // The movement of each creature walking a path of more than one point: its end and the way to
        // its next point.
        let motion: Vec<(u32, paragon_core::game::party::follow::Motion)> = walkers
            .iter()
            .filter_map(|(_, drawn, at, walker)| Some((id(drawn)?, leader_motion(walker, at.translation)?)))
            .collect();
        (on_screen, motion, time.delta_secs())
    };
    let party = rules::rules_mut(world).party_state_mut();
    party.on_screen = on_screen;
    party.motion.clear();
    party.motion.extend(motion);
    // The copy of the world's grid of the area shown ([`crate::movement::walk::current`]).
    let grid = crate::movement::walk::current();
    let ground =
        |spot: paragon_core::math::Vec3, toward: paragon_core::math::Vec3| free_toward(grid.as_deref()?, spot, toward);
    let ground: paragon_core::game::party::follow::Ground = &ground;
    rules::with_game(world, |f| {
        paragon_core::game::party::follow::party_follow(&mut f.game, seconds, Some(ground));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hero drawn twice after a transition: the area left's stale drawing, marked and unseen,
    /// and the one walked in the area entered (`Player`): the mark moves to the walked one.
    #[test]
    fn the_mark_goes_to_the_drawing_seen() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::camera::CameraTarget>()
            .add_systems(Update, mark_controlled);
        let hero = rules::rules(app.world()).hero();
        let stale = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            hero,
            (
                Walker::default(),
                Controlled,
                InheritedVisibility::HIDDEN,
                Transform::default(),
            ),
        );
        let fresh = crate::scripting::objects::spawn_drawing(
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

    /// The selection's first leaving it resets that creature's steering (`CCParty::SetSelection` 0x00636A61,
    /// 0x00763830): the keys' drive stops, a walk a click gave it goes on.
    #[test]
    fn control_leaving_a_creature_stops_its_drive() {
        use paragon_core::ai::movement::Motion;
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.add_message::<crate::camera::CameraTarget>()
            .add_systems(Update, mark_controlled);
        let hero = rules::rules(app.world()).hero();
        let walking = |driven| Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                motion: Motion::Moving,
                speed: 4.0,
                path: vec![paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X],
                next: 1,
                driven,
                ..Default::default()
            },
            ..Default::default()
        };
        let driven = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            hero,
            (
                walking(true),
                Controlled,
                InheritedVisibility::HIDDEN,
                Transform::default(),
            ),
        );
        crate::scripting::objects::spawn_drawing(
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
        let left = app.world().get::<Walker>(driven).unwrap();
        assert_eq!(left.motion, Motion::Stopping);
        assert!(left.path.is_empty());
    }
}
