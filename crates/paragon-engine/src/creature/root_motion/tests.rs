use super::clip::{gad, record_clip, totals};
use super::frame::{SteppedRecords, apply, step_records};
use super::placement::{CapsuleBodies, read_capsules};
use super::sync::{SyncRootMotionOut, apply_sync};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::ai::movement::root_motion::{Clip, GobClip, Record};
use paragon_core::animation::sync_align::SyncRequest;
use paragon_core::game::combat::CreatureData;
use paragon_core::math::Vec3 as CoreVec3;
use paragon_core::world::resources::SyncRequests;
use paragon_core::world::state::{
    object::place::Place,
    object_table::{ObjectId, Objects},
    timer::WorldClock,
};
use std::sync::Arc;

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
pub(super) fn moving_creature() -> (World, Entity, u32) {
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
    let object = world.resource::<Objects>().entity(id).unwrap();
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
    let pose = records.creatures[0].1;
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
fn a_later_root_motion_sweeps_against_the_leaders_new_place() {
    use crate::movement::ground::Ground;
    use crate::world::level::hero::Walker;
    use paragon_core::world::state::object::ObjectType;

    let follow = |leader_moves| {
        let mut rules = paragon_core::world::World::default();
        let area = rules.add(ObjectType::Area, "area", "", rules.module(), CoreVec3::ZERO);
        let lead = rules.add(ObjectType::Creature, "lead", "", area, CoreVec3::ZERO);
        let rear = rules.add(ObjectType::Creature, "rear", "", area, CoreVec3::ZERO);
        let radius = paragon_core::world::placement::controller_of(&rules, &paragon_core::game::NoTables, lead).radius;
        let gap = 2.0 * radius + 0.2;
        for (id, start) in [(lead, CoreVec3::X * gap), (rear, CoreVec3::ZERO)] {
            rules.place_mut(id).unwrap().position = start;
            rules.activity_mut(id).unwrap().active = true;
            let c = rules.creature_mut(id).unwrap();
            c.controller.included = Some(true);
            if id == rear || leader_moves {
                c.root_motion = Record::start(Clip(Arc::new(MovingClip)), start, CoreVec3::Y, 1.0, 1.0, 1.0);
            }
        }
        let mut world = World::new();
        rules::rules_into(&mut world, rules);
        // Reverse drawing order. The leader has the lower object id and moves first.
        for id in [rear, lead] {
            crate::scripting::objects::spawn_drawing(&mut world, id, (Walker::default(), Transform::IDENTITY));
        }
        let mut time = Time::<()>::default();
        time.advance_by(std::time::Duration::from_millis(500));
        world.insert_resource(time);
        world.insert_resource(Ground::test_slope(0.0));
        world.init_resource::<SteppedRecords>();
        world.init_resource::<CapsuleBodies>();
        world.init_resource::<SyncRootMotionOut>();
        let mut schedule = Schedule::default();
        schedule.add_systems((step_records, read_capsules, apply).chain());
        schedule.run(&mut world);
        let rules = rules::rules(&world);
        (
            rules.place(lead).unwrap().position.x - gap,
            rules.place(rear).unwrap().position.x,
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

#[test]
fn a_throttled_record_hears_its_request_without_stepping() {
    let (mut world, object, id) = moving_creature();
    world
        .get_mut::<CreatureData>(object)
        .unwrap()
        .root_motion
        .run_without_clip();
    let drawing = world
        .query::<(Entity, &crate::scripting::Draws)>()
        .single(&world)
        .unwrap()
        .0;
    world
        .entity_mut(drawing)
        .insert(crate::creature::update_gate::UpdateGate::default());
    world
        .resource_mut::<SyncRequests>()
        .0
        .push(SyncRequest::ClearRootMotionFlags(id));
    world.run_system_once(step_records).unwrap();
    assert!(!world.get::<CreatureData>(object).unwrap().root_motion.is_lunging());
    assert!(world.resource::<SteppedRecords>().creatures.is_empty());
    assert!(world.resource::<SyncRequests>().0.is_empty());
}

#[test]
fn a_held_world_preserves_requests_and_the_record() {
    let (mut world, object, id) = moving_creature();
    world
        .get_mut::<CreatureData>(object)
        .unwrap()
        .root_motion
        .run_without_clip();
    world.resource_mut::<WorldClock>().set_held(true);
    world
        .resource_mut::<SyncRequests>()
        .0
        .push(SyncRequest::ClearRootMotionFlags(id));
    world.run_system_once(step_records).unwrap();
    assert!(world.get::<CreatureData>(object).unwrap().root_motion.is_lunging());
    assert!(world.resource::<SteppedRecords>().creatures.is_empty());
    assert_eq!(world.resource::<SyncRequests>().0.len(), 1);
}

#[test]
fn idle_record_does_not_dirty_creature_data() {
    #[derive(Resource, Default)]
    struct Seen(usize);
    let mut core = paragon_core::world::World::default();
    let id = core.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "idle",
        "",
        core.module(),
        CoreVec3::ZERO,
    );
    let mut app = App::new();
    rules::rules_into(app.world_mut(), core);
    let object = app.world().resource::<Objects>().entity(id).unwrap();
    app.world_mut()
        .spawn((Transform::IDENTITY, crate::scripting::Draws(object)));
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(16));
    app.insert_resource(time);
    app.init_resource::<SteppedRecords>();
    app.init_resource::<Seen>();
    app.add_systems(
        Update,
        (
            step_records,
            |changed: Query<(), Changed<CreatureData>>, mut seen: ResMut<Seen>| {
                seen.0 = changed.iter().count();
            },
        )
            .chain(),
    );
    app.update();
    app.update();
    assert_eq!(app.world().resource::<Seen>().0, 0);
    assert!(app.world().resource::<SteppedRecords>().creatures.is_empty());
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
    let at = |playhead: f32| {
        Some((
            CoreVec3::from_array(gad.travel()),
            gad.position_at(playhead).map(CoreVec3::from_array),
        ))
    };
    let travel_left = paragon_core::ai::movement::stop_clip_travel_left;
    let whole = travel_left(true, 3.0, at(0.0));
    let half = travel_left(true, 3.0, at(gad.length() / 2.0));
    assert!((whole - 0.813).abs() < 0.02, "{whole}");
    assert!(half < whole && half > 0.0, "{half}");
    assert_eq!(travel_left(true, 0.0, at(0.0)), 0.0);
    assert_eq!(travel_left(true, 3.0, None), 0.0);
}

/// Regression: a dying creature (`HP == 0` while still with `PendingDeath`, before death clip event `0x23` sets
/// `placement.manual = true`) still has a standing physics controller (`controller_stands() == true`), so its `.gad`
/// root motion must sweep through the capsule controller and stop at a wall instead of falling through `step_plain`
/// to uncollided `plain_placement`.
#[test]
fn dying_creature_root_motion_collides_with_wall_until_controller_off() {
    use crate::movement::ground::Ground;
    use crate::world::level::hero::Walker;
    use paragon_core::world::state::death_effect::PendingDeath;
    use paragon_core::world::state::object::ObjectType;

    // Floor at z = 0 plus a solid wall across x in [0.5, 1.5], z in [0, 3].
    let ground = Ground::empty_static();
    ground.add_trees(&[paragon_assets::TreeActor {
        objects: Arc::new(vec![
            paragon_assets::TreeObject {
                kind: 2,
                position: [0.0, 0.0, -0.5],
                dimensions: [20.0, 20.0, 0.5],
                angles: [0.0; 3],
            },
            paragon_assets::TreeObject {
                kind: 2,
                position: [1.0, 0.0, 1.5],
                dimensions: [0.5, 10.0, 1.5],
                angles: [0.0; 3],
            },
        ]),
        at: [0.0; 3],
        yaw: 0.0,
        scale: 1.0,
    }]);

    let mut core = paragon_core::world::World::default();
    let area = core.add(ObjectType::Area, "a", "a", core.module(), CoreVec3::ZERO);
    let id = core.add(ObjectType::Creature, "sentinel", "", area, CoreVec3::ZERO);
    core.activity_mut(id).unwrap().active = true;
    // Mark creature dead (HP = 0) AND actively dying (with `PendingDeath`), so `has_controller() == false`
    // while `controller_stands() == true`.
    core.store_property(
        id,
        paragon_core::game::combat::HEALTH,
        paragon_core::world::properties::PropertyValue::Current,
        0.0,
    );
    core.set_pending_death(id, 0);
    // `.gad` root motion translating +1.0 m along +X over 1.0 s (right through the wall at x = 0.5).
    core.creature_mut(id).unwrap().root_motion =
        Record::start(Clip(Arc::new(MovingClip)), CoreVec3::ZERO, CoreVec3::Y, 1.0, 1.0, 1.0);

    let mut world = World::new();
    rules::rules_into(&mut world, core);
    let object = world.resource::<Objects>().entity(id).unwrap();
    world.spawn((Transform::IDENTITY, crate::scripting::Draws(object), Walker::default()));
    world.insert_resource(ground);
    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(800));
    world.insert_resource(time);
    world.init_resource::<SteppedRecords>();
    world.init_resource::<CapsuleBodies>();
    world.init_resource::<SyncRootMotionOut>();

    let mut schedule = Schedule::default();
    schedule.add_systems((step_records, read_capsules, apply, apply_sync).chain());
    schedule.run(&mut world);

    let pos_before_0x23 = world.get::<Place>(object).unwrap().position;
    assert!(
        pos_before_0x23.x < 0.5,
        "dying creature with standing controller must collide with wall at x=0.5, got {pos_before_0x23:?}"
    );

    // Once event 0x23 (`controller_off`) sets `placement.manual = true`, plain placement takes over.
    world.get_mut::<Place>(object).unwrap().placement.manual = true;
    world
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(200));
    schedule.run(&mut world);
    let pos_after_0x23 = world.get::<Place>(object).unwrap().position;
    assert!(
        pos_after_0x23.x > 0.9,
        "after event 0x23 sets manual placement, root motion places plainly at goal, got {pos_after_0x23:?}"
    );
    assert_eq!(world.get::<PendingDeath>(object).unwrap().killer, 0);
}

/// Regression for ogre deathblow vibration: when `apply_sync` read `own.posed.root_node` from `places_to_world`
/// (which captured a 1-frame-stale `GlobalTransform` before `PostUpdate` propagation), a nonzero local root-bone
/// offset produced an undamped period-6 oscillation `e_t = e_{t-1} - e_{t-2}`, and also ran while tactically paused.
/// Computing current-frame transforms via `TransformHelper` eliminates the feedback loop and `clock.paused()` halts
/// sync motion cleanly.
#[test]
fn apply_sync_stays_steady_without_stale_global_transform_oscillation_and_stops_when_paused() {
    use crate::creature::model_parts::CrustHook;
    use crate::scripting::performer::places::{NamedNode, draw_places};
    use paragon_core::animation::sync_align::{HOOK_ID, SyncAlign};
    use paragon_core::world::state::object::ObjectType;

    let mut core = paragon_core::world::World::default();
    let area = core.add(ObjectType::Area, "area", "", core.module(), CoreVec3::ZERO);
    let attacker = core.add(ObjectType::Creature, "alistair", "", area, CoreVec3::new(0.0, 0.0, 0.0));
    let victim = core.add(ObjectType::Creature, "ogre", "", area, CoreVec3::new(2.0, 0.0, 0.0));

    let mut sync = SyncAlign::new(attacker);
    sync.bound = Some(victim);
    {
        let r = sync.record_mut();
        r.creature = Some(victim);
        r.attacker = true;
        r.rate = 100.0;
        r.reached = true;
        r.dwarf_offset = 1.0;
    }
    core.insert_part(attacker, sync);
    // Deliberately seed stale `posed` data from a prior frame; live child transforms must take precedence.
    core.model_state_mut(attacker).unwrap().posed.root_node =
        Some((CoreVec3::new(-9.0, 0.0, 0.0), paragon_core::math::Quat::IDENTITY));
    core.model_state_mut(victim)
        .unwrap()
        .posed
        .crust_nodes
        .push((HOOK_ID, CoreVec3::new(9.0, 0.0, 0.0)));

    let mut world = World::new();
    rules::rules_into(&mut world, core);
    let attacker_obj = world.resource::<Objects>().entity(attacker).unwrap();
    let victim_obj = world.resource::<Objects>().entity(victim).unwrap();

    // Attacker drawing with a nonzero animated `root` bone offset (e.g. climbing onto the ogre's chest).
    let attacker_draw =
        crate::scripting::objects::spawn_drawing(&mut world, attacker, Transform::from_xyz(0.0, 0.0, 0.0));
    world.spawn((
        ChildOf(attacker_draw),
        NamedNode::Root,
        Transform::from_xyz(0.6, 0.25, 0.0),
        GlobalTransform::IDENTITY,
    ));
    let victim_draw = crate::scripting::objects::spawn_drawing(&mut world, victim, Transform::from_xyz(2.0, 0.0, 0.0));
    world.spawn((
        ChildOf(victim_draw),
        CrustHook(HOOK_ID as u8),
        Transform::from_xyz(0.1, 0.2, 0.0),
        GlobalTransform::IDENTITY,
    ));

    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(16));
    world.insert_resource(time);
    world.init_resource::<SteppedRecords>();
    world.init_resource::<CapsuleBodies>();
    world.init_resource::<SyncRootMotionOut>();

    let mut schedule = Schedule::default();
    schedule.add_systems((step_records, read_capsules, apply, apply_sync, draw_places).chain());

    // Expected steady position: hook_world (2.1, 0.2) - root_local_offset (0.6, 0.25) = (1.5, -0.05).
    let expected = CoreVec3::new(1.5, -0.05, 0.0);
    for frame in 0..8 {
        schedule.run(&mut world);
        let pos = world.get::<Place>(attacker_obj).unwrap().position;
        assert!(
            (pos - expected).length() < 1e-4,
            "frame {frame}: expected steady {expected:?}, got {pos:?}"
        );
    }

    // While tactically paused, moving the victim hook must not move the attacker at all.
    paragon_core::world::World::from_ecs_mut(&mut world).set_paused(true, false);
    world.get_mut::<Transform>(victim_draw).unwrap().translation.x = 10.0;
    schedule.run(&mut world);
    let pos_paused = world.get::<Place>(attacker_obj).unwrap().position;
    assert!(
        (pos_paused - expected).length() < 1e-4,
        "paused sync must not move attacker, got {pos_paused:?}"
    );

    // ApplyRootMotion (0x006A3150) passes a sync destination to MoveTo too. A path along Y takes
    // the step along Y even when the hook moved along X and the animation has no gob translation.
    paragon_core::world::World::from_ecs_mut(&mut world).set_paused(false, false);
    world.insert_resource(crate::movement::ground::Ground::empty_static());
    let walker = crate::world::level::hero::Walker {
        controller: paragon_core::ai::movement::movement_controller::MovementController {
            motion: paragon_core::ai::movement::Motion::Moving,
            path: vec![expected, expected + CoreVec3::Y * 20.0],
            next: 1,
            ..default()
        },
        ..default()
    };
    world.entity_mut(attacker_draw).insert(walker);
    schedule.run(&mut world);
    let walked = world.get::<Place>(attacker_obj).unwrap().position;
    assert!(
        (walked.x - expected.x).abs() < 1e-4 && walked.y > expected.y,
        "{walked:?}"
    );
    let _ = victim_obj;
}

/// `MovementController::HardStop` (0x00A63AF0) resets the root motion only through `ClearTransition` (0x00A6A2B0), where
/// the clip held is the controller's transition clip: a hard stop of a creature with no transition held leaves the
/// clip it holds (a knockback's, an effect's) to run on.
#[test]
fn an_idle_hard_stop_keeps_the_effect_clip() {
    let (mut world, owner, _) = moving_creature();
    let drawing = world
        .query::<(Entity, &crate::scripting::Draws)>()
        .single(&world)
        .unwrap()
        .0;
    let mut walker = crate::world::level::Walker::default();
    crate::scripting::performer::stops::hard_stop(&mut world.commands(), drawing, &mut walker);
    world.flush();
    assert!(
        world
            .get::<CreatureData>(owner)
            .unwrap()
            .root_motion
            .is_root_motion_clip_held()
    );
}

/// Tactical pause (`WorldClock::paused()`) must halt `step_records` just like `read_capsules` and `apply_sync` so root
/// motion timers neither advance nor expire while paused, and queued `SyncRequests` remain pending until unpause.
#[test]
fn step_records_halted_when_tactically_paused() {
    let (mut world, owner, _) = moving_creature();
    paragon_core::world::World::from_ecs_mut(&mut world).set_paused(true, false);
    let owner_id = world.get::<ObjectId>(owner).unwrap().0;
    world.resource_mut::<SyncRequests>().0.push(
        paragon_core::animation::sync_align::SyncRequest::ClearRootMotionFlags(owner_id),
    );
    let mut schedule = Schedule::default();
    schedule.add_systems(step_records);
    world
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(500));
    schedule.run(&mut world);

    assert!(
        world.resource::<SteppedRecords>().creatures.is_empty(),
        "step_records must not advance root motion while tactically paused"
    );
    assert_eq!(
        world.resource::<SyncRequests>().0.len(),
        1,
        "queued sync requests must stay pending while tactically paused"
    );
    assert!(
        world.get::<CreatureData>(owner).unwrap().root_motion.runs(),
        "root motion clip must remain active during tactical pause"
    );
}

/// `CCCreature::ApplyRootMotion` (0x006A3150) snaps the capsule `Place` to ground height and yaw-only orientation while
/// applying full 3D visual elevation (Z) and 3D orientation (slerped pitch/roll) onto the visual model root
/// (`FigureOf`/`Body`), smoothly lowering it back to ground during reverse sync before clearing `rate = 0`.
#[test]
fn apply_sync_preserves_3d_visual_elevation_and_orientation_and_lowers_on_reverse() {
    use crate::creature::figure::FigureOf;
    use crate::creature::model_parts::CrustHook;
    use crate::creature::tilt::Body;
    use crate::scripting::performer::places::{NamedNode, draw_places};
    use paragon_core::animation::sync_align::{HOOK_ID, SyncAlign};
    use paragon_core::world::state::object::ObjectType;

    let mut core = paragon_core::world::World::default();
    let area = core.add(ObjectType::Area, "area", "", core.module(), CoreVec3::ZERO);
    let victim = core.add(ObjectType::Creature, "victim", "", area, CoreVec3::new(0.0, 0.0, 0.0));
    let ogre = core.add(ObjectType::Creature, "ogre", "", area, CoreVec3::new(2.0, 0.0, 0.0));

    let mut sync = SyncAlign::new(victim);
    sync.bound = Some(ogre);
    {
        let r = sync.record_mut();
        r.creature = Some(ogre);
        // The partner's hook and the own root node `UpdateRecord` (0x007C17C0) finds: `SetRate` (0x007C1690) stores 0
        // for any rate while either is missing, which would end the reverse below before it began.
        r.a = Some(1);
        r.b = Some(1);
        r.rate = 20.0;
        r.reached = false;
        r.dwarf_offset = 1.0;
    }
    core.insert_part(victim, sync);

    let mut world = World::new();
    rules::rules_into(&mut world, core);
    let victim_obj = world.resource::<Objects>().entity(victim).unwrap();

    // Ground at Z = 0, while the ogre's grab hook is elevated to Z = 1.8. Start victim figure with a 3D slope pitch
    // to verify `apply_sync` reads and preserves 3D visual orientation while stepping toward the hook.
    world.insert_resource(crate::movement::ground::Ground::empty_static());
    let victim_draw = crate::scripting::objects::spawn_drawing(
        &mut world,
        victim,
        (
            Transform::from_xyz(0.0, 0.0, 0.0),
            crate::world::level::hero::Walker::default(),
        ),
    );
    let slope_pitch = Quat::from_rotation_x(0.45);
    let victim_figure = world
        .spawn((
            FigureOf(victim_draw),
            Body::default(),
            Transform::from_rotation(slope_pitch),
            ChildOf(victim_draw),
        ))
        .id();
    world.spawn((
        ChildOf(victim_figure),
        NamedNode::Root,
        Transform::IDENTITY,
        GlobalTransform::IDENTITY,
    ));

    let ogre_draw = crate::scripting::objects::spawn_drawing(&mut world, ogre, Transform::from_xyz(2.0, 0.0, 0.0));
    world.spawn((
        ChildOf(ogre_draw),
        CrustHook(HOOK_ID as u8),
        Transform::from_xyz(0.0, 0.0, 1.8),
        GlobalTransform::IDENTITY,
    ));

    let mut time = Time::<()>::default();
    time.advance_by(std::time::Duration::from_millis(16));
    world.insert_resource(time);
    world.init_resource::<SteppedRecords>();
    world.init_resource::<CapsuleBodies>();
    world.init_resource::<SyncRootMotionOut>();

    let mut schedule = Schedule::default();
    schedule.add_systems((step_records, read_capsules, apply, apply_sync, draw_places).chain());

    // Step 1: intermediate forward sync lifts visual Z > 0 and preserves non-zero slerped pitch while capsule stays on ground Z = 0.
    schedule.run(&mut world);
    let capsule = world.get::<Place>(victim_obj).unwrap().position;
    let body_step = *world.get::<Transform>(victim_figure).unwrap();
    assert!(
        capsule.z.abs() < 1e-4,
        "capsule must remain ground-snapped, got {capsule:?}"
    );
    assert!(
        body_step.translation.z > 0.05 && body_step.translation.z < 1.8,
        "forward sync step must lift visual Z above ground, got {:?}",
        body_step.translation
    );
    let (_, pitch_step, _) = body_step.rotation.to_euler(EulerRot::ZXY);
    assert!(
        pitch_step.abs() > 0.05,
        "visual model must preserve intermediate 3D pitch during step, got {pitch_step}"
    );

    // Reach full hook height Z = 1.8 while capsule stays on ground Z = 0.
    for _ in 0..80 {
        schedule.run(&mut world);
        if world
            .get::<SyncAlign>(victim_obj)
            .unwrap()
            .record()
            .is_some_and(|r| r.reached)
        {
            break;
        }
    }
    schedule.run(&mut world);
    let capsule = world.get::<Place>(victim_obj).unwrap().position;
    let body_lifted = *world.get::<Transform>(victim_figure).unwrap();
    assert!(
        capsule.z.abs() < 1e-4,
        "capsule must remain ground-snapped, got {capsule:?}"
    );
    assert!(
        (body_lifted.translation.z - 1.8).abs() < 1e-3,
        "visual model must reach full 3D lift Z = 1.8, got {:?}",
        body_lifted.translation
    );

    // Reverse sync steps smoothly down through intermediate Z rather than terminating immediately.
    world.get_mut::<SyncAlign>(victim_obj).unwrap().set_rate(-6.0);
    schedule.run(&mut world);
    let mid_tf = *world.get::<Transform>(victim_figure).unwrap();
    assert!(
        mid_tf.translation.z > 0.1 && mid_tf.translation.z < 1.8,
        "reverse sync must step smoothly downward from 3D lift, got {:?}",
        mid_tf.translation
    );
    assert!(
        world.get::<SyncAlign>(victim_obj).unwrap().is_rate_negative(),
        "reverse sync must stay active until visual model reaches ground Z"
    );

    // Once reverse sync finishes, rate clears to 0 and figure root resets cleanly to identity.
    for _ in 0..80 {
        schedule.run(&mut world);
        if !world.get::<SyncAlign>(victim_obj).unwrap().is_rate_negative() {
            break;
        }
    }
    assert!(!world.get::<SyncAlign>(victim_obj).unwrap().is_rate_negative());
    let final_tf = *world.get::<Transform>(victim_figure).unwrap();
    assert_eq!(final_tf.translation, Vec3::ZERO);
    assert_eq!(final_tf.rotation, Quat::IDENTITY);
}
