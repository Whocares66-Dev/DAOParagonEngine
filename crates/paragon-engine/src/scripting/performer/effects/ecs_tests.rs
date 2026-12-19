use super::*;
use crate::scripting::rules;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::game::commands::{CommandData, EXECUTE_EFFECT};
use paragon_core::game::effects::animation::{EFFECT_KNOCKDOWN, TYPE_PARALYZE};
use paragon_core::game::effects::sync_pair::Released;
use paragon_core::game::effects::{DURATION_TEMPORARY, EffectData};
use paragon_core::game::sync::{TYPE_OVERWHELMED, TYPE_OVERWHELMING};
use paragon_core::world::objects::scene;
use paragon_core::world::state::object::ObjectType;
use std::{sync::Arc, time::Duration};

fn pose_world() -> (paragon_core::world::World, u32) {
    use paragon_core::scripting::events::{EventData, Queued};
    let mut world = paragon_core::world::World::default();
    // SetVisible only fades a returning model back in if its area exists.
    let origin = paragon_core::math::Vec3::ZERO;
    let area = world.add(ObjectType::Area, "arena", "", world.module(), origin);
    let object = world.add(ObjectType::Creature, "caster", "", area, origin);
    world.store_property(
        object,
        paragon_core::game::combat::HEALTH,
        paragon_core::world::properties::PropertyValue::Current,
        5.0,
    );
    scene::set_visibility_immediate(&mut world, object, true);
    scene::set_visible(
        &mut paragon_core::scripting::delivery::functions(&mut world).game,
        object,
        true,
        0.0,
    );
    assert!(world.visible_order().contains(&object));
    let victim = world.add(ObjectType::Creature, "victim", "", area, origin);
    let cast = &mut world.creature_mut(object).unwrap().cast;
    cast.ability = 90129; // Overwhelm
    cast.target = victim;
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
}

/// Drive the same clip player, distance gate and client pass as a drawn creature.
/// The client can be held for several frames while First collects crossed marks.
struct PosePlayer {
    app: App,
    drawing: Entity,
    object: u32,
}

impl PosePlayer {
    fn new(
        install: Arc<paragon_assets::Index>,
        file: &str,
        row: i32,
        length: f32,
        events: &[paragon_assets::ClipEvent],
    ) -> Self {
        use crate::creature::{clip_events, clipset::ClipSetPlugin, pose_gate};
        use crate::scripting::performer::play_rows::{Shown, show_played};
        use bevy::animation::AnimationPlugin;
        use bevy::time::TimeUpdateStrategy;

        let (made, object) = pose_world();
        let mut app = App::new();
        rules::rules_into(app.world_mut(), made);
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            AnimationPlugin,
            ClipSetPlugin,
            clip_events::ClipEventsPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(100)))
        .insert_resource(crate::world::level::Install(install))
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .init_resource::<Shown>()
        .add_message::<paragon_core::animation::play::Played>()
        .add_message::<Released>()
        .add_systems(Update, (effect_poses, show_played).chain());
        pose_gate::register(&mut app);

        let mut clip = AnimationClip::default();
        clip.set_duration(length);
        clip_events::add_events(file, events, &mut clip, |_| false);
        let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
        app.world_mut()
            .resource_mut::<crate::audio::creature_sound::ClipNames>()
            .insert(&clip, file, length);
        let (mut graph, node) = AnimationGraph::from_clip(clip);
        let mut pause = AnimationClip::default();
        pause.set_duration(1.0);
        let pause = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(pause);
        let pause = graph.add_clip(pause, 1.0, graph.root);
        let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

        let looping = matches!(row, 2053 | 30006);
        let mut rows = PlayingRows::default();
        let mut set = ClipSet::new();
        let mut player = AnimationPlayer::default();
        let active = set.play(&mut rows, &mut player, row, node, Duration::ZERO);
        if looping {
            active.repeat();
        }
        let mut performer = Performer::new(pause, default());
        if row == 148 {
            performer.pose = Some(Pose {
                kind: EFFECT_KNOCKDOWN,
                ending: false,
            });
            performer.borrowed = Some("sync-tree".into());
        }
        let drawing = crate::scripting::objects::spawn_drawing(
            app.world_mut(),
            object,
            (
                performer,
                player,
                set,
                crate::world::level::Walker::default(),
                AnimationGraphHandle(graph),
                crate::world::level::ClipRest(default(), Vec3::ONE, default()),
                crate::world::level::ClipTree {
                    appearance: 0,
                    gender: 0,
                },
                Transform::IDENTITY,
            ),
        );
        let world = rules::rules_mut(app.world_mut());
        let body = world.entity_of(object).unwrap();
        app.world_mut().entity_mut(body).insert(rows);
        app.update(); // Bevy's first frame is zero seconds.
        Self { app, drawing, object }
    }

    fn knockdown(events: &[paragon_assets::ClipEvent]) -> Self {
        let install = Arc::new(crate::scripting::performer::tests_support::pose_install());
        Self::new(install, "fall.ani", 148, 1.0, events)
    }

    fn overwhelm() -> Option<Self> {
        const WEREWOLF: i32 = 22;
        let install = crate::test_support::install()?;
        let file = "c_shka.tal_ovlm_lp_w.ani";
        let times = [0.27, 0.77];
        let events = crate::scripting::performer::clips::clip_events(&install, file).unwrap();
        let marks: Vec<_> = events.iter().filter(|m| m.id == 7).cloned().collect();
        assert_eq!(marks.len(), times.len());
        for (mark, time) in marks.iter().zip(times) {
            assert!((mark.time - time).abs() < 0.001);
        }
        let mut pose = Self::new(install, file, 2053, 1.1, &marks);
        // monster_talent_overwhelm.ncs applies 1043 for two seconds plus its entry clip.
        // At the loop (2053), the command owns the clip and the effect still names the entry (2019).
        let object = pose.object;
        let mut drawing = pose.app.world_mut().entity_mut(pose.drawing);
        drawing.get_mut::<crate::world::level::ClipTree>().unwrap().appearance = WEREWOLF;
        drawing.get_mut::<Performer>().unwrap().pose = Some(Pose {
            kind: TYPE_OVERWHELMING,
            ending: false,
        });
        rules::with_tables(pose.app.world_mut(), |game| {
            game.world.model_state_mut(object).unwrap().appearance = WEREWOLF;
            let entry =
                paragon_core::ai::ai_slice::ms_of(game.tables.animation_length(WEREWOLF, 0, 2019).unwrap()) as i32;
            let cast = game.world.creature(object).unwrap().cast;
            let mut attack = EffectData {
                id: 1,
                kind: TYPE_OVERWHELMING,
                duration_type: DURATION_TEMPORARY,
                duration_ms: entry + 2000,
                elapsed_ms: entry,
                started: true,
                animation: 2019,
                priority: 10,
                flags: 543,
                ability: cast.ability,
                creator: object,
                ..default()
            };
            attack.script.set_object(1, cast.target);
            attack.engine.set_int(3, 1);
            game.world.effects_mut(object).unwrap().with_invalid_mut().push(attack);
            let victim = EffectData {
                id: 2,
                kind: TYPE_OVERWHELMED,
                duration_type: 3, // Permanent until the pair breaks.
                animation: 2055,
                priority: 10,
                flags: 543,
                ability: cast.ability,
                creator: object,
                ..default()
            };
            game.world
                .effects_mut(cast.target)
                .unwrap()
                .with_invalid_mut()
                .push(victim);
            paragon_core::frame::update_out_of_turn(game, object);
        });
        Some(pose)
    }

    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.app.update();
        }
    }

    fn seek(&self) -> f32 {
        let entity = self.app.world().entity(self.drawing);
        let node = entity.get::<ClipSet>().unwrap().main().unwrap();
        entity
            .get::<AnimationPlayer>()
            .unwrap()
            .animation(node)
            .unwrap()
            .seek_time()
    }

    fn scaled_frame(&mut self, speed: f32, expected_seek: f32) {
        crate::frame::set_world_speed(&mut self.app.world_mut().resource_mut::<Time<Virtual>>(), speed);
        self.frames(1);
        let dt = self.app.world().resource::<Time<Virtual>>().delta_secs();
        assert!((dt - 0.1 * speed).abs() < 0.0001, "animation step {dt}");
        assert!((self.seek() - expected_seek).abs() < 0.0001, "seek {}", self.seek());
    }

    fn dispatch(&mut self, expected: usize) {
        self.app.world_mut().run_schedule(First);
        self.app
            .world_mut()
            .run_schedule(crate::scripting::world_pass::ClientPass);
        assert_eq!(impact_count(&self.app), expected);
    }

    // A higher-priority effect interrupts sub-action 51. The command releases both halves
    // and restores the attacker's pause before the next impact mark.
    fn paralyze_attacker(&mut self) {
        let object = self.object;
        rules::with_tables(self.app.world_mut(), |game| {
            let mage = game.world.hero();
            let paralysis = EffectData {
                id: 3,
                kind: TYPE_PARALYZE,
                creator: mage,
                duration_type: DURATION_TEMPORARY,
                duration_ms: 1000,
                priority: 998,
                flags: 0xff,
                ..default()
            };
            game.world
                .effects_mut(object)
                .unwrap()
                .with_invalid_mut()
                .push(paralysis);
            paragon_core::frame::update_out_of_turn(game, object);
            let cast = game.world.creature(object).unwrap().cast;
            assert_ne!(cast.ability, 0);
            assert!(
                !game
                    .world
                    .effects(object)
                    .unwrap()
                    .valid()
                    .any(|e| e.kind == TYPE_OVERWHELMING)
            );
            assert!(
                !game
                    .world
                    .effects(cast.target)
                    .unwrap()
                    .valid()
                    .any(|e| e.kind == TYPE_OVERWHELMED)
            );
            assert_eq!(
                game.world.playing(object),
                Some(paragon_core::game::performing::PAUSE_ROW)
            );
        });
    }
}

fn impact_count(app: &App) -> usize {
    rules::rules(app.world())
        .pending_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == paragon_core::game::combat::ability::ABILITY_CAST_IMPACT)
        .count()
}

/// Distance LOD pauses the looping effect. Only visible frames advance its two impact marks.
#[test]
fn overwhelm_waits_for_the_model_to_reenter_the_scene() {
    use paragon_core::game::performing::{LodManager, PassContext};
    let Some(mut pose) = PosePlayer::overwhelm() else {
        return;
    };
    let object = pose.object;
    let world = rules::rules_mut(pose.app.world_mut());
    let hero = world.hero();
    assert!(paragon_core::game::party::selection::set_selection_list(
        world,
        &[hero],
        true
    ));
    // Switching control to a distant party member and back crosses even the combat show distance.
    let mut lod = LodManager::default();
    let mut show = |app: &mut App, shown| {
        rules::with_tables(app.world_mut(), |game| {
            let (distance, band) = if shown { (5.0, 0) } else { (65.0, 3) };
            let cx = PassContext {
                explore: false,
                cutscene: false,
                dt: 0.5,
                game_dt: 0.5,
            };
            lod.put_in_band(game, object, distance, band, cx);
            scene::tick_scene(game.world, 0.0);
            assert_eq!(scene::in_scene(game.world, object), shown);
            // This harness advances the clip player only. Visibility must not grant more time.
            let effect = game.world.effects(object).unwrap().valid().next().unwrap();
            assert_eq!(effect.duration_ms - effect.elapsed_ms, 2000);
        });
    };
    for (shown, frames, hits) in [
        (true, 3, 1), // 0.27 s
        (false, 10, 1),
        (true, 4, 1),
        (true, 1, 2), // 0.77 s
    ] {
        show(&mut pose.app, shown);
        pose.frames(frames);
        assert_eq!(rules::rules(pose.app.world()).playing(object), Some(2053));
        pose.dispatch(hits);
    }
}

/// Paralysis at 0.7 s interrupts the pair before the 0.77 s impact.
#[test]
fn paralyzing_the_overwhelming_attacker_suppresses_its_next_hit() {
    let Some(mut pose) = PosePlayer::overwhelm() else {
        return;
    };
    pose.frames(7);
    pose.dispatch(1);
    let hits = rules::rules(pose.app.world()).creature(pose.object).unwrap().cast.hits;
    pose.paralyze_attacker();
    pose.frames(2);
    pose.dispatch(1);
    assert_eq!(
        rules::rules(pose.app.world()).creature(pose.object).unwrap().cast.hits,
        hits
    );
}

#[test]
fn overwhelm_keeps_each_loop_crossing_once_across_held_client_passes_and_pause() {
    let Some(mut pose) = PosePlayer::overwhelm() else {
        return;
    };
    // The entry has already played. The script gives the loop two more seconds.
    pose.frames(11);
    assert_eq!(impact_count(&pose.app), 0);
    pose.dispatch(2);
    let pause = |app: &mut App, paused| {
        rules::rules_mut(app.world_mut()).set_paused(paused, false);
        let mut time = app.world_mut().resource_mut::<Time<Virtual>>();
        if paused {
            time.pause();
        } else {
            time.unpause();
        }
    };
    pause(&mut pose.app, true);
    pose.frames(12);
    pose.dispatch(2);
    pause(&mut pose.app, false);
    pose.frames(3);
    pose.dispatch(3);
    pose.frames(5);
    pose.dispatch(4);
    pose.dispatch(4);
}

/// Awakening's ep1_abilities.anb, Unending Flurry. From 0.70 s to 1.50 s
/// neither partial cycle contains a hit. The two marks belong to the full cycle between them.
#[test]
fn unending_flurry_crosses_two_loops_in_one_frame() {
    use paragon_formats::gda::Cell::{Int, Text};
    let install = crate::scripting::performer::tests_support::pose_install();
    install.add_virtual_file(
        "test",
        "anim_base.gda",
        crate::scripting::install_data::test_table(
            &["ID", "AnimName"],
            &[&[Int(30006), Text("talent_unendingflurry".into())]],
        ),
    );
    // The shipped .evt fields, so the regression runs without an expansion install.
    let marks = [(0.10, ""), (0.47, "|Left")].map(|(time, text)| paragon_assets::ClipEvent {
        time,
        id: 7,
        target: 1,
        text: text.into(),
    });
    let length = 0.733333;
    let mut pose = PosePlayer::new(Arc::new(install), "mh_c.dw_tal_endfury.ani", 30006, length, &marks);
    rules::rules_mut(pose.app.world_mut())
        .creature_mut(pose.object)
        .unwrap()
        .cast
        .ability = 402103;
    pose.frames(7);
    assert!((pose.seek() - 0.70).abs() < 0.0001);
    pose.dispatch(2);
    pose.scaled_frame(8.0, 1.50 - 2.0 * length);
    pose.dispatch(4);
}

#[test]
fn pose_impacts_match_core_queue_order_without_an_install() {
    use paragon_core::game::combat::ability::animation_impact;
    let (mut expected, object) = pose_world();
    let marks =
        [(0.0, "Left"), (0.02, "hit"), (0.06, ""), (0.13, "Left")].map(|(time, text)| paragon_assets::ClipEvent {
            time,
            id: 7,
            text: text.into(),
            ..default()
        });
    let mut pose = PosePlayer::knockdown(&marks);
    assert_eq!(pose.object, object);
    pose.app.world_mut().write_message(Released {
        holder: object,
        tree: Some("sync-tree".into()),
        pause: false,
    });
    for (tick, crossed) in [&marks[..3], &marks[3..]].into_iter().enumerate() {
        for mark in crossed {
            assert!(animation_impact(
                &mut expected,
                &paragon_core::game::NoTables,
                object,
                &mark.text
            ));
        }
        pose.frames(1);
        pose.dispatch(3 + tick);
        let mut performer = pose.app.world_mut().get_mut::<Performer>(pose.drawing).unwrap();
        if tick == 0 {
            assert!(performer.borrowed.is_none());
            performer.borrowed = Some("sync-tree".into());
        } else {
            assert_eq!(performer.borrowed.as_deref(), Some("sync-tree"));
            // The client has handed out the last mark before the command ends.
            assert!(paragon_core::game::effects::animation::end_execute_effect(
                rules::rules_mut(pose.app.world_mut()),
                &paragon_core::game::NoTables,
                object,
            ));
        }
        let actual = rules::rules(pose.app.world());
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
    expected.set_pending_death(object, object);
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
    made.set_pending_death(object, object);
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
    let PosePlayer {
        mut app,
        drawing,
        object: creature,
    } = PosePlayer::knockdown(&[]);
    let world = rules::rules_mut(app.world_mut());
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
                ending: false,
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
        assert_eq!(rules::rules(app.world()).playing(id), Some(152));
        assert!(pose.ending);
    }
}

/// `ApplyAnimationPlacement` (0x007A3370) clears the movement controller's desired facing where its placement turns
/// the creature (`SetDesiredFacing` of the zero vector at 0x007A33CB), whoever plays the placed clip, and leaves it
/// where the placement only moves it.
#[test]
fn a_placement_that_turns_its_creature_clears_the_desired_facing() {
    use paragon_core::game::sync::{Placement, play_clip_timed};
    use paragon_core::math::Vec3 as Direction;
    for (facing, expected) in [(Some(90.0), Direction::ZERO), (None, Direction::X)] {
        let (mut app, _, id) = crate::scripting::performer::tests_support::pose_app();
        rules::with_tables(app.world_mut(), |game| {
            game.world.creature_mut(id).unwrap().facing_asked = Some(Direction::X);
            let placed = Placement {
                position: Some(Direction::X),
                facing,
                percentage: 0.25,
            };
            let ms = play_clip_timed(game.world, game.tables, id, 152, Some(placed).into());
            assert_eq!(ms, 1000, "rise has event 32 and no killer");
            assert_eq!(game.world.facing_asked(id), Some(expected), "facing {facing:?}");
            assert_eq!(game.world.creature(id).unwrap().root_motion.end_ms(), 250);
        });
    }
}

/// Sub-action 51 takes up an effect's pose through the creature's one play: its one-shot, its int 3 clear, played
/// placed (`PlayEffectOneShotPlaced` 0x007A7290 to `PlayClipTimed` 0x007A4D50, the record's share 0.25: blend 3.0), not
/// at the host's own blend (`ExecuteEffect` 0x007AAC10, Game/CSSubActionHandler.cpp:4025).
#[test]
fn clip_sites_an_effects_start_plays_through_the_creatures_play() {
    use crate::scripting::performer::tests_support::{event_track, pose_app};
    use paragon_core::game::combat::ability::ANIMATION_EVENT_ABILITY_IMPACT;
    use paragon_core::game::effects::EffectData;
    let (mut app, drawing, id) = pose_app();
    // Give this clip the same immediate hit as Overwhelm's entry while the previous row is still pause.
    app.world()
        .resource::<crate::world::level::Install>()
        .0
        .add_virtual_file("test", "rise.evt", event_track(ANIMATION_EVENT_ABILITY_IMPACT, &[0.0]));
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
        ability: 5,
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
    // This effect has no lender, so the body plays its own rise node: the fixture's tree is the body's own here.
    rows.trees_mut().add("pose");
    rows.play(paragon_core::game::performing::PAUSE_ROW, None);
    let body = world.entity_of(id).unwrap();
    {
        let mut performer = app.world_mut().get_mut::<Performer>(drawing).unwrap();
        // A body's trees are one list (`CCCreature::ApplyAnimationTree` 0x006B5B30), and a start with no lender takes
        // the tree lent before off it: the fixture's tree, the body's own here, is lent no longer.
        performer.borrowed = None;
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
    assert_eq!(played, [(152, 3.0)]);
    assert_eq!(rules::rules(app.world()).playing(id), Some(152));
    let pose = app.world().get::<Performer>(drawing).unwrap().pose.as_ref().unwrap();
    assert_eq!(pose.kind, EFFECT_KNOCKDOWN);
    // Starting the pose cannot deliver the clip's time-zero hit ahead of its first playing frame.
    assert_ne!(rules::rules(app.world()).creature(id).unwrap().cast.ability, 0);
    assert_eq!(impact_count(&app), 0);
    app.update();
    assert_eq!(impact_count(&app), 0);
}
