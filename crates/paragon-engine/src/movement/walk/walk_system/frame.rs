//! Gather walkers and step their controllers in movement order.

use super::animation::WalkerAnimation;
use super::placement::step_and_land;
use super::{StepInput, write_place};
use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::RecordView;
use crate::movement::ground::Ground;
use crate::movement::transition::ClipMotions;
use crate::movement::walk::start_stop::MoveClips;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::{Naming, named_in};
use crate::vector::{ToCore, ToGlam, yaw_rotation};
use crate::world::level::{ClipTree, Install, Walker};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::ai::movement::controller::{OBSTACLE_REACH, capsule_included};
use paragon_core::ai::movement::frame_step::Frame;
use paragon_core::ai::movement::frame_update::Updated;
use paragon_core::ai::movement::{Motion, controller_ms, speed_of};
use paragon_core::ai::pathfinding::area_grids::{AreaGrids, NO_GRID_CLEARANCE};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::party::PartyData;
use paragon_core::math::{Vec2 as CoreVec2, Vec3 as CoreVec3};
use paragon_core::scripting::value::OBJECT_INVALID;
use paragon_core::world::ActiveParty;
use paragon_core::world::area::creature_tree::SceneCreatures;
use paragon_core::world::game::Data;
use paragon_core::world::placement::{self, ControllerState};
use paragon_core::world::properties::{is_dead_creature, set::CreatureProperties};
use paragon_core::world::state::activity::Activity;
use paragon_core::world::state::death_effect::PendingDeath;
use paragon_core::world::state::effects_holder::Effects;
use paragon_core::world::state::movement_controller::{MoveDirection, MovementOff, Moving};
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::script_variables::ScriptState;
use paragon_core::world::state::timer::WorldClock;

/// The walkers' drawings, in movement order. Cutscene actors move by their tracks.
type DrawnWalker = (Entity, Naming);
type WalkFilter = (
    With<Walker>,
    With<Transform>,
    Without<crate::conversation::cutscene::Acting>,
);
type WalkParts = (
    &'static Object,
    Option<&'static ModelState>,
    Option<&'static CreatureProperties>,
    Option<&'static Activity>,
    Option<&'static Effects>,
    Option<&'static ScriptState>,
    Has<MovementOff>,
    Has<Moving>,
    Has<paragon_core::conversation::dialog_participant::Frozen>,
    Has<PendingDeath>,
);
type CreatureMut = (Option<&'static mut CreatureData>, Option<&'static mut MoveDirection>);

/// Read-only scene inputs for [`walk`], disjoint from the mutable components in [`WalkWriters`].
#[derive(SystemParam)]
pub(in crate::movement::walk) struct WalkReaders<'w, 's> {
    walkers: Query<'w, 's, DrawnWalker, WalkFilter>,
    meta: Query<
        'w,
        's,
        (
            Option<&'static crate::scripting::performer::Performer>,
            Option<&'static ClipTree>,
            Option<&'static crate::creature::update_gate::UpdateGate>,
            Has<crate::movement::follow::Controlled>,
        ),
    >,
    parts: Query<'w, 's, WalkParts>,
    ids: Query<'w, 's, &'static ObjectId>,
    objects: Option<Res<'w, Objects>>,
    party: Option<Res<'w, PartyData>>,
    active_party: Option<Res<'w, ActiveParty>>,
    area_grids: Option<Res<'w, AreaGrids>>,
    shown: Option<Res<'w, crate::world::level::ShownArea>>,
    scenes: Option<Res<'w, SceneCreatures>>,
    clock: Option<Res<'w, WorldClock>>,
    time: Option<Res<'w, Time>>,
    ground: Option<Res<'w, Ground>>,
    install: Option<Res<'w, Install>>,
}

/// Mutable ECS queries and resources written while stepping walkers.
#[derive(SystemParam)]
pub(in crate::movement::walk) struct WalkWriters<'w, 's> {
    walkers: Query<
        'w,
        's,
        (
            &'static mut Walker,
            Option<&'static mut AnimationPlayer>,
            Option<&'static mut ClipSet>,
        ),
    >,
    transforms: Query<'w, 's, &'static mut Transform>,
    rows: Query<'w, 's, &'static mut PlayingRows>,
    places: Query<'w, 's, &'static mut Place>,
    creatures: Query<'w, 's, CreatureMut>,
    motions: Option<ResMut<'w, ClipMotions>>,
    camera: Option<ResMut<'w, crate::camera::GameCamera>>,
}

pub(in crate::movement::walk) struct WalkEntry {
    entity: Entity,
    object: Option<u32>,
    creature: Option<Entity>,
    holder: Entity,
}

impl WalkEntry {
    /// Only standalone walkers write their transform. A missing rules object leaves its drawing untouched.
    fn leave(
        &self,
        places: &mut Query<&mut Place>,
        transforms: &mut Query<&mut Transform>,
        translation: Option<Vec3>,
        orientation: Option<CoreVec3>,
    ) {
        if self.object.is_some() {
            if let Some(entity) = self.creature
                && let Ok(place) = places.get_mut(entity)
            {
                write_place(place, translation, orientation);
            }
            return;
        }
        if let Ok(mut drawn) = transforms.get_mut(self.entity) {
            if let Some(translation) = translation
                && drawn.translation != translation
            {
                drawn.translation = translation;
            }
            if let Some(orientation) = orientation {
                let rotation = yaw_rotation(orientation);
                if drawn.rotation != rotation {
                    drawn.rotation = rotation;
                }
            }
        }
    }
}

/// Pre-step snapshot read from the rules world before mutating a walker's components.
struct WalkSnapshot {
    at: Transform,
    began_facing: Option<CoreVec3>,
    gated_dt: f32,
    has_facing_asked: bool,
    drawn: bool,
    pace: f32,
    ground_normal: Option<[f32; 3]>,
    root: RecordView,
    prev_move_dir: Option<CoreVec2>,
}

/// Each walker's frame of `CCCreature::UpdateMovement` (0x006BB890): its movement controller updated by core
/// (`MovementController::Update` 0x00A644E0 with the anim controller, [`MovementController::update`]; DAOLib
/// dev/ANIMATION.md, "Movement animation" and "Transition clips"), then the creature placed by the answer:
/// - the frame handed to core: whole milliseconds of the creature's gated time, its place and facing, the ground's
///   normal under a mover (`CCObject::RefreshGroundCache`, the frame's +0x20, for a run's slope), its pace (`GetSpeed`
///   0x00A63120: the table's speed for its gait, the follow's catch-up, the movement rate effects), the way to its move
///   target's strike point (`DirectionToTarget` 0x00A63770);
/// - its facing: the frame's turn is the creature's orientation (`SetOrientation` 0x00694CE0, at 0x006BBA45) where no
///   root-motion clip holds it; while one holds it, the turn is handed to the root motion where the clip has no turn of
///   its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A); a model looks along its +y at a facing of 0;
/// - its place is its capsule controller's (0x006B6880, 0x006B2220: `Ground::controller_step`, core's
///   movement/controller.rs): the step taken toward its way, stopped or turned by walls, placeables and other
///   creatures, its z the floor the capsule stands on, a capsule held shorter than the creature's own standing as the
///   whole one would (core's `ControllerState::controller_for_move`); the grid's height only where the level has no
///   collision; a creature standing with no move or turn is not moved, its z kept (#177); a clip's root motion places
///   it while it holds;
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's (0x006BB9CA), which the
///   held world does not run (`World::update_held`); a cut's actors move by its tracks.
///
/// The place and facing are the rules' (the creature's +0x120 and +0x130, read into the controller's frame and written
/// back by the update, [`leave`]); the drawing follows them (scripting/performer/places.rs `draw_places`), and nothing
/// is read back from it. A walker with no creature (a level shown alone) has its drawing's.
///
/// Each walker writes its updated `Place` before the next walker reads the world so every sweep and aim sees where
/// earlier walkers landed.
pub(in crate::movement::walk) fn walk(
    readers: WalkReaders,
    mut writers: WalkWriters,
    mut commands: Commands,
    mut entries: Local<Vec<WalkEntry>>,
    mut obstacles: Local<Vec<(CoreVec3, placement::Controller)>>,
) {
    let (Some(objects), Some(clock), Some(time)) = (
        readers.objects.as_deref(),
        readers.clock.as_deref(),
        readers.time.as_deref(),
    ) else {
        return;
    };
    if clock.world_held() || readers.walkers.is_empty() {
        return;
    }
    let Some(grid) = crate::movement::walk::grid_for_area_opt(readers.area_grids.as_deref(), readers.shown.as_deref())
    else {
        return;
    };
    if writers.motions.is_none() {
        return;
    }

    let dt = time.delta_secs();
    let ground = readers.ground.as_deref();
    let install = readers.install.as_deref();
    let data = InstallData::of(install.map(|i| &*i.0));
    let data_ref: Option<&dyn Data> = data.as_ref().map(|d| d as &dyn Data);
    let tables: &dyn Data = data_ref.unwrap_or(&paragon_core::game::NoTables);
    let party = readers.party.as_deref();
    let has_party = readers
        .active_party
        .as_deref()
        .and_then(|p| objects.entity(p.0))
        .is_some_and(|e| readers.parts.contains(e));

    entries.clear();
    entries.extend(readers.walkers.iter().map(|(entity, naming)| {
        let object = named_in(&readers.ids, naming);
        WalkEntry {
            entity,
            object,
            creature: object.and_then(|id| objects.entity(id)),
            holder: crate::creature::clipset::rows_holder(entity, naming.0),
        }
    }));
    // Deterministic sequential collision order independent of ECS archetype layout.
    entries.sort_unstable_by_key(|e| (e.object.unwrap_or(u32::MAX), e.entity));

    for entry in entries.drain(..) {
        let Ok((performer, tree, gate, controlled_here)) = readers.meta.get(entry.entity) else {
            continue;
        };
        let part = entry.creature.and_then(|e| readers.parts.get(e).ok());
        let (movement_off, had_moving, frozen) = part.map_or((false, false, false), |p| (p.6, p.7, p.8));

        // Phase 1: snapshot read-only state for this walker (including prior walkers' places).
        let snapshot = {
            let Ok(mut at) = writers.transforms.get(entry.entity).copied() else {
                continue;
            };
            // `CCCreature::UpdateMovement` (0x006BB890) is for living creatures only (`carry_out_frame` skips dead
            // creatures too). Stepping a dead creature's movement controller can consume a stale `facing_asked` or
            // path and overwrite its death animation (`DIE`/`DEAD`) with a standing turn or idle `PAUSE_ROW`.
            if part.is_some_and(|(o, _, props, ..)| is_dead_creature(o, props)) {
                if let Some(entity) = entry.creature {
                    let (creature, direction) = writers.creatures.get_mut(entity).unwrap_or((None, None));
                    if had_moving || direction.is_some() {
                        commands.entity(entity).remove::<(Moving, MoveDirection)>();
                    }
                    if let Some(mut c) = creature
                        && c.facing_asked.is_some()
                    {
                        c.facing_asked = None;
                    }
                }
                if let Ok((mut walker, player, transitions)) = writers.walkers.get_mut(entry.entity) {
                    let walker = walker.bypass_change_detection();
                    walker.facing_asked = None;
                    if walker.anim.weights().is_some()
                        || !walker.anim.shares().is_empty()
                        || walker.motion != Motion::Idle
                    {
                        walker.hard_stop();
                    }
                    if let (Some(mut player), Some(mut set)) = (player, transitions) {
                        let nodes = walker.locomotion_nodes(performer);
                        if nodes.iter().any(|&n| player.animation(n).is_some()) {
                            set.stop_movement_leaves(&mut player, &nodes);
                        }
                    }
                }
                continue;
            }
            // The creature as the rules have it: `CCCreature::UpdateMovement` (0x006BB890) reads its +0x120 and
            // +0x130 into the controller's frame, so its controller turns from its orientation vector as the rules
            // last left it (a script's facing, a jump's). A walker with no creature (a level shown alone) stands
            // where it is drawn.
            let mut began_facing = None;
            if let Some(place) = entry.creature.and_then(|e| writers.places.get(e).ok()) {
                at.translation = place.position.glam();
                at.rotation = yaw_rotation(place.orientation);
                began_facing = Some(place.orientation);
            }
            // `CCCreature::ThrottleUpdate` (0x006A5200): a throttled frame skips the movement controller (slot
            // 0x110 of slot 0x160), a passing one is given all the time since the last (creature/update_gate.rs).
            let Some(gated_dt) = crate::creature::update_gate::UpdateGate::dt(gate, dt) else {
                if let Some(facing) = began_facing
                    && let Ok((mut walker, ..)) = writers.walkers.get_mut(entry.entity)
                {
                    walker.bypass_change_detection().orientation = facing;
                }
                continue;
            };
            let Ok((walker_ro, ..)) = writers.walkers.get(entry.entity) else {
                continue;
            };
            // The byte +0x74 (`CCCreature::SetVisible`) the controller's update tests for its anim controller.
            let model = part.and_then(|(_, m, ..)| m);
            let drawn = model.is_some_and(|m| m.scene.controller_drawn());
            let in_combat = performer.is_some_and(crate::scripting::performer::Performer::in_combat);
            let (creature, move_dir) = entry
                .creature
                .and_then(|e| writers.creatures.get(e).ok())
                .unwrap_or((None, None));
            // Only StepPosition and FollowPath ask for speed (0x00A64545, 0x00A64558).
            // A standing turn can begin later. Placement probes the surface then if needed.
            let (pace, ground_normal) = if let Some(column) = walker_ro.speed_column(in_combat) {
                let pace = match entry.object {
                    Some(_) => speed_of(tables, column, model, creature),
                    None => performer.map_or(paragon_core::ai::movement::GET_SPEED_PRESET, |p| {
                        column.table_speed(tables, p.appearance_row)
                    }),
                };
                let normal = ground
                    .and_then(|g| g.ground_height(at.translation.to_array()))
                    .map(|hit| hit.normal);
                (pace, normal)
            } else {
                (0.0, None)
            };
            // The creature's root motion record as its movement update begins (`CCCreature::UpdateMovement` 0x006BB890
            // reads it through `IsRootMotionClipHeld` 0x00695670); a creature with no script object has none.
            let root = creature.map_or_else(RecordView::default, |c| RecordView::of(&c.root_motion));
            let has_facing_asked = creature.is_some_and(|c| c.facing_asked.is_some());
            let prev_move_dir = move_dir.map(|d| d.0);
            WalkSnapshot {
                at,
                began_facing,
                gated_dt,
                has_facing_asked,
                drawn,
                pace,
                ground_normal,
                root,
                prev_move_dir,
            }
        };

        // Phase 2: step the movement controller and animation directly on typed ECS queries, then apply facing,
        // camera trail, and moving flags.
        let (next, is_moving_now, removed_move_dir) = {
            let Some(motions) = writers.motions.as_deref_mut() else {
                continue;
            };
            let Ok((mut walker, mut player, mut transitions)) = writers.walkers.get_mut(entry.entity) else {
                continue;
            };
            let mut rows = writers.rows.get_mut(entry.holder).ok();
            let walker = walker.bypass_change_detection();
            if let Some(facing) = snapshot.began_facing {
                walker.orientation = facing;
            }
            // A script's facing ask (the facing apply 0x00655170 calls `MovementController::SetDesiredFacing`
            // 0x00A638B0 inside the script's call) is handed to the creature's controller, which makes the call once
            // at this update's head.
            if snapshot.has_facing_asked
                && let Some(e) = entry.creature
                && let Ok((Some(mut c), _)) = writers.creatures.get_mut(e)
            {
                walker.facing_asked = c.facing_asked.take();
            }

            let mut root = snapshot.root;
            // The record itself, for the stop band's root clip at its own time (`StopClipTravelLeft` 0x00A636B0).
            let record = entry
                .creature
                .and_then(|e| writers.creatures.get(e).ok())
                .and_then(|(c, _)| c)
                .map(|c| &c.root_motion);
            // The controller can ask for a strike point after moving. Borrow the target's
            // components until the step ends so core can choose the ring from that position.
            let move_target = walker.move_target;
            let target = move_target.and_then(|id| {
                let entity = objects.entity(id)?;
                let (object, model, ..) = readers.parts.get(entity).ok()?;
                let place = writers.places.get(entity).ok();
                let creature = writers.creatures.get(entity).ok().and_then(|(c, _)| c);
                Some((object, place, model, creature))
            });
            let aim = |from| {
                move_target?;
                let point = match target {
                    Some((object, Some(place), model, creature)) => {
                        paragon_core::game::combat::melee_ring::strike_point_of(object, place, model, creature, from)
                    }
                    Some(_) => from,
                    None => paragon_core::ai::strafe::MOVE_TARGET_POINT,
                };
                Some(paragon_core::ai::strafe::direction_to_target(from, point))
            };
            let (updated, next) = run_controller_update(
                &mut commands,
                motions,
                ControllerContext {
                    install,
                    entity: entry.entity,
                    performer,
                    tree,
                    snapshot: &snapshot,
                    aim: &aim,
                    record,
                },
                WalkerBody {
                    root: &mut root,
                    walker,
                    player: player.as_mut().map(Mut::bypass_change_detection),
                    transitions: transitions.as_mut().map(Mut::bypass_change_detection),
                    rows: rows.as_mut().map(Mut::bypass_change_detection),
                },
            );
            let moving = updated.moving;

            // The controller's answer (0x00A644E0, called at 0x006BB9CA): its state as the update began not 0 (#177:
            // a creature with no move or turn keeps its z as placed or loaded), so a walk whose stop ended in this
            // update answers it too.
            let controlled = updated.stepped;
            // `CCCreature::UpdateMovement` (0x006BB890) tells the camera rig of the controlled creature's walk: the
            // controller answering false (state 0 with its anim controller still active) clears the trail, answering
            // true with path points and not driven (+0xB24) starts its half second's countdown (camera trail,
            // `paragon_core::camera::Trail`).
            if controlled_here {
                let arm = controlled && !walker.path.is_empty() && !walker.driven;
                let clear = !controlled && walker.anim.held().is_some();
                if (arm || clear)
                    && let Some(camera) = writers.camera.as_deref_mut()
                {
                    let mut trail = camera.rig.trail;
                    if arm {
                        trail.arm();
                    } else {
                        trail.clear();
                    }
                    if trail != camera.rig.trail {
                        camera.rig.trail = trail;
                    }
                }
            }

            // What the snap's search reads (`MovementController::IsMoving` 0x00A630E0, World::moving). A way given and
            // not yet stepped counts, as it does for `controlled`: the exe's state is set as the way is given.
            let is_moving_now = moving || walker.is_moving(!movement_off, snapshot.drawn);
            let mut removed_move_dir = false;
            if let Some(creature) = entry.creature {
                if is_moving_now {
                    if !had_moving {
                        commands.entity(creature).insert(Moving);
                    }
                } else if had_moving || snapshot.prev_move_dir.is_some() {
                    commands.entity(creature).remove::<(Moving, MoveDirection)>();
                    removed_move_dir = true;
                }
            }

            // The creature takes the frame's facing after the update (`CCCreature::UpdateMovement` 0x006BB890). While
            // a clip holds it, the turn is handed to its root motion (used where the clip has no turn of its own).
            let held_now = root.runs() || updated.clip_began;
            let mut write_facing = false;
            if let Some(turned) = updated.turned {
                if updated.clip_began {
                    // A clip begun this frame holds the creature from the next, its root motion begun at the facing
                    // the update began with.
                } else if root.is_root_motion_clip_held() {
                    // With a root-motion clip held (0x006BBA22) the controller's turn goes to the root motion where
                    // the clip has no turn of its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A), the turn as
                    // an angle, the shorter way.
                    let degrees = paragon_core::math::angle::wrap_degrees(
                        turned.to_angle() - walker.facing(),
                        -paragon_core::math::angle::HALF_TURN,
                        paragon_core::math::angle::HALF_TURN,
                    );
                    crate::creature::root_motion::with_record(&mut commands, entry.entity, move |r| {
                        r.turn_by(degrees);
                    });
                } else {
                    // None held (none, or a lunge's): the frame's facing is the creature's orientation
                    // (`SetOrientation` 0x00694CE0, called at 0x006BBA45).
                    walker.orientation = turned;
                    write_facing = true;
                }
            } else if !moving
                && matches!(walker.motion, Motion::Idle | Motion::Moving)
                && !held_now
                && entry.object.is_some()
                && !frozen
            {
                // A facing set at once while it stands, or while its walk is done and the state not yet (an attacker's
                // turn to its target, attack.rs), is drawn too.
                write_facing = snapshot.at.rotation.angle_between(yaw_rotation(walker.orientation)) > 1e-3;
            }
            // A turn the update made of the controller's orientation vector at once (a facing asked) is the creature's
            // too (`SetOrientation` 0x00694CE0 writes the frame's copy back), as the end of the world pass copied it
            // before the place was the rules' alone; a vector the update left as it was stays the rules' as they have
            // it.
            if write_facing || snapshot.began_facing.is_some_and(|began| began != walker.orientation) {
                entry.leave(
                    &mut writers.places,
                    &mut writers.transforms,
                    None,
                    Some(walker.orientation),
                );
            }

            // The capsule moved to the frame's place (0x006B6880, at 0x006BBA39) where the controller answered and no
            // clip holds the creature (`IsRootMotionClipHeld` 0x00695670: a clip begun this frame or one the record
            // holds; a root motion running with no clip, a lunge's, leaves the controller to place it): a clip's root
            // motion places it then, not the controller (core's `Updated::places`).
            if !updated.places(updated.clip_began || root.is_root_motion_clip_held()) {
                // Reconcile a detached ground-snapped capsule once walking stops (unless held by
                // root motion or manual placement) so a creature never freezes floating/sunk.
                if !held_now
                    && let Some((was, snapped)) = walker.capsule
                    && (snapped.z - was.z).abs() > 1e-3
                    && snapshot.at.translation.distance(was.glam()) <= 1e-2
                    && !entry
                        .creature
                        .and_then(|e| writers.places.get(e).ok())
                        .is_some_and(|p| p.placement.manual)
                {
                    walker.capsule = None;
                    entry.leave(&mut writers.places, &mut writers.transforms, Some(snapped.glam()), None);
                }
                continue;
            }
            (next, is_moving_now, removed_move_dir)
        };

        // Phase 3: step the physics capsule / ground height and write the resulting feet position back before the next
        // walker reads the world.
        let feet = match (ground, entry.object) {
            // Its controller (0x006B1ED0's capsule, by its appearance and whether it is in the active party): walls,
            // placeables and the other creatures stop it or turn it along them, and its place is the capsule's.
            (Some(ground), Some(object)) => {
                let view = WalkControllerView {
                    objects,
                    parts: &readers.parts,
                    places: &writers.places,
                    creatures: &writers.creatures,
                    party,
                    has_party,
                };
                let state = view.state(object);
                let area = state.place.map_or(OBJECT_INVALID, |p| p.area);
                let appearance = state.model.map_or(0, |m| m.appearance);
                let input = StepInput {
                    ground,
                    grid: Some(grid),
                    tables,
                    at: snapshot.at.translation,
                    next,
                    dt: snapshot.gated_dt,
                    ground_normal: snapshot.ground_normal,
                    manual: state.place.is_some_and(|p| p.placement.manual),
                    in_area: state.object.is_some_and(|o| o.kind == ObjectType::Creature)
                        && state.in_area
                        && state.model.is_some(),
                    stands: state.controller_stands(tables),
                    has_controller: state.has_controller(tables),
                    // The capsule as its own move steps it: one held short keeps the creature at its own height's
                    // place (`CCCreature::SyncPositionFromController` 0x006B2220's half of what the height lacks).
                    capsule: state.controller_for_move(tables),
                    mover_feet: state.place.map_or(CoreVec3::ZERO, |p| p.position),
                    radius: paragon_core::game::combat::attack::reach::per_space_of(tables, appearance),
                    lift: paragon_core::world::creature::appearance::creature_height(state.creature),
                    clearance: readers
                        .area_grids
                        .as_deref()
                        .map_or(NO_GRID_CLEARANCE, |g| g.clearance(area)),
                    move_direction: is_moving_now.then(|| snapshot.prev_move_dir.unwrap_or_default()),
                };
                let Ok((mut walker, ..)) = writers.walkers.get_mut(entry.entity) else {
                    continue;
                };
                let scenes = readers.scenes.as_deref();
                let area_creatures = scenes.map_or(&[][..], |s| s.of(area));
                let landing = step_and_land(
                    &input,
                    state.place,
                    walker.bypass_change_detection(),
                    &mut obstacles,
                    |out| {
                        let toward = next.core();
                        for &id in area_creatures {
                            if id == object {
                                continue;
                            }
                            let Some(other_entity) = objects.entity(id) else {
                                continue;
                            };
                            let Ok(other_place) = writers.places.get(other_entity) else {
                                continue;
                            };
                            if other_place.area != area {
                                continue;
                            }
                            let feet = other_place.position;
                            if (feet.x - toward.x).hypot(feet.y - toward.y) > OBSTACLE_REACH {
                                continue;
                            }
                            let Ok((Some(other_creature), _)) = writers.creatures.get(other_entity) else {
                                continue;
                            };
                            let other_model = readers.parts.get(other_entity).ok().and_then(|(_, m, ..)| m);
                            if !capsule_included(&other_creature.controller, other_model) {
                                continue;
                            }
                            let other_state = view.state(id);
                            if !other_state.controller_stands(tables) {
                                continue;
                            }
                            out.push((feet, other_state.controller(tables)));
                        }
                    },
                    || {
                        area_creatures.iter().copied().filter_map(|id| {
                            if id == object {
                                return None;
                            }
                            let other_entity = objects.entity(id)?;
                            let other_place = writers.places.get(other_entity).ok()?;
                            if other_place.area != area {
                                return None;
                            }
                            let other_state = view.state(id);
                            other_state.has_controller(tables).then(|| placement::Placed {
                                controller: other_state.controller(tables),
                                feet: other_place.position,
                            })
                        })
                    },
                );
                // The airborne step's snap, where its search moved the creature, leaves its capsule small
                // (`CCCreature::SnapToGround` 0x006B1790 after its own SetPosition of the spot,
                // 0x006B1902..0x006B1977); `UpdateControllerExtents` (0x006B11D0) grows it back where it now stands.
                if landing.rescued {
                    let own = view.state(object).controller_wanted(tables);
                    if let Some(entity) = entry.creature
                        && let Ok((Some(mut creature), _)) = writers.creatures.get_mut(entity)
                    {
                        shrink_rescued_capsule(&mut creature, landing, own);
                    }
                }
                landing.at.glam()
            }
            // A walker outside the script world (a level shown alone) takes the ray.
            (Some(g), None) => next.extend(g.walk_height(snapshot.at.translation.to_array(), [next.x, next.y])),
            (None, _) => {
                let (row, column) = grid.cell_of(next.core());
                next.extend(grid.height(row, column))
            }
        };

        // The controller's move direction (+0x80, creature+0xAB0), which the snap's NearestFree search negates: the
        // step just taken, kept when the creature did not move.
        let stepped = (feet - snapshot.at.translation).truncate();
        entry.leave(&mut writers.places, &mut writers.transforms, Some(feet), None);
        if let Some(creature) = entry.creature
            && stepped.length_squared() > 1e-10
        {
            let dir = stepped.core();
            if !removed_move_dir && let Ok((_, Some(mut existing))) = writers.creatures.get_mut(creature) {
                if existing.0 != dir {
                    existing.0 = dir;
                }
            } else {
                commands.entity(creature).insert(MoveDirection(dir));
            }
        }
    }
}

/// The walk's own application of what the snap does to a capsule once its search has moved the creature (the exe's
/// 0x006B1902..0x006B1977, core's [`placement::Landing::extents_after`]): the extents that had reached the creature's
/// `own` are held small, for the creature's next client update to grow back. The walk steps the capsule itself, so the
/// airborne branch's landing (`step_and_land`) comes back to it rather than passing through core's placements.
fn shrink_rescued_capsule(creature: &mut CreatureData, landing: placement::Landing, own: placement::Controller) {
    if let Some(shrunk) = landing.extents_after(own, creature.controller.extents) {
        creature.controller.extents = Some(shrunk);
    }
}

struct WalkControllerView<'a, 'w, 's> {
    objects: &'a Objects,
    parts: &'a Query<'w, 's, WalkParts>,
    places: &'a Query<'w, 's, &'static mut Place>,
    creatures: &'a Query<'w, 's, CreatureMut>,
    party: Option<&'a PartyData>,
    has_party: bool,
}

impl<'a> WalkControllerView<'a, '_, '_> {
    fn state(&self, id: u32) -> ControllerState<'a> {
        let entity = self.objects.entity(id);
        let part = entity.and_then(|e| self.parts.get(e).ok());
        let place = entity.and_then(|e| self.places.get(e).ok());
        let creature = entity.and_then(|e| self.creatures.get(e).ok()).and_then(|(c, _)| c);
        let in_area = place.is_some_and(|p| {
            self.objects
                .entity(p.area)
                .and_then(|e| self.parts.get(e).ok())
                .is_some_and(|(o, ..)| o.kind == ObjectType::Area)
        });
        ControllerState {
            object: part.map(|(o, ..)| o),
            place,
            model: part.and_then(|(_, m, ..)| m),
            creature,
            properties: part.and_then(|(_, _, p, ..)| p),
            activity: part.and_then(|(_, _, _, a, ..)| a),
            effects: part.and_then(|(_, _, _, _, e, ..)| e).map(|e| &e.0),
            script_state: part.and_then(|(_, _, _, _, _, s, ..)| s),
            movement_enabled: part.is_none_or(|p| !p.6),
            in_area,
            active_party: self.has_party && self.party.is_some_and(|p| p.membership.active().contains(&id)),
            dying: part.is_some_and(|p| p.9),
        }
    }
}

struct ControllerContext<'a> {
    install: Option<&'a Install>,
    entity: Entity,
    performer: Option<&'a crate::scripting::performer::Performer>,
    tree: Option<&'a ClipTree>,
    snapshot: &'a WalkSnapshot,
    aim: &'a dyn Fn(CoreVec3) -> Option<CoreVec3>,
    record: Option<&'a paragon_core::ai::movement::root_motion::Record>,
}

struct WalkerBody<'a> {
    root: &'a mut RecordView,
    walker: &'a mut Walker,
    player: Option<&'a mut AnimationPlayer>,
    transitions: Option<&'a mut ClipSet>,
    rows: Option<&'a mut PlayingRows>,
}

/// Run core's controller against the pre-read snapshot, updating animation state and queueing root-motion commands.
fn run_controller_update(
    commands: &mut Commands,
    motions: &mut ClipMotions,
    ctx: ControllerContext<'_>,
    body: WalkerBody<'_>,
) -> (Updated, Vec2) {
    let ControllerContext {
        install,
        entity,
        performer,
        tree,
        snapshot,
        aim,
        record,
    } = ctx;
    let WalkerBody {
        root,
        walker,
        player,
        transitions,
        rows,
    } = body;
    // The controller's time is whole milliseconds, the fraction lost (`CCCreature::UpdateMovement` 0x006BB890,
    // 0x006BB8B0: `ftol(dt x 1000)`): its speed, its turn and its lean take this and no other.
    let ms = controller_ms(snapshot.gated_dt);
    // The combat flag (+0xF9, set with the combat trees): with a move target the strafe leaves play.
    let in_combat = performer.is_some_and(crate::scripting::performer::Performer::in_combat);
    let strafe = walker.strafe.filter(|_| in_combat && walker.move_target.is_some());
    let Walker {
        controller,
        walk,
        pause,
        run,
        run_lean,
        strafe: strafe_clips,
    } = walker;
    let mut animation = WalkerAnimation {
        commands,
        entity,
        at: snapshot.at,
        install,
        tree,
        performer,
        motions,
        player,
        transitions,
        rows,
        root,
        record,
        clips: MoveClips {
            walk: walk.or_else(|| performer.and_then(|p| p.walk.map(|(n, _)| n))),
            run: run.or_else(|| performer.and_then(|p| p.run.map(|(n, _)| n))),
            pause: pause.or_else(|| performer.map(|p| p.pause)),
            run_lean: *run_lean,
        },
        strafe_clips: *strafe_clips,
        strafe,
        in_combat,
        run: controller.running && run.is_some(),
    };
    let mut step = Frame {
        ms,
        position: snapshot.at.translation.core(),
        orientation: controller.orientation,
        ground_normal: snapshot.ground_normal.map_or(CoreVec3::Z, CoreVec3::from_array),
        pace: snapshot.pace,
        in_combat,
        drawn: snapshot.drawn,
        aim,
    };
    let updated = controller.update(&mut step, Some(&mut animation));
    (updated, step.position.xy().glam())
}

#[cfg(test)]
mod tests {
    use super::{Place, WalkEntry, walk, yaw_rotation};
    use crate::movement::transition::ClipMotions;
    use crate::scripting::objects::spawn_drawing;
    use crate::world::level::Walker;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::*;
    use paragon_core::ai::movement::Motion;
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::game::combat::CreatureData;
    use paragon_core::game::performing::DIE;
    use paragon_core::math::Vec3 as CoreVec3;
    use paragon_core::world::state::movement_controller::{MoveDirection, Moving};
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::object_table::Objects;

    struct NoPlaceableTypes;
    impl paragon_core::world::objects::walk_patch::PlaceableTypes for NoPlaceableTypes {
        fn walk_patches(
            &self,
            _appearance: i32,
        ) -> Option<std::sync::Arc<Vec<paragon_core::ai::pathfinding::patch_stamp::WalkPatch>>> {
            None
        }
        fn removed_when_dead(&self, _appearance: i32) -> bool {
            false
        }
    }

    #[test]
    fn leave_preserves_standalone_transform_change_tick_when_unchanged() {
        let mut world = World::new();
        let translation = Vec3::new(1.0, 2.0, 3.0);
        let entity = world
            .spawn(Transform::from_translation(translation).with_rotation(yaw_rotation(CoreVec3::Y)))
            .id();
        let entry = WalkEntry {
            entity,
            object: None,
            creature: None,
            holder: entity,
        };
        world.clear_trackers();
        world
            .run_system_once(
                move |mut places: Query<&mut Place>, mut transforms: Query<&mut Transform>| {
                    let tick = transforms.get_mut(entity).unwrap().last_changed();
                    entry.leave(&mut places, &mut transforms, Some(translation), Some(CoreVec3::Y));
                    assert_eq!(transforms.get_mut(entity).unwrap().last_changed(), tick);
                    entry.leave(
                        &mut places,
                        &mut transforms,
                        Some(translation + Vec3::X),
                        Some(CoreVec3::Y),
                    );
                    assert_ne!(transforms.get_mut(entity).unwrap().last_changed(), tick);
                },
            )
            .unwrap();
    }

    #[test]
    fn named_walker_never_writes_the_drawing_and_only_dirties_a_changed_place() {
        let mut world = World::new();
        let entity = world.spawn(Transform::IDENTITY).id();
        let creature = world.spawn(Place::new(1, CoreVec3::ZERO)).id();
        world.clear_trackers();
        world
            .run_system_once(
                move |mut places: Query<&mut Place>, mut transforms: Query<&mut Transform>| {
                    let tick = places.get_mut(creature).unwrap().last_changed();
                    let drawn = transforms.get_mut(entity).unwrap().last_changed();
                    let mut entry = WalkEntry {
                        entity,
                        object: Some(7),
                        creature: None,
                        holder: entity,
                    };
                    entry.leave(&mut places, &mut transforms, Some(Vec3::X), Some(CoreVec3::X));
                    assert_eq!(*transforms.get(entity).unwrap(), Transform::IDENTITY);
                    entry.creature = Some(creature);
                    entry.leave(&mut places, &mut transforms, Some(Vec3::ZERO), Some(CoreVec3::Y));
                    assert_eq!(places.get_mut(creature).unwrap().last_changed(), tick);
                    entry.leave(&mut places, &mut transforms, Some(Vec3::X), Some(CoreVec3::X));
                    assert_ne!(places.get_mut(creature).unwrap().last_changed(), tick);
                    assert_eq!(places.get(creature).unwrap().position, CoreVec3::X);
                    assert_eq!(transforms.get_mut(entity).unwrap().last_changed(), drawn);
                },
            )
            .unwrap();
    }

    #[test]
    fn later_walker_sweeps_against_the_first_walkers_new_place() {
        let follow = |leader_moves| {
            let mut rules = paragon_core::world::World::default();
            let area = rules.add(ObjectType::Area, "area", "", rules.module(), CoreVec3::ZERO);
            let lead = rules.add(ObjectType::Creature, "lead", "", area, CoreVec3::ZERO);
            let rear = rules.add(ObjectType::Creature, "rear", "", area, CoreVec3::ZERO);
            for id in [lead, rear] {
                rules.activity_mut(id).unwrap().active = true;
                rules.creature_mut(id).unwrap().controller.included = Some(true);
            }
            let capsule = super::placement::controller_of(&rules, &paragon_core::game::NoTables, lead);
            let gap = 2.0 * capsule.radius + 0.2;
            rules.place_mut(lead).unwrap().position.y = gap;
            rules.set_walk_grid(
                area,
                paragon_core::ai::pathfinding::grid::WalkGrid::new(default()),
                std::sync::Arc::new(NoPlaceableTypes),
            );
            let mut world = World::new();
            rules.move_into(&mut world);
            let mut time = Time::<()>::default();
            time.advance_by(std::time::Duration::from_millis(100));
            world.insert_resource(time);
            world.insert_resource(super::Ground::test_slope(0.0));
            world.insert_resource(crate::world::level::ShownArea(Some(area)));
            world.init_resource::<ClipMotions>();
            // Reverse drawing order so the lower object ID has to go first.
            for id in [rear, lead] {
                let mut walker = Walker::default();
                if id == rear || leader_moves {
                    walker.path = vec![CoreVec3::ZERO, CoreVec3::new(0.0, 8.0, 0.0)];
                    walker.next = 1;
                    walker.speed = 5.0;
                    walker.motion = Motion::Moving;
                }
                spawn_drawing(&mut world, id, (walker, Transform::IDENTITY));
            }
            world.run_system_once(walk).unwrap();
            let rules = paragon_core::world::World::from_ecs_mut(&mut world);
            (
                rules.place(lead).unwrap().position.y - gap,
                rules.place(rear).unwrap().position.y,
            )
        };
        let (still, blocked) = follow(false);
        let (advanced, free) = follow(true);
        assert_eq!(still, 0.0);
        assert!(
            advanced > 0.0 && free > blocked,
            "leader {advanced}, follower {free}, blocked {blocked}"
        );
    }

    /// `CCCreature::UpdateMovement` (0x006BB890) places a moving creature by its controller unless a root-motion clip
    /// holds it (`IsRootMotionClipHeld` 0x00695670, tested at 0x006BBA22): a root motion running with no clip (a
    /// lunge's, the run-without-a-clip byte) does not keep the controller from placing it.
    #[test]
    fn a_clipless_root_motion_leaves_the_controller_to_place_a_walker() {
        use paragon_core::ai::movement::root_motion::Record;
        let mut rules = paragon_core::world::World::default();
        let area = rules.add(ObjectType::Area, "area", "", rules.module(), CoreVec3::ZERO);
        let id = rules.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
        rules.activity_mut(id).unwrap().active = true;
        let lunge = Record::lunge(CoreVec3::ZERO, CoreVec3::Y, CoreVec3::X, 1000, 1.0);
        assert!(
            lunge.runs() && !lunge.is_root_motion_clip_held(),
            "fixture: a clipless root motion"
        );
        rules.creature_mut(id).unwrap().root_motion = lunge;
        rules.set_walk_grid(
            area,
            paragon_core::ai::pathfinding::grid::WalkGrid::new(default()),
            std::sync::Arc::new(NoPlaceableTypes),
        );
        let mut world = World::new();
        rules.move_into(&mut world);
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        world.insert_resource(time);
        world.insert_resource(super::Ground::test_slope(0.0));
        world.insert_resource(crate::world::level::ShownArea(Some(area)));
        world.init_resource::<ClipMotions>();
        let walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                path: vec![CoreVec3::ZERO, CoreVec3::new(0.0, 8.0, 0.0)],
                next: 1,
                speed: 5.0,
                motion: Motion::Moving,
                ..Default::default()
            },
            ..Default::default()
        };
        spawn_drawing(&mut world, id, (walker, Transform::IDENTITY));
        world.run_system_once(walk).unwrap();
        let rules = paragon_core::world::World::from_ecs_mut(&mut world);
        assert!(rules.place(id).unwrap().position.y > 0.0, "the walker was not placed");
    }

    /// While a walking creature's capsule is held shorter than its own, the walk shall leave the creature standing
    /// where its whole capsule leaves it. [CCCreature::SyncPositionFromController 0x006B2220: the controller's z less
    /// +0x784, plus half of what the capsule's height lacks, 0x006B2258..0x006B229E]
    #[test]
    fn a_walker_whose_capsule_is_held_short_stands_where_its_whole_capsule_would() {
        use paragon_core::world::creature::records::Extents;
        // Fixture: how far over the floor the walker starts, so a z read back from its landed capsule shows.
        const START_Z: f32 = 0.25;
        // Fixture: the share of its own height the held capsule has.
        const HELD_SHARE: f32 = 0.25;
        let walked = |held: bool| {
            let start = CoreVec3::new(0.0, 0.0, START_Z);
            let mut rules = paragon_core::world::World::default();
            let area = rules.add(ObjectType::Area, "area", "", rules.module(), CoreVec3::ZERO);
            let id = rules.add(ObjectType::Creature, "c", "", area, start);
            rules.activity_mut(id).unwrap().active = true;
            let own = super::placement::controller_wanted(&rules, &paragon_core::game::NoTables, id);
            let lack = own.height * (1.0 - HELD_SHARE) * 0.5;
            if held {
                rules.creature_mut(id).unwrap().controller.extents = Some(Extents {
                    radius: own.radius,
                    height: own.height * HELD_SHARE,
                });
            }
            rules.set_walk_grid(
                area,
                paragon_core::ai::pathfinding::grid::WalkGrid::new(default()),
                std::sync::Arc::new(NoPlaceableTypes),
            );
            let mut world = World::new();
            rules.move_into(&mut world);
            let mut time = Time::<()>::default();
            time.advance_by(std::time::Duration::from_millis(100));
            world.insert_resource(time);
            world.insert_resource(super::Ground::test_slope(0.0));
            world.insert_resource(crate::world::level::ShownArea(Some(area)));
            world.init_resource::<ClipMotions>();
            let walker = Walker {
                controller: paragon_core::ai::movement::movement_controller::MovementController {
                    path: vec![start, CoreVec3::new(0.0, 8.0, START_Z)],
                    next: 1,
                    speed: 5.0,
                    motion: Motion::Moving,
                    ..Default::default()
                },
                ..Default::default()
            };
            spawn_drawing(&mut world, id, (walker, Transform::IDENTITY));
            world.run_system_once(walk).unwrap();
            let rules = paragon_core::world::World::from_ecs_mut(&mut world);
            (rules.place(id).unwrap().position, lack)
        };
        let (whole, lack) = walked(false);
        assert!(
            whole.y > 0.0,
            "fixture: the walker was placed by its controller: {whole:?}"
        );
        assert!(
            (whole.z - START_Z).abs() > 0.01,
            "fixture: its z is its landed capsule's: {whole:?}"
        );
        assert!(lack > 0.05, "fixture: the held capsule lacks height: {lack}");
        let (held, _) = walked(true);
        assert!((held.z - whole.z).abs() < 0.01, "held short {held:?}, whole {whole:?}");
    }

    /// When the snap's search has moved a walker, the walk shall set small each extent of its capsule that had reached
    /// the creature's own; where the search moved nothing, the walk shall leave the capsule as it is.
    /// [CCCreature::SnapToGround 0x006B1790: the radius and height set to 0.01 where +0x77C and +0x780 are -1,
    /// 0x006B1902..0x006B1977, which the `JZ` at 0x006B18E7 passes where the search answered 0]
    #[test]
    fn a_walker_the_snaps_search_moved_has_its_capsule_set_small() {
        use paragon_core::world::creature::records::Extents;
        use paragon_core::world::placement::Landing;
        /// The extent the snap sets a rescued capsule's to (the 0.01 of its `SetRadius` and `SetHeight`).
        const SMALL: f32 = 0.01;
        let mut rules = paragon_core::world::World::default();
        let area = rules.add(ObjectType::Area, "area", "", rules.module(), CoreVec3::ZERO);
        let id = rules.add(ObjectType::Creature, "c", "", area, CoreVec3::ZERO);
        let own = super::placement::controller_wanted(&rules, &paragon_core::game::NoTables, id);
        let whole = Extents {
            radius: own.radius,
            height: own.height,
        };
        let mut landed = |rescued| {
            let creature = rules.creature_mut(id).unwrap();
            creature.controller.extents = Some(whole);
            let landing = Landing {
                at: CoreVec3::ZERO,
                rescued,
            };
            super::shrink_rescued_capsule(creature, landing, own);
            creature.controller.extents
        };
        assert_eq!(
            landed(true),
            Some(Extents {
                radius: SMALL,
                height: SMALL
            })
        );
        assert_eq!(landed(false), Some(whole));
    }

    #[test]
    fn standing_turn_samples_ground_before_controller_displacement() {
        use paragon_core::ai::pathfinding::grid::{Grid, WalkGrid};
        for (degrees, expected) in [(0.0_f32, 0.0), (70.0, 1.0 / 6.0)] {
            let ground = super::Ground::test_slope(degrees.to_radians());
            let normal = ground.ground_height([0.0; 3]).unwrap().normal;
            assert!((normal[2] - degrees.to_radians().cos()).abs() < 1e-4);

            let mut made = paragon_core::world::World::default();
            let area = made.add(ObjectType::Area, "area", "", made.module(), CoreVec3::ZERO);
            let id = made.add(ObjectType::Creature, "walker", "", area, CoreVec3::ZERO);
            made.activity_mut(id).unwrap().active = true;
            made.place_mut(id).unwrap().orientation = CoreVec3::Y;
            made.creature_mut(id).unwrap().facing_asked = Some(CoreVec3::from_angle(10.0));
            assert!(paragon_core::world::placement::controller_stands(
                &made,
                &paragon_core::game::NoTables,
                id
            ));
            let grid = WalkGrid::new(Grid {
                columns: 2,
                rows: 2,
                cell_size: 1.0,
                cells: vec![0; 4],
                heights: vec![0; 4],
                sounds: vec![0; 4],
                ..Default::default()
            });
            made.set_walk_grid(area, grid, std::sync::Arc::new(NoPlaceableTypes));

            let mut app = App::new();
            made.move_into(app.world_mut());
            let mut time = Time::<()>::default();
            time.advance_by(std::time::Duration::from_secs_f32(1.0 / 30.0));
            app.insert_resource(time);
            app.insert_resource(ground);
            app.insert_resource(crate::world::level::ShownArea(Some(area)));
            app.init_resource::<ClipMotions>();
            app.add_systems(Update, walk);
            let drawing = spawn_drawing(app.world_mut(), id, (Walker::default(), Transform::IDENTITY));
            app.update();
            let walker = app.world().get::<Walker>(drawing).unwrap();
            assert_ne!(walker.orientation, CoreVec3::Y);
            assert!(
                (walker.slide.0 - expected).abs() < 1e-5,
                "slope {degrees}, slide {}",
                walker.slide.0
            );
        }
    }

    /// A dead creature must not be stepped by `walk`: any stale `facing_asked` and `Moving`/`MoveDirection` are
    /// cleared while its orientation, motion state, and `DIE` row remain untouched.
    #[test]
    fn walk_skips_dead_creatures_and_preserves_death_row() {
        let mut made = paragon_core::world::World::default();
        let area = made.place(made.hero()).unwrap().area;
        let spider = made.add(ObjectType::Creature, "spider", "", area, CoreVec3::ZERO);
        paragon_core::world::objects::script_commands::set_health(
            &mut paragon_core::scripting::delivery::functions(&mut made).game,
            spider,
            0,
        );
        assert!(made.creature_dead(spider));
        made.creature_mut(spider).unwrap().facing_asked = Some(CoreVec3::X);

        let mut app = App::new();
        made.move_into(app.world_mut());
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(33));
        app.insert_resource(time);
        app.init_resource::<ClipMotions>();
        app.add_systems(Update, walk);

        let creature_entity = app.world().resource::<Objects>().entity(spider).unwrap();
        let mut rows = PlayingRows::default();
        rows.play(DIE, None);
        app.world_mut()
            .entity_mut(creature_entity)
            .insert((Moving, MoveDirection(paragon_core::math::Vec2::X), rows));

        let walker = Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                facing_asked: Some(CoreVec3::X),
                ..Default::default()
            },
            ..Default::default()
        };
        let drawing = spawn_drawing(app.world_mut(), spider, (walker, Transform::IDENTITY));

        let grid = paragon_core::ai::pathfinding::grid::WalkGrid::new(Default::default());
        paragon_core::world::World::from_ecs_mut(app.world_mut()).set_walk_grid(
            area,
            grid,
            std::sync::Arc::new(NoPlaceableTypes),
        );
        app.insert_resource(crate::world::level::ShownArea(Some(area)));
        app.update();

        assert_eq!(app.world().get::<PlayingRows>(creature_entity).unwrap().current(), DIE);
        assert!(app.world().get::<Moving>(creature_entity).is_none());
        assert!(app.world().get::<MoveDirection>(creature_entity).is_none());
        assert_eq!(
            app.world().get::<CreatureData>(creature_entity).unwrap().facing_asked,
            None
        );
        let walker = app.world().get::<Walker>(drawing).unwrap();
        assert_eq!(walker.facing_asked, None);
        assert_eq!(walker.motion, Motion::Idle);
    }
}
