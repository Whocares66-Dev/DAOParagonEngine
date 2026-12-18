use super::*;
use crate::scripting::performer::tests_support::creature;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::game::commands::{CommandData, WAIT};
use paragon_core::math::Vec3;
use paragon_core::world::creature::setters::set_is_statue;
use paragon_core::world::state::object::ObjectType;

/// When a creature's command ends, its next twitch pass (`UpdateIdleTwitch` 0x006AB6E0, at its turn) shall take the
/// roll of its countdown that the end owes it (`EndShared` 0x00746900 calls `ResetTwitchCountdown` 0x006A59D0),
/// once: the pass after it owes none.
#[test]
fn a_creatures_twitch_pass_takes_the_roll_its_command_end_owes_it() {
    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-twitch-install"), None, None).unwrap();
    let install = std::sync::Arc::new(install);
    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
    let id = made.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), made);
    app.insert_resource(crate::world::level::Install(install))
        .init_resource::<Time>()
        .add_schedule(crate::scripting::world_pass::schedule(
            crate::scripting::world_pass::CreatureTwitch,
        ))
        .add_systems(crate::scripting::world_pass::CreatureTwitch, idle_twitch);
    let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
    {
        let w = rules::rules_mut(app.world_mut());
        w.orders_mut(id).unwrap().current = Some(CommandData {
            kind: WAIT,
            ..Default::default()
        });
        w.clear_all_commands(&paragon_core::game::NoTables, id);
        assert!(w.twitch_reset_due(id), "the end owes the roll");
    }
    app.world_mut()
        .insert_resource(crate::scripting::world_pass::PassCreature {
            id,
            entity: Some(creature),
            ..Default::default()
        });
    app.world_mut()
        .run_schedule(crate::scripting::world_pass::CreatureTwitch);
    assert!(
        !rules::rules(app.world()).twitch_reset_due(id),
        "taken at the creature's twitch pass"
    );
}

/// GetCurrentCommandType (0x0073C600) reads the current action, not the queue. While the creature is
/// still paused an order waiting for its first step does not stop the countdown (0x006AB738).
#[test]
fn an_idle_twitch_follows_an_order_that_has_not_started() {
    use crate::scripting::world_pass::PassCreature;
    use paragon_core::game::commands::PLAY_ANIMATION;
    let (mut app, drawing, id) = crate::scripting::performer::tests_support::pose_app();
    app.insert_resource(PassCreature {
        id,
        entity: Some(drawing),
        ..default()
    })
    .init_resource::<Time>()
    .add_systems(Update, idle_twitch);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(20));
    let w = rules::rules_mut(app.world_mut());
    w.activity_mut(id).unwrap().ai_level.level = 2;
    w.insert_twitch_countdown(id, 20);
    w.add_command(
        id,
        CommandData {
            kind: WAIT,
            ..default()
        },
    );
    rules::with_tables(app.world_mut(), |game| {
        paragon_core::animation::play::played(game.world, game.tables, id, 1, 1.0, -1.0, true);
    });
    app.update();
    let w = rules::rules(app.world());
    let queue = &w.orders(id).unwrap().commands;
    assert_eq!(queue.iter().map(|c| c.kind).collect::<Vec<_>>(), [WAIT, PLAY_ANIMATION]);
    assert!(queue[1].silent);
}

/// The statue byte a test's script sets in the next frame.
#[derive(Resource, Default)]
struct Asked(Option<bool>);

/// When a script makes a creature a statue in a frame, its drawing shall be marked a statue by that frame's end;
/// made a creature again in a later frame, it shall be unmarked by that frame's end. [`CCCreature::SetIsStatue`
/// 0x0069F4A0: the clips paused at 0x0069F4C9, unpaused at 0x0069F515, inside the call]
#[test]
fn a_statue_change_reaches_the_body_in_the_frame_it_is_made() {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (entity, id) = creature(&mut app);
    let ask = move |world: &mut World| {
        if let Some(statue) = world.resource_mut::<Asked>().0.take() {
            set_is_statue(rules::rules_mut(world), &paragon_core::game::NoTables, id, statue);
        }
    };
    app.add_message::<paragon_core::animation::play::RowPlay>()
        .init_resource::<Asked>()
        .add_systems(Update, (ask, statues, freeze_statues).chain());
    app.update();
    assert!(app.world().get::<Statue>(entity).is_none(), "nothing asked");
    app.world_mut().resource_mut::<Asked>().0 = Some(true);
    app.update();
    assert!(app.world().get::<Statue>(entity).is_some(), "made a statue");
    app.update();
    assert!(
        app.world().get::<Statue>(entity).is_some(),
        "still a statue, nothing asked again"
    );
    app.world_mut().resource_mut::<Asked>().0 = Some(false);
    app.update();
    assert!(app.world().get::<Statue>(entity).is_none(), "a creature again");
}

/// Kept rows belonging to undrawn creatures must not mark [`LoopingRows`] changed when drawn creatures take none.
#[test]
fn give_kept_rows_does_not_dirty_resource_without_taking() {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (_entity, id) = creature(&mut app);
    let mut kept = LoopingRows::default();
    kept.0.keep(id + 999, 42);
    app.insert_resource(kept).add_systems(Update, give_kept_rows);
    app.update();
    let changed_before = app.world().get_resource_ref::<LoopingRows>().unwrap().last_changed();
    app.update();
    let changed_after = app.world().get_resource_ref::<LoopingRows>().unwrap().last_changed();
    assert_eq!(changed_before, changed_after);
}

/// Empty or inactive [`paragon_core::animation::play::Requests`] queues must not be spuriously marked changed.
#[test]
fn animation_requests_does_not_dirty_empty_queue() {
    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-requests-install"), None, None).unwrap();
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (drawing, _id) = creature(&mut app);
    let object_entity = app.world().get::<crate::scripting::Draws>(drawing).unwrap().0;
    app.world_mut().entity_mut(drawing).insert((
        AnimationGraphHandle::default(),
        crate::world::level::ClipRest(
            bevy::platform::collections::HashMap::default(),
            bevy::prelude::Vec3::ONE,
            bevy::platform::collections::HashMap::default(),
        ),
        crate::world::level::ClipTree {
            appearance: 0,
            gender: 0,
        },
    ));
    app.world_mut()
        .entity_mut(object_entity)
        .insert(paragon_core::animation::play::Requests::default());
    app.insert_resource(crate::world::level::Install(std::sync::Arc::new(install)))
        .init_resource::<Time>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_systems(Update, animation_requests);
    app.update();
    let changed_before = app
        .world()
        .entity(object_entity)
        .get_ref::<paragon_core::animation::play::Requests>()
        .unwrap()
        .last_changed();
    app.update();
    let changed_after = app
        .world()
        .entity(object_entity)
        .get_ref::<paragon_core::animation::play::Requests>()
        .unwrap()
        .last_changed();
    assert_eq!(changed_before, changed_after);
}

/// Regression: awakening a statue (`SetCreatureIsStatue(FALSE)`) in the same frame it switches stance and later dies
/// must unpause the player before `CreatureStep` plays the new stance clip, not clobber speeds after `world_frame`,
/// and leave ONLY the dead clip active after dying (never an orphaned exploring idle).
#[test]
fn awakening_statue_switching_stance_and_dying_leaves_only_dead_clip() {
    use crate::creature::clipset::{ClipSet, PAUSE_ROW, advance, expire};
    use crate::scripting::world_pass::{CreatureStep, PassCreature, schedule};
    use paragon_core::animation::playing::PlayingRows;
    use std::time::Duration;

    #[derive(Resource, Default)]
    struct SeenPausedInStep(Option<bool>);

    let exploring_pause = AnimationNodeIndex::new(1);
    let combat_pause = AnimationNodeIndex::new(2);
    let die_clip = AnimationNodeIndex::new(3);
    let dead_clip = AnimationNodeIndex::new(4);

    let mut app = App::new();
    app.init_resource::<Time>()
        .add_message::<paragon_core::animation::play::RowPlay>()
        .add_schedule(schedule(CreatureStep));
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (entity, id) = creature(&mut app);

    // Start in exploring idle, then freeze as a statue.
    {
        let world = app.world_mut();
        let object_entity = world.get::<crate::scripting::Draws>(entity).unwrap().0;
        let mut set = world.get::<ClipSet>(entity).unwrap().clone();
        let mut rows = world.get::<PlayingRows>(object_entity).cloned().unwrap_or_default();
        let mut player = world.get::<AnimationPlayer>(entity).unwrap().clone();
        set.play(&mut rows, &mut player, PAUSE_ROW, exploring_pause, Duration::ZERO)
            .repeat();
        world.entity_mut(object_entity).insert(rows);
        world.entity_mut(entity).insert((set, player));
        set_is_statue(rules::rules_mut(world), &paragon_core::game::NoTables, id, true);
    }
    app.add_systems(Update, (statues, freeze_statues, advance, expire).chain());
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(16));
    app.update();
    assert!(app.world().get::<Statue>(entity).is_some());
    assert!(
        app.world()
            .get::<AnimationPlayer>(entity)
            .unwrap()
            .animation(exploring_pause)
            .is_some_and(bevy::animation::ActiveAnimation::is_paused),
        "statue clip starts paused"
    );

    // Same frame: SetCreatureIsStatue(FALSE), then CreatureStep runs (unpausing before stance/combat play).
    app.init_resource::<SeenPausedInStep>();
    let switch_in_step = move |pass: Res<PassCreature>,
                               mut seen: ResMut<SeenPausedInStep>,
                               mut bodies: Query<(&mut ClipSet, &mut AnimationPlayer)>,
                               mut rows: crate::creature::clipset::RowsMut| {
        let Some(drawing) = pass.entity else { return };
        let (mut set, mut player) = bodies.get_mut(drawing).unwrap();
        seen.0 = player
            .animation(exploring_pause)
            .map(bevy::animation::ActiveAnimation::is_paused);
        let mut body_rows = rows.of_mut(drawing).unwrap();
        // Simulates stance switching to combat_pause at a custom speed in CreatureStep.
        set.play(
            &mut body_rows,
            &mut player,
            PAUSE_ROW,
            combat_pause,
            Duration::from_millis(400),
        )
        .repeat()
        .set_speed(1.25);
    };
    app.add_systems(CreatureStep, (statues, switch_in_step).chain());

    set_is_statue(
        rules::rules_mut(app.world_mut()),
        &paragon_core::game::NoTables,
        id,
        false,
    );
    app.world_mut().insert_resource(PassCreature {
        id,
        entity: Some(entity),
        ..Default::default()
    });
    app.world_mut().run_schedule(CreatureStep);

    assert_eq!(
        app.world().resource::<SeenPausedInStep>().0,
        Some(false),
        "statue must be unpaused before stance/combat plays in CreatureStep"
    );

    // Post-world_frame Update runs statues/freeze_statues/advance/expire — must NOT overwrite speed set in CreatureStep.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(500));
    app.update();
    assert!(app.world().get::<Statue>(entity).is_none());
    {
        let player = app.world().get::<AnimationPlayer>(entity).unwrap();
        assert!(
            !player.is_playing_animation(exploring_pause),
            "old exploring pause must be expired after awakening and switching stance"
        );
        let active = player.animation(combat_pause).expect("combat pause must be playing");
        assert!(
            (active.speed() - 1.25).abs() < 1e-6,
            "post-frame statues must not clobber speeds set during CreatureStep"
        );
    }

    // Now sentinel dies: play DIE -> DEAD and advance past blends.
    {
        let world = app.world_mut();
        let object_entity = world.get::<crate::scripting::Draws>(entity).unwrap().0;
        let mut set = world.get::<ClipSet>(entity).unwrap().clone();
        let mut rows = world.get::<PlayingRows>(object_entity).cloned().unwrap();
        let mut player = world.get::<AnimationPlayer>(entity).unwrap().clone();
        set.play(&mut rows, &mut player, 250, die_clip, Duration::from_millis(400));
        world.entity_mut(object_entity).insert(rows);
        world.entity_mut(entity).insert((set, player));
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(500));
    app.update();
    {
        let world = app.world_mut();
        let object_entity = world.get::<crate::scripting::Draws>(entity).unwrap().0;
        let mut set = world.get::<ClipSet>(entity).unwrap().clone();
        let mut rows = world.get::<PlayingRows>(object_entity).cloned().unwrap();
        let mut player = world.get::<AnimationPlayer>(entity).unwrap().clone();
        set.play(
            &mut rows,
            &mut player,
            paragon_core::game::performing::DEAD,
            dead_clip,
            Duration::from_millis(333),
        )
        .repeat();
        world.entity_mut(object_entity).insert(rows);
        world.entity_mut(entity).insert((set, player));
    }
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(500));
    app.update();

    // The die clip, played once and faded out, plays on at no weight to its end (the clip set's `expire`; no player
    // advances it here): the dead clip alone has weight.
    let player = app.world().get::<AnimationPlayer>(entity).unwrap();
    let drawn: Vec<_> = player
        .playing_animations()
        .filter(|&(&n, a)| n != die_clip || crate::creature::anim::sampling::marks_raised(a.weight()))
        .map(|(&n, _)| n)
        .collect();
    assert_eq!(
        drawn,
        vec![dead_clip],
        "only the dead clip may remain active after death"
    );
}

/// Each `CCCreature::Play` (0x006AA7E0) is made at its call: `SetCurrentAnimation` (0x00A5FCC0) records every play in
/// the order of the calls, whoever asked it, none dropped for a later one in the same frame.
#[test]
fn consecutive_plays_record_each_row_in_call_order() {
    use paragon_core::animation::play::{BLEND_AT_ONCE, RowPlay};
    use paragon_core::game::performing::BLEND_CODE_FIFTH;
    let (mut app, drawing, object) = crate::scripting::performer::tests_support::pose_app();
    app.world_mut()
        .get_mut::<crate::scripting::performer::Performer>(drawing)
        .unwrap()
        .borrowed_clips
        .insert(152, (bevy::animation::graph::AnimationNodeIndex::new(2), 1.0));
    app.add_message::<RowPlay>().add_systems(Update, play_rows);
    for (row, blend) in [(1, BLEND_AT_ONCE), (152, BLEND_CODE_FIFTH), (1, BLEND_AT_ONCE)] {
        app.world_mut().write_message(RowPlay { object, row, blend });
    }
    app.update();
    let rows = rules::rules(app.world()).playing_rows(object).unwrap();
    assert_eq!((rows.plays(), rows.previous(), rows.current()), (3, 152, 1));
}

/// The object's Done handler reads the next row when the clip ends (0x00696C50).
/// A lent tree supplies both clips, but only the row actually shown needs a graph node.
#[test]
fn a_world_plays_the_successor_from_the_lent_tree_only_when_done() {
    use crate::creature::clipset::{ClipSet, advance};
    use crate::scripting::commands::carry_out;
    use crate::scripting::performer::{Performer, clips::fetch_clips};
    use crate::scripting::world_pass::PassCreature;
    use paragon_core::animation::play::Played;
    use paragon_core::game::commands::PLAY_ANIMATION;

    let (mut app, drawing, object) = crate::scripting::performer::tests_support::pose_app();
    app.insert_resource(PassCreature {
        id: object,
        entity: Some(drawing),
        ..default()
    })
    .init_resource::<crate::scripting::ScriptCache>()
    .init_resource::<crate::scripting::ScriptTrace>()
    .add_message::<Played>()
    .init_resource::<Shown>()
    .init_resource::<Time>()
    .add_systems(Update, (fetch_clips, carry_out, show_played).chain())
    .add_systems(PostUpdate, advance);
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_millis(16));
    assert!(rules::rules_mut(app.world_mut()).add_command(
        object,
        CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![152, 0, 1, 1],
            ..default()
        },
    ));
    app.update();
    let world = rules::rules(app.world());
    let rows = world.playing_rows(object).unwrap();
    assert_eq!((rows.current(), rows.next()), (152, 364));
    assert_eq!(world.orders(object).unwrap().sub_actions.entries()[0].length_ms, 1_000);
    let performer = app.world().get::<Performer>(drawing).unwrap();
    let rise = performer.borrowed_clips[&152].0;
    assert!(
        !performer.borrowed_clips.contains_key(&364),
        "loaded the successor early"
    );

    app.world_mut().get_mut::<AnimationPlayer>(drawing).unwrap().stop(rise);
    app.update(); // PostUpdate raises Done and core plays the successor.
    assert_eq!(rules::rules(app.world()).playing(object), Some(364));
    app.update(); // Update shows the row core played.
    let die = app.world().get::<Performer>(drawing).unwrap().borrowed_clips[&364].0;
    assert_eq!(app.world().get::<ClipSet>(drawing).unwrap().main(), Some(die));
}

/// A repeated one-shot must restart (0x00A5F9C0) and each PlayOnAnimBase must Init (0x006958F0).
#[test]
fn clip_sites_repeated_line_restarts_and_rebases_a_gesture() {
    use crate::scripting::performer::Performer;
    let (mut app, drawing, object) = crate::scripting::performer::tests_support::pose_app();
    app.add_message::<paragon_core::animation::play::RowPlay>()
        .add_message::<paragon_core::animation::play::Played>()
        .init_resource::<crate::scripting::performer::play_rows::Shown>()
        .add_systems(Update, (play_rows, show_played).chain());
    let node = AnimationNodeIndex::new(2);
    let row = 152;
    app.world_mut()
        .get_mut::<Performer>(drawing)
        .unwrap()
        .borrowed_clips
        .insert(row, (node, 1.0));
    app.world_mut().write_message(paragon_core::animation::play::RowPlay {
        object,
        row,
        blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
    });
    app.update();
    let mut player = app.world_mut().get_mut::<AnimationPlayer>(drawing).unwrap();
    player.animation_mut(node).unwrap().seek_to(0.5);
    rules::rules_mut(app.world_mut())
        .creature_mut(object)
        .unwrap()
        .root_motion
        .play(None, Vec3::Y, Vec3::Y, 1.0);
    app.world_mut().write_message(paragon_core::animation::play::RowPlay {
        object,
        row,
        blend: paragon_core::game::performing::BLEND_CODE_FIFTH,
    });
    app.update();
    let time = app
        .world()
        .get::<AnimationPlayer>(drawing)
        .unwrap()
        .animation(node)
        .unwrap()
        .seek_time();
    let origin = rules::rules(app.world()).creature(object).unwrap().root_motion.origin();
    assert_eq!((time, origin), (0.0, Vec3::ZERO));
}

/// UpdateMovement 0x00697C90 starts the request at blend rate 1 (0x00A5E670), not full weight at time zero.
#[test]
fn clip_sites_request_rises_over_one_second() {
    use crate::scripting::performer::Performer;
    use paragon_core::animation::play::Requests;
    use paragon_core::animation::playing::PlayingRows;
    let (mut app, drawing, object) = crate::scripting::performer::tests_support::pose_app();
    app.init_resource::<Time>().add_systems(Update, animation_requests);
    let node = AnimationNodeIndex::new(2);
    app.world_mut()
        .get_mut::<Performer>(drawing)
        .unwrap()
        .clips
        .insert(4, (node, 1.0));
    let holder = app.world().get::<crate::scripting::Draws>(drawing).unwrap().0;
    app.world_mut().get_mut::<PlayingRows>(holder).unwrap().play(1, None);
    let mut requests = Requests::default();
    requests.queue_play_request(4, true, 1.0);
    app.world_mut().entity_mut(holder).insert(requests);
    rules::rules_mut(app.world_mut()).activity_mut(object).unwrap().active = true;
    app.update();
    let active = app
        .world()
        .get::<AnimationPlayer>(drawing)
        .unwrap()
        .animation(node)
        .unwrap();
    assert!(active.weight() < 0.01, "weight at start = {}", active.weight());
}

/// The idle sent by ResetPooledCreature 0x006AB900 must leave the root at the creature,
/// even on an unchanged looping row (PlayOnAnimBase 0x006958F0 calls Init 0x00A65C80).
#[test]
fn clip_sites_pooled_idle_rebases_an_unchanged_pause() {
    let (mut app, _, creature) = crate::scripting::performer::tests_support::pose_app();
    let reset = move |world: &mut World| {
        rules::with_tables(world, |game| {
            paragon_core::animation::play::played(game.world, game.tables, creature, 1, 1.0, -1.0, true);
        });
    };
    app.add_message::<paragon_core::animation::play::Played>();
    reset(app.world_mut());
    app.update();
    assert_eq!(rules::rules(app.world()).playing(creature), Some(1));
    rules::rules_mut(app.world_mut())
        .creature_mut(creature)
        .unwrap()
        .root_motion
        .play(None, Vec3::Y, Vec3::Y, 1.0);
    reset(app.world_mut());
    let origin = rules::rules(app.world())
        .creature(creature)
        .unwrap()
        .root_motion
        .origin();
    assert_eq!(origin, Vec3::ZERO);
}

/// BuildModel (0x006BDC70) takes the next row exactly once, unless the saved body
/// has already started its own animation.
#[test]
fn a_new_body_plays_its_next_row_without_overwriting_a_restored_pose() {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (first, a) = creature(&mut app);
    let (saved, b) = creature(&mut app);
    for body in [first, saved] {
        app.world_mut().entity_mut(body).insert(StartRow);
        let object = app.world().get::<crate::scripting::Draws>(body).unwrap().0;
        let mut rows = app
            .world_mut()
            .get_mut::<paragon_core::animation::playing::PlayingRows>(object)
            .unwrap();
        rows.set_next(802);
        if body == saved {
            rows.load_saved(3, None);
        }
    }
    app.add_systems(Update, start_rows);
    app.update();
    app.update();
    let w = rules::rules(app.world());
    for (id, row) in [(a, 802), (b, 3)] {
        let rows = w.playing_rows(id).unwrap();
        assert_eq!((rows.current(), rows.plays()), (row, 1));
    }
}

/// A drawing built after the world pass starts before binding, at time zero.
/// CCObject::Play (0x0069B3D0) varies the pause speed with one CRT draw.
#[test]
fn a_spawned_creature_starts_its_pause_at_zero_with_the_play_speed() {
    let (mut app, drawing, _) = crate::scripting::performer::tests_support::pose_app();
    app.init_resource::<Shown>().init_resource::<LoopingRows>();
    app.world_mut().entity_mut(drawing).insert(StartRow);
    let mut expected = *rules::rules(app.world()).random();
    let speed = 1.0 + ((expected.crt_rand() % 90) as f32 / 100.0 - 0.45);
    start_drawn_bodies(app.world_mut()).unwrap();
    let player = app.world().get::<AnimationPlayer>(drawing).unwrap();
    let pause = player.animation(AnimationNodeIndex::new(1)).unwrap();
    assert_eq!((pause.seek_time(), pause.speed()), (0.0, speed));
    assert_eq!(*rules::rules(app.world()).random(), expected);
}
