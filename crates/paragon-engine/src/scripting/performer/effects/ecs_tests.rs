use super::*;
use crate::scripting::rules;
use paragon_core::game::commands::{CommandData, EXECUTE_EFFECT};
use paragon_core::game::effects::animation::EFFECT_KNOCKDOWN;
use paragon_core::game::effects::sync_pair::Released;
use paragon_core::world::state::object::ObjectType;
use paragon_core::world::state::timer::WorldClock;

#[test]
fn pose_impacts_match_core_queue_order_without_an_install() {
    use paragon_core::game::combat::ability::animation_impact;
    use paragon_core::scripting::events::{EventData, Queued};
    let make = || {
        let mut world = paragon_core::world::World::default();
        let object = world.add(
            ObjectType::Creature,
            "caster",
            "",
            world.module(),
            paragon_core::math::Vec3::ZERO,
        );
        world.store_property(
            object,
            paragon_core::game::combat::HEALTH,
            paragon_core::world::properties::PropertyValue::Current,
            5.0,
        );
        let cast = &mut world.creature_mut(object).unwrap().cast;
        cast.ability = 5;
        cast.target = object;
        world.add_command(
            object,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..default()
            },
        );
        assert!(paragon_core::game::effects::animation::begin_execute_effect(
            &mut world, object
        ));
        world.add_event_now(object, EventData::new(10));
        world.queue_to(
            object,
            Queued {
                at: world.world_ms() + 5,
                event: EventData::new(11),
                script: None,
            },
        );
        (world, object)
    };
    let (mut expected, object) = make();
    for text in ["Left", "hit", ""] {
        assert!(animation_impact(
            &mut expected,
            &paragon_core::game::NoTables,
            object,
            text
        ));
    }
    let (made, id) = make();
    assert_eq!(id, object);
    let mut app = App::new();
    rules::rules_into(app.world_mut(), made);
    let index =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-pose-install"), None, None).unwrap();
    app.insert_resource(crate::world::level::Install(std::sync::Arc::new(index)))
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_message::<Released>()
        .add_systems(Update, effect_poses);
    let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
    let now = app.world().resource::<WorldClock>().now as f32;
    performer.pose = Some(Pose {
        kind: EFFECT_KNOCKDOWN,
        row: 148,
        step_end: Some(now + 1.0),
        ending: None,
        clip: PoseClip::new(
            vec![(0.0, "Left".into()), (0.0, "hit".into()), (0.0, String::new())],
            1.0,
            false,
            now,
        ),
    });
    performer.borrowed = Some("sync-tree".into());
    let drawing = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        object,
        (
            performer,
            AnimationPlayer::default(),
            ClipSet::new(),
            crate::world::level::Walker::default(),
            AnimationGraphHandle::default(),
            crate::world::level::ClipRest(default(), Vec3::ONE, default()),
            crate::world::level::ClipTree {
                appearance: 0,
                gender: 0,
            },
            Transform::IDENTITY,
        ),
    );
    app.world_mut().write_message(Released {
        holder: object,
        tree: Some("sync-tree".into()),
        pause: false,
    });
    for tick in 0..2 {
        app.update();
        let mut performer = app.world_mut().get_mut::<Performer>(drawing).unwrap();
        if tick == 0 {
            assert!(performer.borrowed.is_none());
            performer.borrowed = Some("sync-tree".into());
        } else {
            assert_eq!(performer.borrowed.as_deref(), Some("sync-tree"));
        }
        let actual = rules::rules(app.world());
        assert_eq!(
            actual.creature(object).unwrap().cast.hits,
            expected.creature(object).unwrap().cast.hits
        );
        let actual_events = actual.pending_events();
        let expected_events = expected.pending_events();
        assert_eq!(actual_events.len(), expected_events.len());
        for ((actual_to, actual), (expected_to, expected)) in actual_events.into_iter().zip(expected_events) {
            assert_eq!(
                (actual_to, actual.at, &actual.event, &actual.script),
                (expected_to, expected.at, &expected.event, &expected.script)
            );
        }
    }
}

/// Starting the native effect command must preserve its sub-action, restart its pending death, and leave a
/// command already under way alone on the next turn.
#[test]
fn effect_start_matches_core_and_runs_once() {
    let mut expected = paragon_core::world::World::default();
    let object = expected.add(
        ObjectType::Creature,
        "c",
        "",
        expected.module(),
        paragon_core::math::Vec3::ZERO,
    );
    expected.add_command(
        object,
        CommandData {
            kind: EXECUTE_EFFECT,
            ..default()
        },
    );
    expected.set_pending_death(object, object, None);
    let mut app = App::new();
    let mut made = paragon_core::world::World::default();
    let actual = made.add(
        ObjectType::Creature,
        "c",
        "",
        made.module(),
        paragon_core::math::Vec3::ZERO,
    );
    assert_eq!(actual, object);
    made.add_command(
        object,
        CommandData {
            kind: EXECUTE_EFFECT,
            ..default()
        },
    );
    made.set_pending_death(object, object, None);
    rules::rules_into(app.world_mut(), made);
    app.insert_resource(crate::scripting::world_pass::PassCreature {
        id: object,
        ..default()
    })
    .add_systems(Update, begin_effect_command);
    assert!(paragon_core::game::effects::animation::begin_execute_effect(
        &mut expected,
        object
    ));
    for _ in 0..2 {
        app.update();
        let actual = rules::rules(app.world());
        assert_eq!(actual.pending_death(object), expected.pending_death(object));
        let actual = actual.orders(object).unwrap();
        let wanted = expected.orders(object).unwrap();
        assert_eq!(
            actual.current.as_ref().map(|c| c.id),
            wanted.current.as_ref().map(|c| c.id)
        );
        assert_eq!(
            actual.sub_actions.saved(actual.current.as_ref().unwrap()),
            wanted.sub_actions.saved(wanted.current.as_ref().unwrap())
        );
    }
}

/// When the world is paused or held (`!world.world_runs()`), `effect_poses` must not advance poses or mutate
/// command queues, while still draining and applying pending `Released` messages cleanly.
#[test]
fn effect_poses_gates_on_world_runs_while_still_handling_releases() {
    let mut world = paragon_core::world::World::default();
    let creature = world.add(
        ObjectType::Creature,
        "c",
        "",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let placeable = world.add(
        ObjectType::Placeable,
        "p",
        "",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    world.add_command(
        placeable,
        CommandData {
            kind: EXECUTE_EFFECT,
            ..default()
        },
    );
    world.set_paused(true, false);

    let index =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-pose-paused"), None, None).unwrap();
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.insert_resource(crate::world::level::Install(std::sync::Arc::new(index)))
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_message::<Released>()
        .add_systems(Update, effect_poses);

    let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
    performer.borrowed = Some("sync-tree".into());
    let drawing = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        creature,
        (
            performer,
            AnimationPlayer::default(),
            ClipSet::new(),
            crate::world::level::Walker::default(),
            AnimationGraphHandle::default(),
            crate::world::level::ClipRest(default(), Vec3::ONE, default()),
            crate::world::level::ClipTree {
                appearance: 0,
                gender: 0,
            },
            Transform::IDENTITY,
        ),
    );
    app.world_mut().write_message(Released {
        holder: creature,
        tree: Some("sync-tree".into()),
        pause: false,
    });

    app.update();
    assert!(
        app.world().get::<Performer>(drawing).unwrap().borrowed.is_none(),
        "pending Released message must still be handled while paused"
    );
    let orders = rules::rules(app.world()).orders(placeable).unwrap();
    assert!(
        orders.current.is_none() && orders.commands.len() == 1,
        "paused world must not pop queued ExecuteEffect command"
    );

    rules::rules_mut(app.world_mut()).set_paused(false, false);
    app.update();
    let orders = rules::rules(app.world()).orders(placeable).unwrap();
    assert!(
        orders.current.as_ref().is_some_and(|c| c.kind == EXECUTE_EFFECT) && orders.commands.is_empty(),
        "unpaused world pops queued ExecuteEffect on unbodied placeable"
    );
}

#[test]
fn exit_pose_uses_the_first_death_even_if_invalid_or_its_creator_is_missing() {
    use paragon_core::game::combat::combat_data::WeaponSet;
    use paragon_core::game::effects::EffectData;

    for (missing, seconds) in [(false, 3.0), (true, 1.0)] {
        let (mut app, drawing, id) = crate::scripting::performer::tests_support::pose_app();
        let world = rules::rules_mut(app.world_mut());
        let hero = world.hero();
        world
            .creature_mut(hero)
            .unwrap()
            .combat
            .set_weapon_set(WeaponSet::OneWeapon);
        world.store_property(
            id,
            paragon_core::game::combat::HEALTH,
            paragon_core::world::properties::PropertyValue::Current,
            5.0,
        );
        for (creator, invalid) in [
            (if missing { u32::MAX } else { hero }, true),
            (if missing { hero } else { id }, false),
        ] {
            world.effects_mut(id).unwrap().with_invalid_mut().push(EffectData {
                kind: 7,
                creator,
                invalid,
                ..default()
            });
        }
        world.add_command(
            id,
            CommandData {
                kind: EXECUTE_EFFECT,
                ..default()
            },
        );
        assert!(paragon_core::game::effects::animation::begin_execute_effect(world, id));
        let now = world.clock().now as f32;
        app.add_message::<Released>().add_systems(Update, effect_poses);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(drawing).unwrap();
            performer.clips.insert(364, (AnimationNodeIndex::new(2), 2.0));
            performer.pose = Some(Pose {
                kind: EFFECT_KNOCKDOWN,
                row: 148,
                step_end: None,
                ending: None,
                clip: default(),
            });
        }
        app.update();
        let pose = app.world().get::<Performer>(drawing).unwrap().pose.as_ref().unwrap();
        assert_eq!(pose.row, 152);
        // The step length is whole milliseconds made seconds (core's `ms_seconds`), so within a float's step.
        assert!(
            pose.ending.is_some_and(|end| (end - (now + seconds)).abs() < 1e-5),
            "{:?}",
            pose.ending
        );
    }
}

/// `ApplyAnimationPlacement` (0x007A3370) clears the movement controller's desired facing where its placement turns
/// the creature (`SetDesiredFacing` of the zero vector at 0x007A33CB), whoever plays the placed clip, and leaves it
/// where the placement only moves it.
#[test]
fn a_placement_that_turns_its_creature_clears_the_desired_facing() {
    use paragon_core::game::sync::Placement;
    for (facing, cleared) in [(Some(90.0), true), (None, false)] {
        let (mut app, drawing, _) = crate::scripting::performer::tests_support::pose_app();
        let install = app.world().resource::<crate::world::level::Install>().0.clone();
        let tree = *app.world().get::<crate::world::level::ClipTree>(drawing).unwrap();
        app.world_mut()
            .get_mut::<crate::world::level::Walker>(drawing)
            .unwrap()
            .desired_facing = paragon_core::math::Vec3::X;
        let placed = Placement {
            position: Some(paragon_core::math::Vec3::X),
            facing,
            percentage: 0.25,
        };
        let performer = app.world().get::<Performer>(drawing).unwrap();
        let write = start_motion(
            drawing,
            &install,
            &tree,
            performer,
            152,
            1.0,
            Vec3::ZERO,
            paragon_core::math::Vec3::Y,
            Some(placed),
        );
        write(app.world_mut());
        let left = app
            .world()
            .get::<crate::world::level::Walker>(drawing)
            .unwrap()
            .desired_facing;
        assert_eq!(left == paragon_core::math::Vec3::ZERO, cleared, "facing {facing:?}");
    }
}
