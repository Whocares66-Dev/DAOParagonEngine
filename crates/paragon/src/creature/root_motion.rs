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
use crate::movement::walk::walk_system::{CapsuleStep, write_place};
use crate::scripting::install_data::{InstallData, as_data};
use crate::vector::{ToCore, ToGlam};
use crate::world::level::hero::Walker;
use bevy::ecs::system::{Deferred, SystemBuffer, SystemMeta, SystemParam};
use bevy::ecs::world::DeferredWorld;
use bevy::prelude::*;
use paragon_assets::{Gad, Index};
use paragon_core::ai::movement::controller::{capsule_included, walk_without_capsule};
use paragon_core::ai::movement::path_search::{MIN_RADIUS, RADIUS_FACTOR};
use paragon_core::ai::movement::root_motion::{Clip, GobClip, Pose, Record};
use paragon_core::ai::movement::{controller_ms, plain_placement};
use paragon_core::animation::sync_align::{HOOK_ID, NodePlace, SyncAlign, SyncRequest};
use paragon_core::game::combat::CreatureData;
use paragon_core::math::{Quat as CoreQuat, Vec3 as CoreVec3};
use paragon_core::world::WorldState;
use paragon_core::world::area::creature_tree::SceneCreatures;
use paragon_core::world::game::Data;
use paragon_core::world::placement::{self, Controller, SafeProbe};
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::timer::WorldClock;
use std::collections::HashMap;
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
            .init_resource::<SteppedRecords>()
            .init_resource::<CapsuleBodies>();
        // `UpdateMovement`'s (slot 0x110 of the client pass), so in the client pass as the controller is.
        // Then the drawings follow the places the movement and the root motion left (`draw_places`), before the client
        // pass's readers of a drawing after them: the tilt, the look-at and the movement sounds.
        app.add_systems(
            crate::scripting::world_pass::ClientPass,
            (
                (step_records, read_capsules, apply, apply_sync)
                    .chain()
                    .run_if(resource_exists::<WorldState>),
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
}

/// Step each record using its creature's gated time. Requests are consumed even on a throttled frame, while a held
/// world keeps both the requests and the records for the next update.
fn step_records(
    frame: Placed,
    clock: Option<Res<WorldClock>>,
    state: Option<ResMut<WorldState>>,
    mut records: Query<&mut CreatureData>,
    mut stepped_records: ResMut<SteppedRecords>,
    mut requests: Local<Vec<SyncRequest>>,
) {
    stepped_records.creatures.clear();
    let (Some(mut state), Some(time)) = (state, frame.time) else {
        return;
    };
    if clock.as_ref().is_none_or(|clock| clock.world_held()) {
        return;
    }
    // SyncAlign::SetRate requests flags, rebasing or a reset before RootMotion::Update.
    std::mem::swap(&mut *requests, &mut state.sync_requests);
    for (entity, drawn, draws, gate) in &frame.creatures {
        let Ok(place) = frame.places.get(draws.0) else { continue };
        let Ok(id) = frame.ids.get(draws.0) else { continue };
        let creature = Creature {
            entity,
            held: draws.0,
            object: id.0,
            at: located(drawn, place),
            facing: frame.walkers.get(entity).ok().map(|w| w.orientation),
            dt: crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()),
        };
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
            for request in &*requests {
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
    requests.clear();
}

/// The capsule metadata that stays fixed while this pass places creatures. Core still supplies the controller
/// eligibility, extents, and appearance rules; each sweep and snap reads the current positions from `Place`.
#[derive(Resource, Default)]
struct CapsuleBodies {
    by_id: HashMap<u32, CapsuleBody>,
    in_order: Vec<u32>,
}

struct CapsuleBody {
    entity: Entity,
    capsule: Controller,
    has_controller: bool,
    stands: bool,
    included: bool,
    area: Option<u32>,
    clearance: f32,
    radius: f32,
    lift: f32,
    dead: bool,
    spawn_dead: bool,
}

#[derive(Default)]
struct CapsuleBuffer(CapsuleBodies);

impl SystemBuffer for CapsuleBuffer {
    fn apply(&mut self, _: &SystemMeta, world: &mut World) {
        std::mem::swap(&mut self.0, &mut world.resource_mut::<CapsuleBodies>());
    }

    fn queue(&mut self, _: &SystemMeta, mut world: DeferredWorld) {
        let bodies = std::mem::take(&mut self.0);
        world.commands().insert_resource(bodies);
    }
}

/// Read the controller rules that still require a world view and publish the capsule metadata before placement.
fn read_capsules(
    world: &World,
    stepped: Res<SteppedRecords>,
    aligns: Query<&SyncAlign>,
    clock: Res<WorldClock>,
    install: Option<Res<crate::world::level::Install>>,
    objects: Res<Objects>,
    mut buffer: Deferred<CapsuleBuffer>,
) {
    let bodies = &mut buffer.0;
    bodies.by_id.clear();
    bodies.in_order.clear();
    if clock.world_held()
        || (!stepped.creatures.iter().any(|(_, step)| step.is_some()) && !aligns.iter().any(sync_running))
    {
        return;
    }
    let rules = paragon_core::world::World::from_ecs(world);
    let data = InstallData::of(install.as_ref().map(|i| &*i.0));
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    for (id, entity) in objects.iter() {
        let Some(object) = rules.get(id) else { continue };
        if object.kind != ObjectType::Creature {
            continue;
        }
        let area = rules.area(id);
        let model = rules.model_state(id);
        let has_controller = placement::has_controller(rules, tables, id);
        let body = CapsuleBody {
            entity,
            capsule: placement::controller_of(rules, tables, id),
            has_controller,
            stands: placement::controller_stands(rules, tables, id),
            included: rules
                .creature(id)
                .is_some_and(|c| capsule_included(&c.controller, model)),
            area: area.filter(|_| model.is_some()),
            clearance: area.map_or(0.0, |area| rules.grid_clearance(area)),
            radius: paragon_core::game::combat::attack::reach::per_space_of(tables, model.map_or(0, |m| m.appearance)),
            lift: paragon_core::world::objects::get_height(rules, tables, id, true),
            dead: rules.creature_dead(id),
            spawn_dead: rules.script_state(id).is_some_and(|o| {
                o.locals
                    .ints
                    .get(paragon_core::game::effects::death::SPAWN_DEAD)
                    .copied()
                    == Some(1)
            }),
        };
        bodies.by_id.insert(id, body);
        bodies.in_order.push(id);
    }
}

#[derive(SystemParam)]
struct Placement<'w, 's> {
    places: Query<'w, 's, &'static mut Place>,
    ground: Option<Res<'w, Ground>>,
    install: Option<Res<'w, crate::world::level::Install>>,
    bodies: Res<'w, CapsuleBodies>,
    scenes: Res<'w, SceneCreatures>,
    objects: Res<'w, Objects>,
    motion: Query<
        'w,
        's,
        (
            Has<paragon_core::world::state::movement_controller::Moving>,
            Option<&'static paragon_core::world::state::movement_controller::MoveDirection>,
        ),
    >,
}

impl Placement<'_, '_> {
    fn write(&mut self, entity: Entity, position: Option<Vec3>, orientation: CoreVec3) {
        if let Ok(place) = self.places.get_mut(entity) {
            write_place(place, position, Some(orientation));
        }
    }

    fn plain(&self, id: u32, entity: Entity) -> bool {
        self.places.get(entity).is_ok_and(|p| p.placement.manual)
            || self.bodies.by_id.get(&id).is_some_and(|b| b.dead && !b.has_controller)
    }
}

type Positions = HashMap<u32, CoreVec3>;

#[derive(Default)]
struct Sweep {
    positions: Positions,
    obstacles: Vec<(CoreVec3, Controller)>,
}

/// The inputs common to the controller moves of root motion and sync alignment.
struct Move<'a> {
    ground: &'a Ground,
    tables: &'a dyn Data,
    object: u32,
    at: Vec3,
    dt: f32,
}

impl Move<'_> {
    fn feet(&self, frame: &Placement, sweep: &mut Sweep, walker: &mut Walker, to: Vec2) -> Vec3 {
        let Some(body) = frame.bodies.by_id.get(&self.object) else {
            return self.at;
        };
        let Ok(place) = frame.places.get(body.entity) else {
            return self.at;
        };
        let target = to.extend(self.at.z).core();
        if let Some(at) = self.without_capsule(body, place, target) {
            return at.glam();
        }
        sweep.obstacles.clear();
        for &id in frame.scenes.of(place.area) {
            if id == self.object {
                continue;
            }
            let Some(other) = frame.bodies.by_id.get(&id).filter(|b| b.stands && b.included) else {
                continue;
            };
            let Ok(at) = frame.places.get(other.entity) else {
                continue;
            };
            let feet = sweep.positions.get(&id).copied().unwrap_or(at.position);
            // The core controller's sweep only includes capsules within six metres of its target.
            if at.area == place.area && (feet.x - to.x).hypot(feet.y - to.y) <= 6.0 {
                sweep.obstacles.push((feet, other.capsule));
            }
        }
        CapsuleStep {
            ground: self.ground,
            capsule: body.capsule,
            others: &sweep.obstacles,
            walker,
            dt: self.dt,
        }
        .move_to(self.at, to, place.placement.manual, |kept| {
            self.snap(frame, body, place, kept)
        })
    }

    fn without_capsule(&self, body: &CapsuleBody, place: &Place, target: CoreVec3) -> Option<CoreVec3> {
        if body.stands || body.area.is_none() {
            return None;
        }
        let scene = crate::movement::walkgrid::SceneOf(Some(self.ground));
        Some(
            walk_without_capsule(&scene, place, target, body.radius, body.lift, body.clearance)
                .unwrap_or(place.position),
        )
    }

    /// The airborne branch of SnapToGround. Build the probe only if the ground position overlaps a shape.
    fn snap(&self, frame: &Placement, body: &CapsuleBody, place: &Place, mut feet: CoreVec3) -> CoreVec3 {
        if !body.has_controller {
            return feet;
        }
        if let Some(z) = self.tables.ground_height(feet) {
            feet.z = z;
        }
        let placed = placement::Placed {
            feet,
            controller: body.capsule,
        };
        let others = || {
            frame.bodies.in_order.iter().filter_map(|id| {
                let other = &frame.bodies.by_id[id];
                if *id == self.object || !other.has_controller {
                    return None;
                }
                let at = frame.places.get(other.entity).ok()?;
                (at.area == place.area).then_some(placement::Placed {
                    controller: other.capsule,
                    feet: at.position,
                })
            })
        };
        if !self
            .tables
            .capsule_overlaps(feet, body.capsule.radius, body.capsule.height, body.capsule.above)
            .unwrap_or(false)
            && !others().any(|other| {
                self.tables
                    .controllers_overlap(placed, other)
                    .unwrap_or_else(|| body.capsule.overlaps(feet, &other.controller, other.feet))
            })
        {
            return feet;
        }
        let toward = frame.motion.get(body.entity).ok().and_then(|(moving, direction)| {
            moving.then(|| {
                let flat = direction.map_or(paragon_core::math::Vec2::ZERO, |d| d.0);
                -CoreVec3::new(flat.x, flat.y, 0.0).normalized().xy()
            })
        });
        let reach = if toward.is_some() {
            placement::NEAREST_FREE_REACH
        } else {
            placement::SNAP_REACH
        };
        let probe = SafeProbe {
            half: (body.radius * RADIUS_FACTOR).max(MIN_RADIUS),
            others: others().collect(),
            mover: Some(placement::Placed {
                controller: body.capsule,
                feet: place.position,
            }),
            ..default()
        };
        self.tables
            .snap_location(feet, reach, toward, &probe)
            .flatten()
            .unwrap_or(feet)
    }
}

fn sync_running(sync: &SyncAlign) -> bool {
    sync.is_rate_positive() || sync.is_rate_negative()
}

/// Apply each clip's pose in drawing order so a later capsule meets the positions left by earlier steps.
fn apply(
    stepped: Res<SteppedRecords>,
    mut frame: Placement,
    mut walkers: Query<&mut Walker>,
    aligns: Query<&SyncAlign>,
    mut output: ResMut<SyncRootMotionOut>,
    mut sweep: Local<Sweep>,
) {
    let install = frame.install.as_ref().map(|i| i.0.clone());
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    sweep.positions.clear();
    sweep.positions.extend(
        stepped
            .creatures
            .iter()
            .map(|(c, _)| (c.object, c.at.translation.core())),
    );
    for (c, step) in &stepped.creatures {
        let Some((dt, pose, origin)) = *step else { continue };
        if aligns.get(c.held).is_ok_and(sync_running) {
            output
                .0
                .insert(c.object, (pose.place.map(ToGlam::glam), pose.orientation));
            continue;
        }
        let mut walker = walkers.get_mut(c.entity).ok();
        let orientation = paragon_core::ai::movement::root_motion::applied_orientation(
            pose.orientation
                .or(c.facing)
                .unwrap_or_else(|| crate::vector::orientation_of(c.at.rotation)),
        );
        let Some(goal) = pose.place.map(ToGlam::glam) else {
            turn_walker(walker.as_deref_mut(), orientation);
            frame.write(c.held, None, orientation);
            continue;
        };
        let ground = frame.ground.as_deref().and_then(Ground::walk);
        let at = c.at.translation;
        let placed = if frame.plain(c.object, c.held) {
            let body = frame.bodies.by_id.get(&c.object);
            if body.is_some_and(|b| b.spawn_dead) {
                if walker.is_some() {
                    turn_walker(walker.as_deref_mut(), orientation);
                    frame.write(c.held, None, orientation);
                }
                continue;
            }
            let stepped = frame
                .places
                .get(c.held)
                .ok()
                .filter(|p| !p.placement.manual)
                .and_then(|p| {
                    if goal == at {
                        return Some(at.core());
                    }
                    let body = body.filter(|body| !body.stands && body.area.is_some())?;
                    let scene = crate::movement::walkgrid::SceneOf(ground);
                    let target = goal.core();
                    Some(
                        walk_without_capsule(&scene, p, target, body.radius, body.lift, body.clearance)
                            .unwrap_or(p.position),
                    )
                });
            let placed = stepped.map_or_else(
                || {
                    let z = ground.map_or(at.z, |g| g.walk_height(at.to_array(), [at.x, at.y]));
                    plain_placement(goal.core(), z).glam()
                },
                ToGlam::glam,
            );
            sweep.positions.insert(c.object, placed.core());
            Some(placed)
        } else if let (Some(ground), Some(walker)) = (ground, walker.as_deref_mut()) {
            let facing = walker.orientation;
            walker.move_to(origin, at.core(), goal.core(), facing).map(|target| {
                let step = Move {
                    ground,
                    tables,
                    object: c.object,
                    at,
                    dt,
                };
                let placed = step.feet(&frame, &mut sweep, walker, target.glam().truncate());
                sweep.positions.insert(c.object, placed.core());
                placed
            })
        } else {
            Some(goal)
        };
        turn_walker(walker.as_deref_mut(), orientation);
        frame.write(c.held, placed, orientation);
    }
}

/// Move the sync alignments in drawing order, retaining the frame's starting pose of each participant.
fn apply_sync(
    time: Option<Res<Time>>,
    clock: Res<WorldClock>,
    mut output: ResMut<SyncRootMotionOut>,
    mut frame: Placement,
    mut walkers: Query<&mut Walker>,
    mut aligns: Query<&mut SyncAlign>,
    drawings: Drawings,
    models: Query<(&ModelState, &CreatureData)>,
    ids: Query<&ObjectId>,
    mut state: ResMut<WorldState>,
    mut creatures: Local<Vec<Creature>>,
    mut sweep: Local<Sweep>,
) {
    let updated = &mut output.0;
    let Some(time) = time else {
        updated.clear();
        return;
    };
    if clock.world_held() || !aligns.iter().any(sync_running) {
        updated.clear();
        return;
    }
    let install = frame.install.as_ref().map(|i| i.0.clone());
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    creatures.clear();
    sweep.positions.clear();
    for (entity, drawn, draws, gate) in &drawings {
        let Ok(place) = frame.places.get(draws.0) else { continue };
        let Ok(id) = ids.get(draws.0) else { continue };
        let at = located(drawn, place);
        sweep.positions.insert(id.0, at.translation.core());
        creatures.push(Creature {
            entity,
            held: draws.0,
            object: id.0,
            at,
            facing: walkers.get(entity).ok().map(|w| w.orientation),
            dt: crate::creature::update_gate::UpdateGate::dt(gate, time.delta_secs()),
        });
    }
    for c in &*creatures {
        let (Some(dt), Ok(mut sync)) = (c.dt, aligns.get_mut(c.held)) else {
            continue;
        };
        let Some(bound) = sync.record().and_then(|r| r.creature) else {
            continue;
        };
        let mut walker = walkers.get_mut(c.entity).ok();
        let start = c.at.translation;
        let model = (start.core(), c.at.rotation.core());
        let (left, facing) = updated.get(&c.object).copied().unwrap_or_default();
        let left = left.unwrap_or(start).core();
        let facing = facing
            .or(c.facing)
            .unwrap_or_else(|| crate::vector::orientation_of(c.at.rotation));
        let reverse = sync.is_rate_negative();
        let turn = CoreQuat::from_yaw_pitch_roll(facing.to_angle(), 0.0, 0.0);
        let (goal, rotation) = if sync.is_rate_positive() {
            let Some(partner) = frame.objects.entity(bound) else {
                continue;
            };
            let (Ok((own, _)), Ok((other, _)), Ok(partner_place)) =
                (models.get(c.held), models.get(partner), frame.places.get(partner))
            else {
                continue;
            };
            let Some((position, rotation)) = own.posed.root_node else {
                continue;
            };
            let Some(hook) = other.posed.crust_nodes.iter().position(|(id, _)| *id == HOOK_ID) else {
                continue;
            };
            let hook = NodePlace {
                position: other.posed.crust_nodes[hook].1,
                rotation: other.posed.crust_turns.get(hook).copied().unwrap_or(CoreQuat::IDENTITY),
            };
            sync.adjust_root_motion(
                dt,
                model,
                hook,
                NodePlace { position, rotation },
                partner_place.orientation,
            )
        } else if reverse {
            let (goal, rotation, _) = sync.step_to_goal(dt, model, (left, turn), -1.0);
            (goal, rotation)
        } else {
            continue;
        };
        let goal = goal.glam();
        let ground = frame.ground.as_deref().and_then(Ground::walk);
        let placed = if frame.plain(c.object, c.held) {
            let z = ground.map_or(start.z, |g| g.walk_height(start.to_array(), [goal.x, goal.y]));
            plain_placement(goal.core(), z).glam()
        } else if let (Some(ground), Some(walker)) = (ground, walker.as_deref_mut()) {
            Move {
                ground,
                tables,
                object: c.object,
                at: start,
                dt,
            }
            .feet(&frame, &mut sweep, walker, goal.truncate())
        } else {
            goal
        };
        let turned = paragon_core::ai::movement::root_motion::applied_orientation(CoreVec3::from_angle(rotation.yaw()));
        turn_walker(walker.as_deref_mut(), turned);
        sweep.positions.insert(c.object, placed.core());
        let ground_z = ground.map_or(placed.z, |g| g.height(placed.to_array()));
        frame.write(c.held, Some(placed), turned);
        if reverse
            && sync
                .step_to_goal(dt, model, (CoreVec3::new(left.x, left.y, ground_z), turn), -1.0)
                .2
        {
            let effects = sync.set_rate(0.0);
            if effects.clear_root_motion_flags {
                state.sync_requests.push(SyncRequest::ClearRootMotionFlags(c.object));
            }
            if let Some(partner) = effects.unlink.and_then(|id| frame.objects.entity(id))
                && let Ok(mut partner) = aligns.get_mut(partner)
            {
                partner.partner = None;
            }
        }
    }
    updated.clear();
}

type Drawings<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        &'static crate::scripting::Draws,
        Option<&'static crate::creature::update_gate::UpdateGate>,
    ),
    Without<crate::conversation::cutscene::Acting>,
>;

/// What the root motion reads before stepping records.
#[derive(SystemParam)]
struct Placed<'w, 's> {
    time: Option<Res<'w, Time>>,
    creatures: Drawings<'w, 's>,
    ids: Query<'w, 's, &'static ObjectId>,
    walkers: Query<'w, 's, &'static Walker>,
    places: Query<'w, 's, &'static Place>,
}

struct Creature {
    entity: Entity,
    held: Entity,
    object: u32,
    at: Transform,
    facing: Option<CoreVec3>,
    dt: Option<f32>,
}

fn located(drawn: &Transform, place: &Place) -> Transform {
    drawn
        .with_translation(place.position.glam())
        .with_rotation(crate::vector::yaw_rotation(place.orientation))
}

fn turn_walker(walker: Option<&mut Walker>, orientation: CoreVec3) {
    if let Some(walker) = walker {
        walker.orientation = orientation;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::rules;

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
    fn the_placement_system_writes_the_pose_to_the_rules_object() {
        let (mut world, object, _) = moving_creature();
        world.init_resource::<CapsuleBodies>();
        world.init_resource::<SyncRootMotionOut>();
        let mut schedule = Schedule::default();
        schedule.add_systems((step_records, read_capsules, apply, apply_sync).chain());
        schedule.run(&mut world);
        let place = world.get::<Place>(object).unwrap();
        assert!((place.position.x - 0.1).abs() < 1e-6);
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
