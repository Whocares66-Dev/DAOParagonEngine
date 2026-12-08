//! A clip's root motion (#353): while a start, stop or turn clip plays with root motion, its `.gad`'s gob channels
//! place and turn the creature, not the movement controller (DAOLib #287 reads the file; dev/ANIMATION.md, the reading
//! of #351; paragon-agent-2's reading of the controller, movement/walk.rs).
//!
//! `ApplyRootMotion` (0x006A3150) puts the creature at its start place plus the clip's gob translation at the clip's
//! time, turned by the facing it started with and scaled (absolute, not a step), and its facing at the start's plus the
//! gob's turn, scaled. The clip's time runs at its play rate (dt x RootMotion +0x30 x +0x6C; a turn's rate is min(1.3,
//! length x 120 / angle)). It ends at the `.gad`'s own length (4009), or when the clip is stopped or its tree removed
//! (StopAnimation 0x00A606B0, 0x00A606E3). While it holds, the controller's facing change this frame turns the clip's
//! base (RootMotion +0x10/+0x20 through 0x00A65E60), but only for a clip with no turn of its own (0x006BBA83): in a
//! turn, or a start of 90 or 180 degrees, the clip's rotation is the turn (DAOLib dev/ANIMATION.md, d517ac9).
//!
//! A sync or effect victim's clip with a gob track moves it too (the knockdown's fall and get-up, a death): the clip's
//! placement (`ApplyAnimationPlacement` 0x007A3370, from `PlayClipTimed` 0x007A4D50) gives the root motion a target
//! place and yaw that `RootMotion::Update` (0x00A65ED0) lerps to over [`paragon_core::game::sync::end_ms`], and the
//! result goes through the movement controller's step (`ApplyRootMotion`'s vtable 0x11c,
//! `movement::walk::controller_move`), so walls stop it.
//!
//! The record is the creature's in core (`CreatureData::root_motion`, one a creature, never replaced): the movement
//! controller (movement/walk.rs) plays its clips into it with the scales it chooses from the clip's [`totals`] and
//! writes no position while it runs, and takes the creature back once it holds nothing (at the clip's end, or a reset).
//!
//! The rule is core's (`paragon_core::ai::movement::root_motion`, the exe's `RootMotion` with its quaternions); this is
//! the clip read from the install, the writes of the systems that hold the entity rather than the world
//! ([`with_record`]), and the system that steps the record's pose through the creature's capsule into the rules' place,
//! which the drawing follows.

use crate::movement::ground::Ground;
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::prelude::*;
use paragon_assets::{Gad, Index};
use paragon_core::ai::movement::root_motion::{Clip, GobClip, Pose, Record};
use paragon_core::ai::movement::{controller_ms, plain_placement};
use paragon_core::animation::sync_align::SyncRequest;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::WorldState;
use paragon_core::world::game::Data;
use paragon_core::world::state::timer::WorldClock;
use std::sync::{Arc, Mutex, OnceLock};

/// A clip's root motion as the controller needs it before the clip plays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GadTotals {
    /// Seconds.
    pub length: f32,
    /// The length of its end gob translation, metres.
    pub travel: f32,
    /// Its end turn, degrees (toward -x positive, as Quaternion::Yaw).
    pub end_yaw: f32,
}

/// A clip's `.gad` of the install (`<clip>.gad` beside `<clip>.ani`), read once a run; none for a clip without one.
pub fn gad(install: &Index, clip_file: &str) -> Option<Arc<Gad>> {
    type Cache = OnceLock<Mutex<std::collections::HashMap<String, Option<Arc<Gad>>>>>;
    static GADS: Cache = OnceLock::new();
    let stem = clip_file.strip_suffix(".ani").unwrap_or(clip_file).to_ascii_lowercase();
    let mut map = GADS.get_or_init(Default::default).lock().ok()?;
    map.entry(stem.clone())
        .or_insert_with(|| {
            let bytes = install.read(&format!("{stem}.gad")).ok()?;
            Gad::parse(&bytes)
                .map_err(|e| warn!("{stem}.gad: {e}"))
                .ok()
                .map(Arc::new)
        })
        .clone()
}

/// A clip's totals (the summary DAOLib's `SummaryOf` gives), where it moves the creature at all.
pub fn totals(install: &Index, clip_file: &str) -> Option<GadTotals> {
    let gad = gad(install, clip_file).filter(|g| g.has_gob_anim())?;
    Some(GadTotals {
        length: gad.length(),
        travel: Vec3::from_array(gad.travel()).length(),
        end_yaw: gad.yaw_degrees(),
    })
}

/// `MovementController::StopClipTravelLeft` (0x00A636B0) for a creature: the travel its transition clip has left, 0
/// where the controller has no anim controller, its `speed` (+0xE0) is not above 0 or there is no clip (the rule is
/// `paragon_core::ai::movement::stop_clip_travel_left`). `clip` is the clip's `.gad` (see [`gad`]) and `playhead` its
/// time in seconds: 0 for the clip the anim controller names by id (the stop chosen, `GetTransitionClipId` 0x00A69BA0),
/// the held clip's own time when the controller is stopping (state 3, `AnimBase` +0xBC ms of the clip at +0xC0), none
/// (`clip` None) otherwise. A `.gad` with no gob track gives 0.
pub fn stop_clip_travel_left(has_anim: bool, speed: f32, clip: Option<(&Gad, f32)>) -> f32 {
    paragon_core::ai::movement::stop_clip_travel_left(
        has_anim,
        speed,
        clip.map(|(gad, playhead)| {
            (
                CoreVec3::from_array(gad.travel()),
                gad.position_at(playhead).map(CoreVec3::from_array),
            )
        }),
    )
}

/// A clip's `.gad` as core's root motion reads it ([`GobClip`]): its length and its root's gob translation and
/// rotation.
#[derive(Clone)]
pub struct GadClip(pub Arc<Gad>);

impl GobClip for GadClip {
    fn length(&self) -> f32 {
        self.0.length()
    }

    fn translation_at(&self, seconds: f32) -> Option<CoreVec3> {
        self.0.position_at(seconds).map(CoreVec3::from_array)
    }

    fn rotation_at(&self, seconds: f32) -> Option<paragon_core::math::Quat> {
        self.0.orientation_at(seconds).map(paragon_core::math::Quat::from_array)
    }
}

/// A clip's `.gad` as a creature's record holds it.
pub fn record_clip(gad: Arc<Gad>) -> Clip {
    Clip(Arc::new(GadClip(gad)))
}

/// A write to the root motion record of the creature drawn as `entity`, made once the frame's commands are applied: for
/// the systems that hold the creature's entity and not the script world (a clip's play, a stop). A creature with no
/// script object has no record.
pub fn with_record(commands: &mut Commands, entity: Entity, write: impl FnOnce(&mut Record) + Send + 'static) {
    commands.queue(move |world: &mut World| write_record(world, entity, write));
}

/// A write to the root motion record of the creature drawn as `entity`, made now.
pub fn write_record(world: &mut World, entity: Entity, write: impl FnOnce(&mut Record)) {
    if !world.contains_resource::<WorldState>() {
        return;
    }
    let Some(draws) = world.get::<crate::scripting::Draws>(entity).copied() else {
        return;
    };
    if world
        .get::<paragon_core::world::state::object_table::ObjectId>(draws.0)
        .is_none()
    {
        return;
    }
    if let Some(mut creature) = world.get_mut::<CreatureData>(draws.0) {
        write(&mut creature.root_motion);
    }
}

/// A creature's record as a system that queues its writes ([`with_record`]) reads it within the frame: what the world
/// held when the system took it, kept up to date with the writes the system queued since.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RecordView {
    runs: bool,
    clip_held: bool,
    row: Option<i32>,
}

/// A transition clip played into a creature's record (`PlayTransition` 0x00A6A300: `RootMotion::Start` 0x00A65BD0 from
/// the play, then the controller's scales).
pub struct TransitionPlay {
    pub gad: Arc<Gad>,
    /// Its row, the clip's +0xC that a later `ClearTransition` and a stop by name compare with.
    pub row: i32,
    /// The creature's place and orientation vector as the play began.
    pub place: Vec3,
    pub orientation: CoreVec3,
    pub translation_scale: f32,
    pub yaw_scale: f32,
    pub rate: f32,
}

impl RecordView {
    pub fn of(record: &Record) -> Self {
        let clip_held = record.is_root_motion_clip_held();
        Self {
            runs: record.runs(),
            clip_held,
            row: record.clip_row().filter(|_| clip_held),
        }
    }

    /// Whether the record runs (`RootMotion::Update` 0x00A65ED0 has a clip or the no-clip byte to run on).
    pub fn runs(&self) -> bool {
        self.runs
    }

    /// `CCObject::IsRootMotionClipHeld` (0x00695670).
    pub fn is_root_motion_clip_held(&self) -> bool {
        self.clip_held
    }

    /// The row of the clip held, where its play named it.
    pub fn clip_row(&self) -> Option<i32> {
        self.row
    }

    /// A transition clip played into the record of the creature drawn as `entity` ([`TransitionPlay`]).
    pub fn play(&mut self, commands: &mut Commands, entity: Entity, play: TransitionPlay) {
        let TransitionPlay {
            gad,
            row,
            place,
            orientation,
            translation_scale,
            yaw_scale,
            rate,
        } = play;
        with_record(commands, entity, move |record| {
            record.play(Some(record_clip(gad)), place.core(), orientation, rate);
            record.set_scales(translation_scale, yaw_scale);
            record.name_row(row);
        });
        self.runs = true;
        self.clip_held = true;
        self.row = Some(row);
    }

    /// `RootMotion::Reset` (0x00A65CF0) queued for the creature drawn as `entity`: a clip held let go with its flags.
    pub fn reset(&mut self, commands: &mut Commands, entity: Entity) {
        if self.clip_held {
            reset_later(commands, entity);
            *self = Self::default();
        }
    }
}

/// `RootMotion::Reset` (0x00A65CF0) on the record of the creature drawn as `entity`: a clip held is let go with its
/// clock, its end time and its flags; a record holding none (a lunge's) is left as it is.
pub fn reset_later(commands: &mut Commands, entity: Entity) {
    with_record(commands, entity, Record::reset);
}

/// The root motion's frame in `Update`: the movement controller runs before it (its stop or turn begun or cut, its
/// facing change written), and the creature's place and facing are final after it. The body tilt (`UpdateBodyTilt`
/// 0x006A7AE0, after the movement in `RefreshIsInParty` 0x006BD4D0) runs after it.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct RootMotionSet;

/// What `RootMotion::Update` (0x00A65ED0, the call at 0x006A3298) gave this frame to a creature whose sync-align has a
/// rate, handed from [`apply`] to [`apply_sync`] by the creature's id: the place (its first out-parameter,
/// `[ESP+0x10]`) and the orientation vector (its second, `[ESP+0x90]`), each none where the update wrote none. The
/// reverse steps toward them (0x006A33C7-0x006A33F7, 0x006A3532-0x006A3574); a creature not here had no update that
/// frame, so its own place and orientation (the copies of +0x120 and +0x130 the update would have written over) stand.
#[derive(Resource, Default)]
struct SyncRootMotionOut(std::collections::HashMap<u32, (Option<Vec3>, Option<CoreVec3>)>);

pub struct RootMotionPlugin;

impl Plugin for RootMotionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SyncRootMotionOut>()
            .init_resource::<SteppedRecords>();
        // `UpdateMovement`'s (slot 0x110 of the client pass), so in the client pass as the controller is.
        // Then the drawings follow the places the movement and the root motion left (`draw_places`), before the client
        // pass's readers of a drawing after them: the tilt, the look-at and the movement sounds.
        app.add_systems(
            crate::scripting::world_pass::ClientPass,
            (
                step_records,
                apply.after(step_records),
                apply_sync.after(apply),
                crate::scripting::performer::places::draw_places.after(apply_sync),
            )
                .in_set(RootMotionSet),
        );
    }
}

/// The records stepped with component access, ready for placement through the capsule controller.
#[derive(Resource, Default)]
struct SteppedRecords {
    creatures: Vec<(Creature, Option<(f32, Pose, CoreVec3)>)>,
    install: Option<Arc<Index>>,
}

/// Step each record using its creature's gated time. Requests are consumed even on a throttled frame, while a held
/// world keeps both the requests and the records for the next update.
fn step_records(
    frame: Placed,
    clock: Option<Res<WorldClock>>,
    state: Option<ResMut<WorldState>>,
    mut records: Query<&mut CreatureData>,
    mut stepped_records: ResMut<SteppedRecords>,
) {
    stepped_records.creatures.clear();
    let Some(mut state) = state else { return };
    if clock.as_ref().is_none_or(|clock| clock.world_held()) {
        return;
    }
    let (creatures, install) = frame.read();
    stepped_records.install = install;
    // SyncAlign::SetRate requests flags, rebasing or a reset before RootMotion::Update.
    let requests = std::mem::take(&mut state.sync_requests);
    for creature in creatures {
        let object = creature.object;
        let transform = creature.at;
        let dt = creature.dt;
        let held = creature.held;
        // `ApplyRootMotion` (0x006A3150) steps by the dt its caller `CCCreature::UpdateMovement` (0x006BB890, slot
        // 0x110 of `RefreshIsInParty` 0x006BD4D0) was given: the creature's own, after `ThrottleUpdate` (0x006A5200). A
        // throttled frame returns before the movement (0x006BD4D0 dispatches the clip events and ends), so the root
        // motion does not step.
        //
        // `ApplyRootMotion` (0x006A3150) gives `RootMotion::Update` (0x00A65ED0) `ftol(dt x 1000)` whole milliseconds,
        // which it takes `ftol(ms x rate x the pause factor)` of: a step under 1 does nothing at all, and the time
        // (+0x3C) is an integer. Its last frame is applied before it ends (the time held at `GetLengthMs` 0x00A38ED0),
        // so the clip's whole travel is made. A lunge holds no clip (0x00A65ED0 runs on +0x6A with +0x40 null, its time
        // never held): it ends with its flags, at its command's end.
        let stepped = records.get_mut(held).ok().and_then(|mut c| {
            let record = &mut c.root_motion;
            for request in &requests {
                match request {
                    SyncRequest::ClearRootMotionFlags(id) if *id == object => record.clear_flags(),
                    SyncRequest::RebaseRootMotion(id) if *id == object => record.rebase(transform.translation.core()),
                    SyncRequest::ResetRootMotion(id) if *id == object => record.reset(),
                    _ => {}
                }
            }
            if !record.runs() {
                return None;
            }
            let dt = dt?;
            let pose = record.update(controller_ms(dt))?;
            // The root motion's own place (+0), which `MoveTo` (0x006BBB70) measures a walker's step from.
            Some((dt, pose, record.origin()))
        });
        stepped_records.creatures.push((creature, stepped));
    }
}

/// Each creature whose record runs (a clip held, or the run-without-clip byte) placed and turned by it. A dead creature
/// without a capsule is placed plainly (`plain_placed`): `MoveTo` calls `UpdateController` (CALL 0x006B6880 at
/// 0x006BBC93), which moves a creature `CreatePhysicsController` (CALL 0x006B1ED0 at 0x006B5ECD, `SetActive`) gave no
/// controller by `SetPosition`.
///
/// The records have already stepped in [`step_records`]. Placement remains exclusive because the core capsule
/// controller takes the whole rules world; the walker is held across that call ([`rules::body_scope`]).
fn apply(world: &mut World) {
    if !rules::has_rules(world) || rules::rules(world).world_held() {
        return;
    }
    let install = world.resource::<SteppedRecords>().install.clone();
    let data = InstallData::of(install.as_deref());
    let tables: &dyn Data = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    // Where each creature stands, for the controller's step to meet them.
    let mut positions: std::collections::HashMap<u32, CoreVec3> = world
        .resource::<SteppedRecords>()
        .creatures
        .iter()
        .map(|(c, _)| (c.object, c.at.translation.core()))
        .collect();
    let stepped = std::mem::take(&mut world.resource_mut::<SteppedRecords>().creatures);
    for (creature, stepped) in stepped {
        let Creature {
            entity,
            object,
            at: transform,
            walker,
            ..
        } = creature;
        let Some((dt, pose, origin)) = stepped else {
            continue;
        };
        // A creature whose sync-align has a rate is moved by it, not by the clip (`ApplyRootMotion` 0x006A3150 takes
        // the sync pose for the goal when the record's rate is not 0, 0x006A32AE-0x006A32DA; [`apply_sync`]): the
        // clip's time and lerp above run on, and a reverse steps toward the pose they give.
        if rules::rules(world).sync_rate_runs(object) {
            world
                .resource_mut::<SyncRootMotionOut>()
                .0
                .insert(object, (pose.place.map(ToGlam::glam), pose.orientation));
            continue;
        }
        // The creature takes the root motion's orientation vector (`ApplyRootMotion` 0x006A3150, `SetOrientation`); one
        // it gives none keeps its own, and a pose with no place leaves the creature where it is.
        let orientation = paragon_core::ai::movement::root_motion::applied_orientation(
            pose.orientation
                .or(walker)
                .unwrap_or_else(|| crate::vector::orientation_of(transform.rotation)),
        );
        let Some(place) = pose.place.map(ToGlam::glam) else {
            turn_walker(world, entity, object, walker, orientation);
            place_creature(world, object, None, orientation);
            continue;
        };
        let plain = paragon_core::ai::movement::plain_placed(rules::rules(world), tables, object);
        let has_ground = Ground::walk_of(world).is_some();
        let place = if plain {
            // A dead creature without a capsule is placed plainly (`paragon_core::ai::movement::plain_placed`):
            // `CreatePhysicsController` (0x006B1ED0) builds none for one dead whose decay behaviour is not 2, and
            // `UpdateController` (0x006B6880) then moves it by `CCObject::SetPosition`; the death's animation event
            // turns the controller of the others off (`CCCreature::DisableControllerCollision` 0x006A0DF0, +0x420 set;
            // `controller_off`, scripting/death.rs), after which `ApplyRootMotion` (0x006A3150) places it plainly at
            // the ground z too (DAOLib dev/ANIMATION.md, "+0x420, the controller turned off"). So the corpse is not
            // pushed up a table or out of a wall: Niall's body (cir230ar_tower_level_4, placed dead at (-1.6, -3.4))
            // lay at z 0.8 to 1.3 and a metre off on the table, where the game keeps it at its placement.
            turn_walker(world, entity, object, walker, orientation);
            let here = transform.translation;
            let w = rules::rules(world);
            // One placed dead (CREATURE_SPAWN_DEAD 1) never had a capsule (`has_controller`: local int 11, 0x006B1F5F),
            // and the game keeps such a body where the area places it (Niall's, z 0 and all): its die clip's
            // translation is dropped here. In the exe its step goes through `MoveTo` (0x006BBB70) to `UpdateController`
            // (0x006B6880), whose last branch tests the appearance (+0x7B0 at 0x006B6B1D, which every creature has) and
            // then moves the creature only where `CCArea::WalkLine` to the clip's place answers 1; the skip is inferred
            // (#169) to be that line's refusal for a placed body: it is not yet compared in play.
            if w.script_state(object).is_some_and(|o| {
                o.locals
                    .ints
                    .get(paragon_core::game::effects::death::SPAWN_DEAD)
                    .copied()
                    .unwrap_or(0)
                    == 1
            }) {
                continue;
            }
            // With its manual placement set (+0x420) `ApplyRootMotion` places it by `SetPosition` itself (0x006A34CA),
            // at the ground under it. Any other goes through `MoveTo` (0x006BBB70), which moves nothing where the
            // clip's place is the creature's own, and then `UpdateController`'s last branch: the walk line and the
            // ground there (`paragon_core::ai::movement::no_capsule_move`, which sets the rules' place). A body the
            // line is refused for stays where it is.
            let manual = w.place(object).is_some_and(|o| o.placement.manual);
            let g = Ground::walk_of(world).cloned();
            let stepped = if manual {
                None
            } else if place == here {
                Some(here.core())
            } else {
                paragon_core::ai::movement::no_capsule_move(
                    rules::rules_mut(world),
                    tables,
                    &crate::movement::walkgrid::SceneOf(g.as_ref()),
                    object,
                    place.core(),
                )
            };
            let placed = stepped.map_or_else(
                || {
                    let z = g
                        .as_ref()
                        .map_or(here.z, |g| g.walk_height(here.to_array(), [here.x, here.y]));
                    plain_placement(place.core(), z).glam()
                },
                ToGlam::glam,
            );
            positions.insert(object, placed.core());
            placed
        } else if has_ground && walker.is_some() {
            // Whatever the clip (0x006A34BD: with +0x420 clear the target, z the ground cache's +0x1C0, goes through
            // the controller's MoveTo, vtable +0x11C): a start's, a stop's or a turn's too, not only a victim's.
            //
            // `CCCreature::MoveTo` (0x006BBB70): a creature walking a path is advanced along it by the growth of the
            // step's chord from the clip's origin, not carried to the clip's place; one whose place the clip's already
            // is is not moved at all (`paragon_core::ai::movement::move_to`).
            let at = transform.translation;
            let stepped = rules::body_scope::<Walker, _>(world, entity, |world, walker| {
                let facing = walker.orientation;
                let Some(target) = walker.move_to(origin, at.core(), place.core(), facing) else {
                    walker.orientation = orientation;
                    return None;
                };
                // The scene read, not written: its shapes are behind its own lock (a scope over the resource would
                // put it back as a resource added again, and every reader of it would take it for a new scene, #580).
                let ground = world.resource::<Ground>().clone();
                let stepped = crate::movement::walk::walk_system::controller_move(
                    &ground,
                    rules::rules_mut(world),
                    as_data(data.as_ref()),
                    object,
                    &positions,
                    at,
                    target.glam().truncate(),
                    walker,
                    dt,
                );
                walker.orientation = orientation;
                Some(stepped)
            })
            .flatten();
            let Some(stepped) = stepped else {
                place_creature(world, object, None, orientation);
                continue;
            };
            positions.insert(object, stepped.core());
            stepped
        } else {
            turn_walker(world, entity, object, walker, orientation);
            place
        };
        place_creature(world, object, Some(place), orientation);
    }
}

/// The sync-align's part of `ApplyRootMotion` (0x006A3150, [`paragon_core::world::World::sync_root_pose`]): each
/// creature whose record has a rate is moved to the pose the pair's alignment gives (a rate above 0: the model's "root"
/// node onto the bound creature's hook, `AdjustRootMotion` 0x007C1B70; below 0: back toward the creature's own place,
/// `StepToGoal` 0x007C1880) by the controller (`MoveTo`, vtable +0x11C, 0x006A34BD), or plainly where its manual
/// placement is set (`SetPosition`, 0x006A34CA: a deathblow's attacker), and turned (`SetOrientation`, 0x006A34F9); a
/// reverse is then stepped again and ends at the place (0x006A35AB, 0x006A35EF). The model's own place stands for the
/// creature's (one drawn place; the exe sets the model apart with the slots 0x10 and 0x1C at 0x006A35CC-0x006A35E1).
///
/// Exclusive, in the client pass, as [`apply`] is.
fn apply_sync(world: &mut World, frame: &mut SystemState<Placed>) {
    if !rules::has_rules(world) {
        return;
    }
    // This frame's updates only: taken whatever runs below.
    let updated = std::mem::take(&mut world.resource_mut::<SyncRootMotionOut>().0);
    let w = rules::rules(world);
    if w.world_held() {
        return;
    }
    // In ascending id order, as the sync-aligns are visited.
    let running: Vec<u32> = w
        .sync_aligned()
        .into_iter()
        .filter(|&id| w.sync_rate_runs(id))
        .collect();
    if running.is_empty() {
        return;
    }
    let Ok(placed) = frame.get(world) else { return };
    let (creatures, install) = placed.read();
    let data = InstallData::of(install.as_deref());
    let tables: &dyn Data = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    let mut positions: std::collections::HashMap<u32, CoreVec3> =
        creatures.iter().map(|c| (c.object, c.at.translation.core())).collect();
    for creature in creatures {
        let Creature {
            entity,
            object,
            at: transform,
            walker,
            dt,
            ..
        } = creature;
        if !running.contains(&object) {
            continue;
        }
        let Some(dt) = dt else {
            continue;
        };
        let start = transform.translation;
        // The creature's orientation vector (the object's +0x130): the walker's, which its controller turns; a creature
        // with none, its transform's.
        let own_orientation = walker.unwrap_or_else(|| crate::vector::orientation_of(transform.rotation));
        // What the root motion's update left in the copies of +0x120 and +0x130 (0x006A3206-0x006A3273, written by the
        // call at 0x006A3298): its pose where it gave one, else the creature's own.
        let (left_place, left_orientation) = updated.get(&object).copied().unwrap_or((None, None));
        let left = left_place.unwrap_or(start);
        let orientation = left_orientation.unwrap_or(own_orientation);
        let model = (start.core(), transform.rotation.core());
        let Some(step) = rules::rules_mut(world).sync_root_pose(object, dt, model, left.core(), orientation) else {
            continue;
        };
        let goal = step.goal.glam();
        let plain = paragon_core::ai::movement::plain_placed(rules::rules(world), tables, object);
        let has_ground = Ground::walk_of(world).is_some();
        let placed = if plain {
            let g = Ground::walk_of(world);
            let z = g.map_or(start.z, |g| g.walk_height(start.to_array(), [goal.x, goal.y]));
            plain_placement(goal.core(), z).glam()
        } else if has_ground && walker.is_some() {
            rules::body_scope::<Walker, _>(world, entity, |world, walker| {
                // The scene read, not written (see `apply`'s step).
                let ground = world.resource::<Ground>().clone();
                crate::movement::walk::walk_system::controller_move(
                    &ground,
                    rules::rules_mut(world),
                    as_data(data.as_ref()),
                    object,
                    &positions,
                    start,
                    goal.truncate(),
                    walker,
                    dt,
                )
            })
            .unwrap_or(goal)
        } else {
            goal
        };
        // The walker holds the orientation the step leaves, flattened (0x006A34CF-0x006A34F9); Bevy's transform its
        // bearing.
        let turned = paragon_core::ai::movement::root_motion::applied_orientation(step.orientation);
        turn_walker(world, entity, object, walker, turned);
        positions.insert(object, placed.core());
        place_creature(world, object, Some(placed), turned);
        let ground_z = Ground::walk_of(world).map_or(placed.z, |g| g.height(placed.to_array()));
        rules::rules_mut(world).sync_reverse_step(object, dt, model, left.core(), ground_z, orientation);
    }
}

/// What the root motion reads of the creatures before it steps them: those no cut acts, each where the rules have it,
/// and the install's tables.
#[derive(SystemParam)]
struct Placed<'w, 's> {
    time: Res<'w, Time>,
    install: Option<Res<'w, crate::world::level::Install>>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Transform,
            Option<&'static Walker>,
            &'static crate::scripting::Draws,
            Option<&'static crate::creature::update_gate::UpdateGate>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
    ids: Query<'w, 's, &'static paragon_core::world::state::object_table::ObjectId>,
    places: Query<'w, 's, &'static paragon_core::world::state::object::place::Place>,
}

/// A creature as the root motion found it this frame.
struct Creature {
    entity: Entity,
    held: Entity,
    object: u32,
    /// Its place and the bearing of its orientation vector, the rules' (+0x120 and +0x130), as its drawing shows them.
    at: Transform,
    /// Its walker's orientation vector, where it has a walker.
    walker: Option<CoreVec3>,
    /// The time its update steps by this frame, none where it is throttled ([`UpdateGate::dt`]).
    ///
    /// [`UpdateGate::dt`]: crate::creature::update_gate::UpdateGate::dt
    dt: Option<f32>,
}

impl Placed<'_, '_> {
    /// The creatures in the query's order, and the install.
    fn read(&self) -> (Vec<Creature>, Option<Arc<Index>>) {
        let frame = self.time.delta_secs();
        let creatures = self
            .creatures
            .iter()
            .filter_map(|(entity, drawn, walker, draws, gate)| {
                let place = self.places.get(draws.0).ok()?;
                let at = drawn
                    .with_translation(place.position.glam())
                    .with_rotation(crate::vector::yaw_rotation(place.orientation));
                Some(Creature {
                    entity,
                    held: draws.0,
                    object: self.ids.get(draws.0).ok()?.0,
                    at,
                    walker: walker.map(|w| w.orientation),
                    dt: crate::creature::update_gate::UpdateGate::dt(gate, frame),
                })
            })
            .collect();
        (creatures, self.install.as_deref().map(|i| i.0.clone()))
    }
}

/// The walker, where the creature has one, turned to `orientation`, and the creature's orientation vector with it
/// (`ApplyRootMotion` 0x006A3150's `SetOrientation`: the controller's vector is the creature's).
fn turn_walker(world: &mut World, entity: Entity, object: u32, walker: Option<CoreVec3>, orientation: CoreVec3) {
    let turned = walker.is_some()
        && match world.get_mut::<Walker>(entity) {
            Some(mut held) => {
                held.orientation = orientation;
                true
            }
            None => false,
        };
    if turned {
        place_creature(world, object, None, orientation);
    }
}

/// The creature put at `place` (where it is, for none) and turned to `orientation` in the rules (`ApplyRootMotion`
/// 0x006A3150: `SetPosition`, or the controller's `MoveTo`, then `SetOrientation`;
/// [`paragon_core::world::World::move_place`]), which its drawing follows (scripting/performer/places.rs
/// `draw_places`).
fn place_creature(world: &mut World, object: u32, place: Option<Vec3>, orientation: CoreVec3) {
    crate::movement::walk::walk_system::leave_object(world, object, place, Some(orientation));
}

#[cfg(test)]
mod tests {
    use super::*;

    use bevy::ecs::system::RunSystemOnce;

    /// A one-second clip translating one metre, independent of installed assets.
    struct MovingClip;

    impl GobClip for MovingClip {
        fn length(&self) -> f32 {
            1.0
        }

        fn translation_at(&self, seconds: f32) -> Option<CoreVec3> {
            Some(CoreVec3::X * seconds)
        }

        fn rotation_at(&self, _: f32) -> Option<paragon_core::math::Quat> {
            None
        }
    }

    /// A drawn creature playing the fixture clip.
    fn moving_creature() -> (World, Entity, u32) {
        let mut core = paragon_core::world::World::default();
        let id = core.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "creature",
            "",
            core.module(),
            CoreVec3::ZERO,
        );
        core.creature_mut(id).unwrap().root_motion =
            Record::start(Clip(Arc::new(MovingClip)), CoreVec3::ZERO, CoreVec3::Y, 1.0, 1.0, 1.0);
        let mut world = World::new();
        rules::rules_into(&mut world, core);
        let object = rules::rules(&world).entity_of(id).unwrap();
        world.spawn((Transform::IDENTITY, crate::scripting::Draws(object)));
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(100));
        world.insert_resource(time);
        world.init_resource::<SteppedRecords>();
        (world, object, id)
    }

    #[test]
    fn records_step_by_the_frame_time_without_an_exclusive_world() {
        let (mut world, _, _) = moving_creature();
        world.run_system_once(step_records).unwrap();
        let records = world.resource::<SteppedRecords>();
        let (_, pose, _) = records.creatures[0].1.unwrap();
        assert!((pose.place.unwrap().x - 0.1).abs() < 1e-6);
    }

    #[test]
    fn a_throttled_record_hears_its_reset_without_stepping() {
        let (mut world, object, id) = moving_creature();
        let drawing = world
            .query::<(Entity, &crate::scripting::Draws)>()
            .single(&world)
            .unwrap()
            .0;
        world
            .entity_mut(drawing)
            .insert(crate::creature::update_gate::UpdateGate::default());
        world
            .resource_mut::<WorldState>()
            .sync_requests
            .push(SyncRequest::ResetRootMotion(id));
        world.run_system_once(step_records).unwrap();
        assert!(!world.get::<CreatureData>(object).unwrap().root_motion.runs());
        assert!(world.resource::<SteppedRecords>().creatures[0].1.is_none());
        assert!(world.resource::<WorldState>().sync_requests.is_empty());
    }

    #[test]
    fn a_held_world_preserves_requests_and_the_record() {
        let (mut world, object, id) = moving_creature();
        world.resource_mut::<WorldClock>().set_held(true);
        world
            .resource_mut::<WorldState>()
            .sync_requests
            .push(SyncRequest::ResetRootMotion(id));
        world.run_system_once(step_records).unwrap();
        assert!(world.get::<CreatureData>(object).unwrap().root_motion.runs());
        assert!(world.resource::<SteppedRecords>().creatures.is_empty());
        assert_eq!(world.resource::<WorldState>().sync_requests.len(), 1);
    }

    /// The walk's stop to the pause, from the install: 0.813 m over 1.033 s, no turn; played from (10, 0) facing -x
    /// (a quarter turn), partway along -x halfway, at the end ~0.81 m out, still facing -x.
    #[test]
    fn a_stop_moves_the_creature_along_its_facing() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let t = totals(&install, "mh_m.mov_wf_p_lfoot.ani").expect("a stop moves");
        assert!((t.travel - 0.813).abs() < 0.02 && t.end_yaw.abs() < 1.0, "{t:?}");
        assert!(totals(&install, "mh_m.mov_wf.ani").is_none());
        let gad = gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("gad");
        let west = -CoreVec3::X;
        let mut motion = Record::start(record_clip(gad), Vec3::new(10.0, 0.0, 0.0).core(), west, 1.0, 1.0, 1.0);
        let half_ms = (t.length * 500.0) as i32;
        let half = motion.update(half_ms).and_then(|p| p.place).expect("a place");
        let end = motion.update(half_ms * 2).expect("the end");
        let (place, facing) = (end.place.expect("a place"), end.orientation.expect("a turn"));
        assert!(end.ended);
        assert!(half.x < 10.0 && half.x > place.x, "{half:?} {place:?}");
        assert!(
            (place.x - (10.0 - 0.813)).abs() < 0.05 && place.y.abs() < 0.05,
            "{place:?}"
        );
        assert!(facing.angle_between(west) < 1.2, "{facing:?}");
    }

    /// The travel left of a clip at its start is its whole travel, and none past its end; none for no clip or speed.
    #[test]
    fn a_clips_travel_left_shrinks_along_it() {
        let Some(game) = crate::test_support::game() else {
            return;
        };
        let install = Index::build(&game, None, Some(&std::env::temp_dir().join("paragon-index"))).expect("index");
        let gad = gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("gad");
        let whole = stop_clip_travel_left(true, 3.0, Some((&gad, 0.0)));
        let half = stop_clip_travel_left(true, 3.0, Some((&gad, gad.length() / 2.0)));
        assert!((whole - 0.813).abs() < 0.02, "{whole}");
        assert!(half < whole && half > 0.0, "{half}");
        assert_eq!(stop_clip_travel_left(true, 0.0, Some((&gad, 0.0))), 0.0);
        assert_eq!(stop_clip_travel_left(true, 3.0, None), 0.0);
    }
}
