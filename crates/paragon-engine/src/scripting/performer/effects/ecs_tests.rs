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
        ending: false,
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
        if tick == 1 {
            // The final impact still lands on the tick the owner's step finished the command.
            let mut performer = app.world_mut().get_mut::<Performer>(drawing).unwrap();
            performer.pose.as_mut().unwrap().clip = PoseClip::new(vec![(0.0, "Left".into())], 1.0, false, now);
            assert!(animation_impact(
                &mut expected,
                &paragon_core::game::NoTables,
                object,
                "Left"
            ));
            assert!(paragon_core::game::effects::animation::end_execute_effect(
                rules::rules_mut(app.world_mut()),
                &paragon_core::game::NoTables,
                object,
            ));
        }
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

/// When the creature whose turn it is is inactive (made so earlier in its own update, its heartbeat's
/// SetObjectActive(FALSE)), its queued ExecuteEffect shall stay queued, posed or not: the step returns before it starts
/// the next command. [CCObject::StepCommands 0x0073D320 (`CMP byte ptr [ESI + 0x2c5], 0x0 / JZ 0x0073d44f`, before
/// StartNextCommand 0x0073C7D0)]
#[test]
fn an_inactive_creatures_queued_execute_effect_is_not_begun() {
    let mut made = paragon_core::world::World::default();
    let object = made.add(
        ObjectType::Creature,
        "c",
        "",
        made.module(),
        paragon_core::math::Vec3::ZERO,
    );
    made.add_command(
        object,
        CommandData {
            kind: EXECUTE_EFFECT,
            ..default()
        },
    );
    made.activity_mut(object).unwrap().active = false;
    let mut app = App::new();
    rules::rules_into(app.world_mut(), made);
    app.insert_resource(crate::scripting::world_pass::PassCreature {
        id: object,
        ..default()
    })
    .add_systems(Update, begin_effect_command);
    app.update();
    let orders = rules::rules(app.world()).orders(object).unwrap();
    assert!(orders.current.is_none(), "nothing begun");
    assert_eq!(orders.commands.len(), 1, "the ExecuteEffect still queued");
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
        orders.current.is_none() && orders.commands.len() == 1,
        "a placeable's ExecuteEffect is begun by its own update's step, not by the poses"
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
        // The body plays the knockdown's fall, whose TransitionTo is the way out (`GetPlayingAnimation` 0x006956B0).
        let mut rows = paragon_core::animation::playing::PlayingRows::default();
        rows.play(148, None);
        let body = world.entity_of(id).unwrap();
        app.world_mut().entity_mut(body).insert(rows);
        app.add_message::<Released>().add_systems(Update, effect_poses);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(drawing).unwrap();
            performer.clips.insert(364, (AnimationNodeIndex::new(2), 2.0));
            performer.pose = Some(Pose {
                kind: EFFECT_KNOCKDOWN,
                row: 148,
                ending: false,
                clip: default(),
            });
        }
        let orders = rules::rules(app.world()).orders(id).unwrap();
        let mut step = orders.sub_actions.saved(orders.current.as_ref().unwrap()).remove(0);
        step.data.set_int(0, EFFECT_KNOCKDOWN);
        rules::with_tables(app.world_mut(), |game| {
            game.world.restore_commands(
                id,
                Some(CommandData {
                    kind: EXECUTE_EFFECT,
                    ..default()
                }),
                vec![],
                Some(vec![step]),
            );
            paragon_core::game::carry_out::step_object_commands(game, id, 50.0);
            let step = game.world.orders(id).unwrap().sub_actions.kept_effect().unwrap();
            assert_eq!(step.length_ms, (seconds * 1000.0) as i32);
        });
        app.update();
        // The way out is played through the creature's one play (`PlayClipOnce` 0x007A5E80 to `PlayClipTimed`
        // 0x007A4D50, its record's share 0.25: blend 3.0).
        let played: Vec<_> = rules::rules(app.world())
            .told_iter::<paragon_core::animation::play::Played>()
            .map(|p| (p.row, p.blend))
            .collect();
        assert_eq!(played, [(152, 3.0)], "clip_sites: the way out is core's play");
        let pose = app.world().get::<Performer>(drawing).unwrap().pose.as_ref().unwrap();
        assert_eq!(pose.row, 152);
        assert!(pose.ending);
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

/// Sub-action 51 takes up an effect's pose through the creature's one play: its one-shot, its int 3 clear, played
/// placed (`PlayEffectOneShotPlaced` 0x007A7290 to `PlayClipTimed` 0x007A4D50, the record's share 0.25: blend 3.0), not
/// at the host's own blend (`ExecuteEffect` 0x007AAC10, Game/CSSubActionHandler.cpp:4025).
#[test]
fn clip_sites_an_effects_start_plays_through_the_creatures_play() {
    use paragon_core::game::effects::EffectData;
    let (mut app, drawing, id) = crate::scripting::performer::tests_support::pose_app();
    let world = rules::rules_mut(app.world_mut());
    world.store_property(
        id,
        paragon_core::game::combat::HEALTH,
        paragon_core::world::properties::PropertyValue::Current,
        5.0,
    );
    world.effects_mut(id).unwrap().with_invalid_mut().push(EffectData {
        kind: EFFECT_KNOCKDOWN,
        animation: 152,
        priority: 10,
        ..default()
    });
    world.add_command(
        id,
        CommandData {
            kind: EXECUTE_EFFECT,
            ..default()
        },
    );
    assert!(paragon_core::game::effects::animation::begin_execute_effect(world, id));
    let mut rows = paragon_core::animation::playing::PlayingRows::default();
    // This effect has no lender. Its start releases a borrowed tree, so give the body its own rise node.
    rows.trees_mut().add("pose");
    rows.play(paragon_core::game::performing::PAUSE_ROW, None);
    let body = world.entity_of(id).unwrap();
    {
        let mut performer = app.world_mut().get_mut::<Performer>(drawing).unwrap();
        performer.clips.follow(rows.trees(), |_, _| None);
        performer.clips.insert(152, (AnimationNodeIndex::new(2), 1.0));
    }
    app.world_mut().entity_mut(body).insert(rows);
    app.add_message::<Released>().add_systems(Update, effect_poses);
    app.update();
    let played: Vec<_> = rules::rules(app.world())
        .told_iter::<paragon_core::animation::play::Played>()
        .map(|p| (p.row, p.blend))
        .collect();
    let pose = app
        .world()
        .get::<Performer>(drawing)
        .unwrap()
        .pose
        .as_ref()
        .map(|p| p.row);
    assert_eq!((played, pose), (vec![(152, 3.0)], Some(152)));
}
