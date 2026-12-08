//! Gather walkers and step their controllers in movement order.

use super::animation::WalkerAnimation;
use super::{CapsuleStep, controller_move, leave};
use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::RecordView;
use crate::movement::ground::Ground;
use crate::movement::transition::ClipMotions;
use crate::movement::walk::start_stop::MoveClips;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::{Naming, named_in};
use crate::vector::{ToCore, ToGlam, yaw_rotation};
use crate::world::level::{ClipTree, Install, Walker};
use bevy::ecs::system::{Deferred, SystemBuffer, SystemMeta};
use bevy::ecs::world::{CommandQueue, DeferredWorld};
use bevy::prelude::*;
use paragon_core::ai::movement::frame_step::Frame;
use paragon_core::ai::movement::frame_update::Updated;
use paragon_core::ai::movement::{Motion, controller_ms, obstacles};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::game::Data;
use paragon_core::world::placement;
use paragon_core::world::state::movement_controller::{MoveDirection, MovementOff, Moving};
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::timer::WorldClock;

/// The walkers' drawings, in movement order. Cutscene actors move by their tracks.
type DrawnWalker = (Entity, Naming);
type WalkFilter = (
    With<Walker>,
    With<Transform>,
    Without<crate::conversation::cutscene::Acting>,
);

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
///   creatures, its z the floor the capsule stands on; the grid's height only where the level has no collision; a
///   creature standing with no move or turn is not moved, its z kept (#177); a clip's root motion places it while it
///   holds;
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's (0x006BB9CA), which the
///   held world does not run (`World::update_held`); a cut's actors move by its tracks.
///
/// The place and facing are the rules' (the creature's +0x120 and +0x130, read into the controller's frame and written
/// back by the update, [`leave`]); the drawing follows them (scripting/performer/places.rs `draw_places`), and nothing
/// is read back from it. A walker with no creature (a level shown alone) has its drawing's.
///
/// The controller can ask core for a melee-ring strike point at several positions during one update. Its body is
/// borrowed across those queries and each step sees the places the previous walkers left.
pub(in crate::movement::walk) fn walk(
    walkers: Query<DrawnWalker, WalkFilter>,
    ids: Query<&ObjectId>,
    objects: Option<Res<Objects>>,
    clock: Option<Res<WorldClock>>,
    time: Option<Res<Time>>,
    ground: Option<Res<Ground>>,
    install: Option<Res<Install>>,
    mut pass: Deferred<WalkPass>,
) {
    let (Some(objects), Some(clock), Some(time)) = (objects, clock, time) else {
        return;
    };
    if clock.world_held() || walkers.is_empty() {
        return;
    }
    let Some(grid) = crate::movement::walk::current() else {
        return;
    };
    pass.frame = Some(WalkInputs {
        dt: time.delta_secs(),
        grid,
        ground: ground.as_deref().and_then(Ground::walk).cloned(),
        install: install.as_deref().cloned(),
    });
    pass.bodies.extend(walkers.iter().map(|(entity, naming)| {
        let object = named_in(&ids, naming);
        WalkEntry {
            entity,
            object,
            creature: object.and_then(|id| objects.entity(id)),
            holder: crate::creature::clipset::rows_holder(entity, naming.0),
        }
    }));
}

#[derive(Default)]
pub(in crate::movement::walk) struct WalkPass {
    frame: Option<WalkInputs>,
    bodies: Vec<WalkEntry>,
    scratch_walker: Walker,
    scratch_player: AnimationPlayer,
    scratch_transitions: ClipSet,
    scratch_rows: PlayingRows,
    commands: CommandQueue,
}

struct WalkInputs {
    dt: f32,
    grid: std::sync::Arc<paragon_core::ai::pathfinding::grid::WalkGrid>,
    ground: Option<Ground>,
    install: Option<Install>,
}

impl SystemBuffer for WalkPass {
    fn apply(&mut self, _: &SystemMeta, world: &mut World) {
        self.step(world);
    }

    fn queue(&mut self, _: &SystemMeta, mut world: DeferredWorld) {
        if self.frame.is_some() {
            let mut pass = std::mem::take(self);
            world.commands().queue(move |world: &mut World| pass.step(world));
        }
    }
}

impl WalkPass {
    // Keep the place writes ordered with the controller reads so each sweep and aim sees where earlier walkers landed.
    fn step(&mut self, world: &mut World) {
        let Some(input) = self.frame.take() else {
            return;
        };
        let Self {
            bodies,
            scratch_walker,
            scratch_player,
            scratch_transitions,
            scratch_rows,
            commands: queue,
            ..
        } = self;
        let data = InstallData::of(input.install.as_ref().map(|i| &*i.0));
        let frame = WalkFrame {
            dt: input.dt,
            grid: &input.grid,
            ground: input.ground.as_ref(),
            install: input.install.as_ref(),
            data: data.as_ref(),
            // Each move writes Place before the next sweep reads it.
            position_overrides: std::collections::HashMap::new(),
        };
        world.try_resource_scope(|world, mut motions: Mut<ClipMotions>| {
            for entry in bodies.drain(..) {
                let Some(mut at) = world.get::<Transform>(entry.entity).copied() else {
                    continue;
                };
                // The creature as the rules have it: `CCCreature::UpdateMovement` (0x006BB890) reads its +0x120 and
                // +0x130 into the controller's frame, so its controller turns from its orientation vector as the rules
                // last left it (a script's facing, a jump's). A walker with no creature (a level shown alone) stands
                // where it is drawn.
                let mut began_facing = None;
                if let Some(place) = entry.creature.and_then(|e| world.get::<Place>(e)) {
                    at.translation = place.position.glam();
                    at.rotation = yaw_rotation(place.orientation);
                    began_facing = Some(place.orientation);
                }
                // `CCCreature::ThrottleUpdate` (0x006A5200): a throttled frame skips the movement controller (slot
                // 0x110 of slot 0x160), a passing one is given all the time since the last (creature/update_gate.rs).
                let gate = world.get::<crate::creature::update_gate::UpdateGate>(entry.entity);
                let Some(gated_dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame.dt) else {
                    if let Some(facing) = began_facing
                        && let Some(mut walker) = world.get_mut::<Walker>(entry.entity)
                    {
                        walker.bypass_change_detection().orientation = facing;
                    }
                    continue;
                };
                if !swap_body(world, entry.entity, scratch_walker) {
                    continue;
                }
                if let Some(facing) = began_facing {
                    scratch_walker.orientation = facing;
                }
                let has_player = swap_body(world, entry.entity, scratch_player);
                let has_transitions = swap_body(world, entry.entity, scratch_transitions);
                let has_rows = swap_body(world, entry.holder, scratch_rows);
                let walker = WalkerBody {
                    entity: entry.entity,
                    object: entry.object,
                    creature: entry.creature,
                    at,
                    began_facing,
                    gated_dt,
                    walker: scratch_walker,
                    player: has_player.then_some(scratch_player),
                    transitions: has_transitions.then_some(scratch_transitions),
                    rows: has_rows.then_some(scratch_rows),
                };
                walk_one(world, queue, &mut motions, &frame, walker);
                swap_body(world, entry.entity, scratch_walker);
                if has_player {
                    swap_body(world, entry.entity, scratch_player);
                }
                if has_transitions {
                    swap_body(world, entry.entity, scratch_transitions);
                }
                if has_rows {
                    swap_body(world, entry.holder, scratch_rows);
                }
            }
        });
        bodies.clear();
        queue.apply(world);
    }
}

struct WalkEntry {
    entity: Entity,
    object: Option<u32>,
    creature: Option<Entity>,
    holder: Entity,
}

fn swap_body<C: Component<Mutability = bevy::ecs::component::Mutable>>(
    world: &mut World,
    entity: Entity,
    scratch: &mut C,
) -> bool {
    let Some(mut slot) = world.get_mut::<C>(entity) else {
        return false;
    };
    std::mem::swap(slot.bypass_change_detection(), scratch);
    true
}

fn leave_walker(
    world: &mut World,
    entity: Entity,
    creature: Option<Entity>,
    object: Option<u32>,
    translation: Option<Vec3>,
    orientation: Option<CoreVec3>,
) {
    if let Some(creature) = creature {
        if let Some(place) = world.get_mut::<Place>(creature) {
            super::write_place(place, translation, orientation);
        }
    } else if object.is_none() {
        leave(world, entity, None, translation, orientation);
    }
}

/// What the walk's frame gives every walker: the creatures' frame time, the copy of the area's grid, the level's ground
/// and the install's tables.
struct WalkFrame<'a> {
    dt: f32,
    grid: &'a paragon_core::ai::pathfinding::grid::WalkGrid,
    ground: Option<&'a Ground>,
    install: Option<&'a Install>,
    data: Option<&'a crate::scripting::install_data::InstallData<'a>>,
    position_overrides: std::collections::HashMap<u32, CoreVec3>,
}

/// One walker as the walk holds it out of the world: its drawing, the creature it is, and its walker, player and clip
/// set.
struct WalkerBody<'b> {
    entity: Entity,
    object: Option<u32>,
    creature: Option<Entity>,
    at: Transform,
    began_facing: Option<CoreVec3>,
    gated_dt: f32,
    walker: &'b mut Walker,
    player: Option<&'b mut AnimationPlayer>,
    transitions: Option<&'b mut ClipSet>,
    rows: Option<&'b mut PlayingRows>,
}

/// One walker's frame of [`walk`]: its controller updated with the rules' world read, then its facing and place taken
/// from the answer, written to its drawing's transform and the rules' lists of movers.
fn walk_one(
    world: &mut World,
    queue: &mut CommandQueue,
    motions: &mut ClipMotions,
    frame: &WalkFrame,
    mut body: WalkerBody,
) {
    let WalkerBody {
        entity,
        object,
        creature,
        at,
        began_facing,
        gated_dt,
        ..
    } = body;
    // A script's facing ask (the facing apply 0x00655170 calls `MovementController::SetDesiredFacing` 0x00A638B0 inside
    // the script's call) is handed to the creature's controller, which makes the call once at this update's head.
    if let Some(mut c) = creature.and_then(|e| world.get_mut::<CreatureData>(e))
        && c.facing_asked.is_some()
    {
        body.walker.facing_asked = c.facing_asked.take();
    }
    let controlled_here = world.get::<crate::movement::follow::Controlled>(entity).is_some();
    let (updated, next, root, drawn) = update_controller(world, queue, motions, frame, at, gated_dt, &mut body);
    let walker = body.walker;
    let moving = updated.moving;

    // The controller's answer (0x00A644E0, called at 0x006BB9CA): its state as the update began not 0 (#177: a creature
    // with no move or turn keeps its z as placed or loaded), so a walk whose stop ended in this update answers it too.
    let controlled = updated.stepped;
    // `CCCreature::UpdateMovement` (0x006BB890) tells the camera rig of the controlled creature's walk: the controller
    // answering false (state 0 with its anim controller still active) clears the trail, answering true with path points
    // and not driven (+0xB24) starts its half second's countdown (camera trail, `paragon_core::camera::Trail`).
    if controlled_here {
        let arm = controlled && !walker.path.is_empty() && !walker.driven;
        let clear = !controlled && walker.anim.held().is_some();
        if (arm || clear)
            && let Some(mut camera) = world.get_resource_mut::<crate::camera::GameCamera>()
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
    // What the snap's search reads (`MovementController::IsMoving` 0x00A630E0, World::moving). A way given and not yet
    // stepped counts, as it does for `controlled`: the exe's state is set as the way is given.
    if let Some(entity) = creature {
        let mut creature = world.entity_mut(entity);
        if moving || walker.is_moving(!creature.contains::<MovementOff>(), drawn) {
            if !creature.contains::<Moving>() {
                creature.insert(Moving);
            }
        } else if creature.contains::<Moving>() || creature.contains::<MoveDirection>() {
            creature.remove::<(Moving, MoveDirection)>();
        }
    }

    // The creature takes the frame's facing after the update (`CCCreature::UpdateMovement` 0x006BB890). While a clip
    // holds it, the turn is handed to its root motion (used where the clip has no turn of its own).
    let held_now = root.runs() || updated.clip_began;
    let mut write_facing = false;
    if let Some(turned) = updated.turned {
        if updated.clip_began {
            // A clip begun this frame holds the creature from the next, its root motion begun at the facing the update
            // began with.
        } else if root.is_root_motion_clip_held() {
            // With a root-motion clip held (0x006BBA22) the controller's turn goes to the root motion where the clip
            // has no turn of its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A), the turn as an angle, the
            // shorter way.
            let degrees = paragon_core::math::angle::wrap_degrees(
                turned.to_angle() - walker.facing(),
                -paragon_core::math::angle::HALF_TURN,
                paragon_core::math::angle::HALF_TURN,
            );
            crate::creature::root_motion::with_record(&mut Commands::new(queue, world), entity, move |r| {
                r.turn_by(degrees);
            });
        } else {
            // None held (none, or a lunge's): the frame's facing is the creature's orientation (`SetOrientation`
            // 0x00694CE0, called at 0x006BBA45).
            walker.orientation = turned;
            write_facing = true;
        }
    } else if !moving
        && matches!(walker.motion, Motion::Idle | Motion::Moving)
        && !held_now
        && object.is_some()
        && creature.is_none_or(|e| {
            world
                .get::<paragon_core::conversation::dialog_participant::Frozen>(e)
                .is_none()
        })
    {
        // A facing set at once while it stands, or while its walk is done and the state not yet (an attacker's turn to
        // its target, attack.rs), is drawn too.
        write_facing = at.rotation.angle_between(yaw_rotation(walker.orientation)) > 1e-3;
    }
    // A turn the update made of the controller's orientation vector at once (a facing asked) is the creature's too
    // (`SetOrientation` 0x00694CE0 writes the frame's copy back), as the end of the world pass copied it before the
    // place was the rules' alone; a vector the update left as it was stays the rules' as they have it.
    if write_facing || began_facing.is_some_and(|began| began != walker.orientation) {
        leave_walker(world, entity, creature, object, None, Some(walker.orientation));
    }

    // The capsule moved to the frame's place (0x006B6880, at 0x006BBA39) where the controller answered and no clip
    // holds the creature: a clip's root motion places it then, not the controller (core's `Updated::places`).
    if !updated.places(held_now) {
        return;
    }
    let feet = match (frame.ground, object) {
        // Its controller (0x006B1ED0's capsule, by its appearance and whether it is in the active party): walls,
        // placeables and the other creatures stop it or turn it along them, and its place is the capsule's.
        (Some(ground), Some(object)) => {
            let data = frame.data.map(|data| data as &dyn Data);
            let tables = data.unwrap_or(&paragon_core::game::NoTables);
            let rules = RulesWorld::from_ecs(world);
            if placement::controller_stands(rules, tables, object) {
                let capsule = placement::controller_of(rules, tables, object);
                let others = obstacles(rules, tables, object, &frame.position_overrides, next.core());
                let manual = rules.place(object).is_some_and(|place| place.placement.manual);
                CapsuleStep {
                    ground,
                    capsule,
                    others: &others,
                    walker,
                    dt: gated_dt,
                }
                .move_to(at.translation, next, manual, |feet| {
                    // A dying creature can still stand in its capsule after it stops qualifying for a ground snap.
                    if !placement::has_controller(rules, tables, object) {
                        return feet;
                    }
                    let direction = rules
                        .moving(object)
                        .then(|| rules.move_direction(object).unwrap_or_default());
                    placement::snap_ground(
                        tables,
                        feet,
                        direction,
                        |ground| placement::placement_overlaps(rules, tables, object, ground),
                        || placement::safe_probe(rules, tables, object, false),
                    )
                })
            } else {
                // The legacy capsuleless branch applies an accepted walk line through core's placement API.
                controller_move(
                    ground,
                    RulesWorld::from_ecs_mut(world),
                    data,
                    object,
                    &frame.position_overrides,
                    at.translation,
                    next,
                    walker,
                    gated_dt,
                )
            }
        }
        // A walker outside the script world (a level shown alone) takes the ray.
        (Some(g), None) => next.extend(g.walk_height(at.translation.to_array(), [next.x, next.y])),
        (None, _) => {
            let (row, column) = frame.grid.cell_of(next.core());
            next.extend(frame.grid.height(row, column))
        }
    };
    // The controller's move direction (+0x80, creature+0xAB0), which the snap's NearestFree search negates: the step
    // just taken, kept when the creature did not move.
    let stepped = (feet - at.translation).truncate();
    leave_walker(world, entity, creature, object, Some(feet), None);
    if let Some(entity) = creature
        && stepped.length_squared() > 1e-10
    {
        let dir = stepped.core();
        if let Some(mut existing) = world.get_mut::<MoveDirection>(entity) {
            if existing.0 != dir {
                existing.0 = dir;
            }
        } else {
            world.entity_mut(entity).insert(MoveDirection(dir));
        }
    }
}

/// Run core's controller against the scene as it stands, collecting root-motion commands for the end of the walk.
fn update_controller(
    world: &World,
    queue: &mut CommandQueue,
    motions: &mut ClipMotions,
    frame: &WalkFrame,
    at: Transform,
    gated_dt: f32,
    body: &mut WalkerBody,
) -> (Updated, Vec2, RecordView, bool) {
    let WalkerBody {
        entity,
        object,
        walker,
        player,
        transitions,
        rows,
        ..
    } = body;
    let performer = world.get::<crate::scripting::performer::Performer>(*entity);
    let tree = world.get::<ClipTree>(*entity);
    let w = RulesWorld::from_ecs(world);
    // The controller's time is whole milliseconds, the fraction lost (`CCCreature::UpdateMovement` 0x006BB890,
    // 0x006BB8B0: `ftol(dt x 1000)`): its speed, its turn and its lean take this and no other.
    let ms = controller_ms(gated_dt);
    // The byte +0x74 (`CCCreature::SetVisible`) the controller's update tests for its anim controller.
    let drawn = object.is_some_and(|o| paragon_core::world::objects::scene::controller_drawn(w, o));
    // The combat flag (+0xF9, set with the combat trees): with a move target the strafe leaves play.
    let in_combat = performer.is_some_and(crate::scripting::performer::Performer::in_combat);
    let strafe = walker.strafe.filter(|_| in_combat && walker.move_target.is_some());
    // The speed wanted (`GetSpeed` 0x00A63120), core's: the apr_base column of the controller's flags, the follow's
    // catch-up and the movement rate effects. A walker with no script object has neither: its appearance's table
    // speed.
    let column = walker.speed_column(in_combat);
    let tables: &dyn Data = frame.data.map_or(&paragon_core::game::NoTables, |d| d);
    let pace = match *object {
        Some(o) => paragon_core::ai::movement::get_speed(w, tables, o, column),
        None => performer.map_or(paragon_core::ai::movement::GET_SPEED_PRESET, |p| {
            column.table_speed(tables, p.appearance_row)
        }),
    };
    // The ground's normal under a creature that may step this frame (the frame's +0x20, `RefreshGroundCache`).
    let ground_normal = if walker.is_walking() || walker.motion == Motion::Moving {
        frame
            .ground
            .and_then(|g| g.ground_height(at.translation.to_array()))
            .map_or(Vec3::Z, |hit| Vec3::from_array(hit.normal))
    } else {
        Vec3::Z
    };
    // The creature's root motion record as its movement update begins (`CCCreature::UpdateMovement` 0x006BB890
    // reads it through `IsRootMotionClipHeld` 0x00695670); a creature with no script object has none.
    let mut root = object
        .and_then(|o| w.creature(o))
        .map_or_else(RecordView::default, |c| RecordView::of(&c.root_motion));
    let Walker {
        controller,
        walk,
        pause,
        run,
        run_lean,
        strafe: strafe_clips,
    } = &mut **walker;
    let mut commands = Commands::new(queue, world);
    let mut animation = WalkerAnimation {
        commands: &mut commands,
        entity: *entity,
        at,
        install: frame.install,
        tree,
        performer,
        motions,
        player: player.as_deref_mut(),
        transitions: transitions.as_deref_mut(),
        rows: rows.as_deref_mut(),
        root: &mut root,
        clips: MoveClips {
            walk: *walk,
            run: *run,
            pause: *pause,
            run_lean: *run_lean,
        },
        strafe_clips: *strafe_clips,
        strafe,
        in_combat,
        run: controller.running && run.is_some(),
        // The combat tree's (the anim controller's combat byte +0x6C): its run is not the exploring tree's.
        combat: performer.is_some_and(|p| p.exploring.as_ref().and_then(|s| s.run).map(|(node, _)| node) != *run),
    };
    let move_target = controller.move_target;
    let aim = |from: CoreVec3| {
        move_target.map(|target| {
            paragon_core::ai::strafe::direction_to_target(from, paragon_core::ai::strafe::aim_point(w, target, from))
        })
    };
    let mut step = Frame {
        ms,
        position: at.translation.core(),
        orientation: controller.orientation,
        ground_normal: ground_normal.core(),
        pace,
        in_combat,
        drawn,
        aim: &aim,
    };
    let updated = controller.update(&mut step, Some(&mut animation));
    (updated, step.position.xy().glam(), root, drawn)
}
