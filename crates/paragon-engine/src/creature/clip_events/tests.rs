use super::*;
use crate::conversation::cutscene::Acting;
use crate::scripting::rules;
use paragon_core::animation::clip_events::ClipEvents;
use paragon_core::world::World as RulesWorld;
use paragon_core::world::objects::scene::{set_visibility_immediate, set_visible};
use paragon_core::world::state::object::ObjectType;

/// The numbers of the hide-node and show-node marks in a clip's file (events.gda).
const HIDE_NODE: u32 = 39;
const SHOW_NODE: u32 = 40;

/// An app with the hand-out and a script world of one creature, shown: the app, the creature's entity and a node
/// "Hood" of its figure.
fn creature_with_a_hood() -> (App, Entity, Entity) {
    let mut world = paragon_core::world::World::default();
    let area = world.add(
        ObjectType::Area,
        "a",
        "a",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let id = world.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO);
    set_visibility_immediate(&mut world, id, true);
    set_visible(
        &mut paragon_core::scripting::delivery::functions(&mut world).game,
        id,
        true,
        0.0,
    );
    assert!(
        world.visible_order().contains(&id),
        "fixture: on the client pass's list"
    );
    let mut app = App::new();
    rules::rules_into(app.world_mut(), world);
    app.add_plugins(ClipEventsPlugin);
    let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
    let figure = app
        .world_mut()
        .spawn((crate::creature::figure::FigureOf(creature), ChildOf(creature)))
        .id();
    let node = app
        .world_mut()
        .spawn((Name::new("Hood"), Visibility::Inherited, ChildOf(figure)))
        .id();
    (app, creature, node)
}

/// A playhead of `entity` crosses a mark, and the next client pass hands it out.
fn cross(app: &mut App, entity: Entity, id: u32, text: &str) {
    app.world_mut().write_message(ClipEventCrossed {
        entity,
        id,
        clip: Arc::from("clip"),
        text: text.into(),
    });
    app.world_mut().run_schedule(First);
    app.world_mut().run_schedule(crate::scripting::world_pass::ClientPass);
}

/// Fixture: a mark's time in its clip, crossed in the second of the 0.1 s steps (the first step is Bevy's first, of
/// no time).
const MARK_AT: f64 = 0.15;

/// While a clip plays through Bevy's player at the weight the body gives an entry of no weight, a mark its playhead
/// crosses shall raise nothing; at the least weight a tween holds it shall be raised.
/// [`ModelAnimationTree::Entry::FireEvents` 0x00811D10 hands `SweepEvents` 0x00815990 `tween.currentWeight > 0.0f`]
#[test]
fn a_clip_of_no_weight_raises_no_mark_through_bevys_player_and_one_of_a_trace_does() {
    use crate::audio::creature_sound::ClipSound;
    use crate::creature::anim::sampling::{normal_weight, share_weight};
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_core::animation::clip_end::BLEND_START_WEIGHT;
    #[derive(Resource, Default)]
    struct Heard(Vec<Entity>, Vec<Entity>);
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(
            100,
        )))
        .add_message::<ClipEventCrossed>()
        .add_message::<ClipSound>()
        .init_resource::<Heard>()
        .add_systems(
            Last,
            |mut crossed: MessageReader<ClipEventCrossed>,
             mut sounds: MessageReader<ClipSound>,
             mut heard: ResMut<Heard>| {
                heard.0.extend(crossed.read().map(|m| m.entity));
                heard.1.extend(sounds.read().map(|m| {
                    assert_eq!((m.clip.as_ref(), m.id, m.text.as_str()), ("mh_m.cmov_wf", 14, "|Left"));
                    m.entity
                }));
            },
        );
    let mut clip = AnimationClip::default();
    let mark = paragon_assets::ClipEvent {
        time: MARK_AT,
        id: 14,
        target: 0,
        text: "|Left".into(),
    };
    clip.set_duration(1.0);
    add_events("mh_m.cmov_wf.ani", &[mark], &mut clip, |id| id == 14);
    let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    let (graph, node) = AnimationGraph::from_clip(clip);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
    let mut playing = |weight: f32| {
        let mut player = AnimationPlayer::default();
        player.play(node).repeat().set_weight(weight);
        app.world_mut()
            .spawn((player, AnimationGraphHandle(graph.clone())))
            .id()
    };
    let silent = playing(normal_weight(0.0));
    let silent_leaf = playing(share_weight(0.0, 0.0, 1.0));
    let silent_parent = playing(share_weight(1.0, 0.0, 1.0));
    let trace = playing(normal_weight(BLEND_START_WEIGHT));
    for _ in 0..5 {
        app.update();
    }
    let Heard(marks, sounds) = app.world().resource::<Heard>();
    for raised in [marks, sounds] {
        assert!(!raised.contains(&silent));
        assert!(!raised.contains(&silent_leaf));
        assert!(raised.contains(&silent_parent));
        assert!(raised.contains(&trace));
        assert_eq!(raised.len(), 2, "one message per crossing");
    }
}

/// A clip played once raises its Done (13) as its playhead runs out, whatever its weight, and not before: the
/// movement's animation ends the transition clip it holds on it. [`SweepEvents` 0x00815990 raises Done at the clip's
/// length for an entry not looping, outside the marks' weight test]
#[test]
fn a_clip_played_once_raises_its_done_as_it_runs_out_whatever_its_weight() {
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_core::animation::clip_events::ClipEventKind;
    /// Fixture: the clip's length, run out in the fourth of the 0.1 s steps (the first is Bevy's first, of no time).
    const LENGTH: f32 = 0.25;
    #[derive(Resource, Default)]
    struct Heard(Vec<(Entity, u32, usize)>);
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(
            100,
        )))
        .add_message::<ClipEventCrossed>()
        .init_resource::<Heard>()
        .add_systems(
            Last,
            |mut crossed: MessageReader<ClipEventCrossed>, mut heard: ResMut<Heard>, mut step: Local<usize>| {
                *step += 1;
                heard.0.extend(crossed.read().map(|m| (m.entity, m.id, *step)));
            },
        );
    let mut clip = AnimationClip::default();
    clip.set_duration(LENGTH);
    // The attachment pair from mh_c.bm_grb_lf_en must end on 37. Marks at the last
    // instant must also retain their file order and all precede the generated Done.
    let marks =
        [(0.0, 34), (0.0, 37), (LENGTH, 7), (LENGTH, 17), (LENGTH, 19)].map(|(time, id)| paragon_assets::ClipEvent {
            time: time.into(),
            id,
            ..default()
        });
    add_events("grab", &marks, &mut clip, |_| false);
    let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    let (graph, node) = AnimationGraph::from_clip(clip);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
    let mut playing = |weight: f32| {
        let mut player = AnimationPlayer::default();
        player.play(node).set_weight(weight);
        app.world_mut()
            .spawn((player, AnimationGraphHandle(graph.clone())))
            .id()
    };
    let silent = playing(0.0);
    let full = playing(1.0);
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(app.world().resource::<Heard>().0, [(full, 34, 2), (full, 37, 2)]);
    for _ in 0..3 {
        app.update();
    }
    let done = ClipEventKind::AnimationDone.id();
    let heard = &app.world().resource::<Heard>().0;
    let ids = |entity| heard.iter().filter(|h| h.0 == entity).map(|h| h.1).collect::<Vec<_>>();
    assert_eq!(ids(silent), [done]);
    assert_eq!(ids(full), [34, 37, 7, 17, 19, done]);
}

/// The attacker's deathblow merge against the High Dragon (31, 0x006AABB0) starts its second clip before
/// the old clip's Done (13, 0x00696C50) is dispatched in the same sweep.
#[test]
fn a_deathblow_merge_survives_done_from_its_entry_clip() {
    use crate::creature::clipset::{ClipSet, ClipSetPlugin};
    use crate::scripting::performer::{
        Performer,
        play_rows::{Shown, show_played},
    };
    use crate::scripting::world_pass::ClientPass;
    use crate::world::level::{ClipRest, ClipTree, Install};
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_core::animation::{play::played, playing::PlayingRows};
    use paragon_core::game::combat::combat_data::WeaponSet;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, drawing, _) = creature_with_a_hood();
    let attacker = crate::scripting::objects::drawn_id(app.world(), drawing).unwrap();
    let world = rules::rules_mut(app.world_mut());
    world.model_state_mut(attacker).unwrap().appearance = 15;
    world
        .creature_mut(attacker)
        .unwrap()
        .combat
        .set_weapon_set(WeaponSet::OneWeapon);
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, ClipSetPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(33)))
        .insert_resource(Install(install.clone()))
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .init_resource::<Shown>()
        .add_message::<crate::audio::creature_sound::ClipSound>()
        .add_systems(Update, show_played);

    let mut rows = PlayingRows::default();
    rows.trees_mut().add("c_highdraga_humovr");
    rows.trees_mut().add("combat_humanoid");
    let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
    performer.clips.follow(rows.trees(), |_, _| None);
    let graph = app
        .world_mut()
        .resource_mut::<Assets<AnimationGraph>>()
        .add(AnimationGraph::new());
    app.world_mut().entity_mut(drawing).insert((
        performer,
        rows,
        ClipSet::of_install(&install),
        AnimationPlayer::default(),
        AnimationGraphHandle(graph),
        ClipRest(default(), Vec3::ONE, default()),
        ClipTree {
            appearance: 15,
            gender: 0,
        },
    ));
    app.world_mut().flush();
    rules::with_tables(app.world_mut(), |game| {
        assert_eq!(
            played(game.world, game.tables, attacker, 346, 1.0, -1.0, false)
                .unwrap()
                .row,
            346
        );
    });
    app.update();
    // The entry's merge mark at 2.67 s and end at 2.70 s cross in one 33 ms update.
    let &(node, length) = app.world().get::<Performer>(drawing).unwrap().clips.get(&346).unwrap();
    app.world_mut()
        .get_mut::<AnimationPlayer>(drawing)
        .unwrap()
        .animation_mut(node)
        .unwrap()
        .set_seek_time(length - 0.032);
    app.update();
    assert!(
        app.world()
            .get::<AnimationPlayer>(drawing)
            .unwrap()
            .animation(node)
            .unwrap()
            .is_finished()
    );
    app.world_mut().run_schedule(First);
    app.world_mut().run_schedule(ClientPass);
    let rows = rules::rules(app.world()).playing_rows(attacker).unwrap();
    assert_eq!(
        (rows.previous(), rows.current()),
        (346, 336),
        "Done skipped the deathblow's second clip"
    );
    app.world_mut().run_schedule(Update);
    let &(attack, length) = app.world().get::<Performer>(drawing).unwrap().clips.get(&336).unwrap();
    assert_eq!(app.world().get::<ClipSet>(drawing).unwrap().main(), Some(attack));
    assert!((length - 7.967).abs() < 0.001);
}

/// Dragon Overwhelm's entry ends at 2.667 s. Three more event 7s in the track belong beyond
/// the sweep of this clip. Registering those marks in Bevy would extend the play to 4.17 s.
#[test]
fn dragon_overwhelm_ends_after_four_hits_at_the_animation_length() {
    use crate::audio::creature_sound::ClipSound;
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;

    const FILE: &str = "c_dragona.tal_ovlm_en.ani";
    #[derive(Resource, Default)]
    struct Heard(Vec<(u32, String)>);
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let source = paragon_data::animation_clips::read_clip(&install, FILE).unwrap();
    assert!((source.length - 2.66667).abs() < 1e-5);
    let track = paragon_assets::clip_events(&install.read("c_dragona.tal_ovlm_en.evt").unwrap()).unwrap();
    let late = track.iter().filter(|m| m.id == 7 && m.time > f64::from(source.length));
    assert_eq!(late.count(), 3);
    let mut clip = crate::creature::anim::bevy_clip(&source, &default());
    assert_eq!(clip.duration(), source.length, "converted keyframe duration");
    crate::audio::creature_sound::add_events(&install, FILE, &mut clip);
    assert_eq!(
        clip.duration(),
        source.length,
        "registered marks must preserve the clip's duration"
    );

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(std::time::Duration::from_millis(
            100,
        )))
        .add_message::<ClipEventCrossed>()
        .add_message::<ClipSound>()
        .init_resource::<Heard>()
        .add_systems(
            Last,
            |mut crossed: MessageReader<ClipEventCrossed>, mut heard: ResMut<Heard>| {
                for mark in crossed.read().filter(|m| matches!(m.id, 7 | 13)) {
                    heard.0.push((mark.id, mark.text.to_string()));
                }
            },
        );
    let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    let (graph, node) = AnimationGraph::from_clip(clip);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
    let mut player = AnimationPlayer::default();
    player.play(node);
    app.world_mut().spawn((player, AnimationGraphHandle(graph)));
    app.update(); // Bevy's first step has no elapsed time.
    for _ in 0..26 {
        app.update();
    }
    let heard = &app.world().resource::<Heard>().0;
    assert_eq!(heard.len(), 4);
    for ((id, text), expected) in heard.iter().zip(["|PlayHit", "", "|PlayHit", "|PlayHit"]) {
        assert_eq!((*id, text.as_str()), (7, expected));
    }
    app.update();
    assert_eq!(app.world().resource::<Heard>().0[4].0, 13);
    for _ in 0..16 {
        app.update();
    }
    assert_eq!(app.world().resource::<Heard>().0.len(), 5, "no hits after Done");
}

/// A node an event hides is not drawn until another event shows it (0x006A05C0); a name the model lacks does
/// nothing.
#[test]
fn an_event_hides_a_named_node_and_another_shows_it() {
    let (mut app, creature, node) = creature_with_a_hood();
    cross(&mut app, creature, HIDE_NODE, "hood");
    assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
    cross(&mut app, creature, SHOW_NODE, "nothing");
    assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Hidden));
    cross(&mut app, creature, SHOW_NODE, "HOOD");
    assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Inherited));
}

/// Repeating a show or hide event for a node whose `Visibility` already matches must not spuriously dirty it.
#[test]
fn redundant_show_or_hide_event_does_not_dirty_visibility() {
    let (mut app, creature, node) = creature_with_a_hood();
    cross(&mut app, creature, HIDE_NODE, "hood");
    let hidden_tick = app.world().entity(node).get_ref::<Visibility>().unwrap().last_changed();
    cross(&mut app, creature, HIDE_NODE, "hood");
    assert_eq!(
        app.world().entity(node).get_ref::<Visibility>().unwrap().last_changed(),
        hidden_tick
    );
    cross(&mut app, creature, SHOW_NODE, "hood");
    let shown_tick = app.world().entity(node).get_ref::<Visibility>().unwrap().last_changed();
    assert_ne!(shown_tick, hidden_tick);
    cross(&mut app, creature, SHOW_NODE, "hood");
    assert_eq!(
        app.world().entity(node).get_ref::<Visibility>().unwrap().last_changed(),
        shown_tick
    );
}

/// A paused client pass keeps its marks until the next running pass. Systems ordered after the hand-out
/// see the body writes on that pass.
#[test]
fn pending_marks_are_handed_out_before_the_next_client_system() {
    use crate::scripting::world_pass::ClientPass;

    #[derive(Resource, Default)]
    struct Observed(Option<Visibility>);

    let (mut app, creature, node) = creature_with_a_hood();
    app.init_resource::<Observed>().add_systems(
        ClientPass,
        (move |visibility: Query<&Visibility>, mut observed: ResMut<Observed>| {
            observed.0 = visibility.get(node).ok().copied();
        })
        .after(hand_out),
    );

    RulesWorld::from_ecs_mut(app.world_mut()).set_paused(true, false);
    cross(&mut app, creature, HIDE_NODE, "hood");
    assert_eq!(app.world().resource::<Observed>().0, Some(Visibility::Inherited));
    assert_eq!(app.world().resource::<ClipEvents>().waiting(), 1);

    RulesWorld::from_ecs_mut(app.world_mut()).set_paused(false, false);
    app.world_mut().run_schedule(ClientPass);
    assert_eq!(app.world().resource::<Observed>().0, Some(Visibility::Hidden));
    assert_eq!(app.world().resource::<ClipEvents>().waiting(), 0);
}

/// While a cutscene maps a creature, its clips' events go to their sounds alone
/// (`EC::Cutscene::Actor::DispatchMappedCreatureAnimationSounds` 0x007CE560 calls the hand-out sound-only): a hide
/// event of an actor's clip hides nothing and waits on no list.
#[test]
fn a_cutscenes_actor_tells_the_game_none_of_its_clips_events() {
    let (mut app, creature, node) = creature_with_a_hood();
    app.world_mut().entity_mut(creature).insert(Acting);
    cross(&mut app, creature, HIDE_NODE, "hood");
    assert_eq!(app.world().get::<Visibility>(node), Some(&Visibility::Inherited));
    assert_eq!(app.world().resource::<ClipEvents>().waiting(), 0);
}

/// `CAppearance::UpdateHeadPartVisibility` 0x006A6B90: headless (0x006A6CA5), every head part's nodes but the
/// neck's are hidden and the neck's shown (0x006A6CAC), the helmet hidden (0x006A6D4D); not headless, the neck
/// alone is hidden (0x006A6CBA); a part's walk ends at the first node number the model lacks (0x006A6C9A).
#[test]
fn update_head_part_visibility_0x006a6b90_shows_the_stump_and_hides_the_rest_when_headless() {
    use bevy::ecs::system::RunSystemOnce;
    let mut app = App::new();
    let figure = app.world_mut().spawn_empty().id();
    let mut node = |name: &str, visibility: Visibility| {
        app.world_mut()
            .spawn((Name::new(name.to_owned()), visibility, ChildOf(figure)))
            .id()
    };
    let face = node("FaceM1", Visibility::Inherited);
    let face_gap = node("FaceM3", Visibility::Inherited);
    let neck = node("NeckM1", Visibility::Hidden);
    let helmet = node("HelmetM1", Visibility::Inherited);
    let run = |app: &mut App, headless: bool| {
        app.world_mut()
            .run_system_once(move |mut nodes: FigureNodes| {
                update_head_part_visibility(&mut nodes, figure, headless, None);
            })
            .unwrap();
    };
    run(&mut app, true);
    let seen = |app: &App, e: Entity| app.world().get::<Visibility>(e).copied();
    assert_eq!(seen(&app, face), Some(Visibility::Hidden));
    assert_eq!(seen(&app, neck), Some(Visibility::Inherited));
    assert_eq!(seen(&app, helmet), Some(Visibility::Hidden));
    assert_eq!(
        seen(&app, face_gap),
        Some(Visibility::Inherited),
        "FaceM2 is missing: the walk ended"
    );
    run(&mut app, false);
    assert_eq!(seen(&app, face), Some(Visibility::Inherited));
    assert_eq!(seen(&app, neck), Some(Visibility::Hidden));
    assert_eq!(seen(&app, helmet), Some(Visibility::Inherited));
}

#[test]
fn only_the_current_cast_clip_can_raise_an_impact_during_a_blend() {
    use crate::audio::creature_sound::ClipNames;
    use crate::creature::clipset::ClipSet;
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::game::combat::CastRecord;
    use paragon_core::game::commands::{CommandData, USE_ABILITY};

    let (mut app, entity, _) = creature_with_a_hood();
    let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    let mut clips = Assets::<AnimationClip>::default();
    let clip = clips.add(AnimationClip::default());
    let mut names = ClipNames::default();
    names.insert(&clip, "clip.ani", 1.0);
    let (graph, node) = AnimationGraph::from_clip(clip);
    let mut graphs = Assets::<AnimationGraph>::default();
    let graph = graphs.add(graph);
    let mut rows = PlayingRows::default();
    let mut set = ClipSet::new();
    let mut player = AnimationPlayer::default();
    set.play(&mut rows, &mut player, 247, node, std::time::Duration::ZERO);
    app.insert_resource(names).insert_resource(graphs);
    app.world_mut()
        .entity_mut(entity)
        .insert((rows, set, player, AnimationGraphHandle(graph)));
    app.world_mut().flush();
    let world = rules::rules_mut(app.world_mut());
    assert_eq!(world.playing(id), Some(247));
    world.orders_mut(id).unwrap().current = Some(CommandData {
        kind: USE_ABILITY,
        ..Default::default()
    });
    world.creature_mut(id).unwrap().cast = CastRecord {
        ability: 10104,
        target: id,
        ..CastRecord::RESET
    };

    app.world_mut().write_message(ClipEventCrossed {
        entity,
        id: 7,
        clip: Arc::from("old.ani"),
        text: "Right".into(),
    });
    cross(&mut app, entity, 7, "Left");
    let world = rules::rules_mut(app.world_mut());
    let hands: Vec<_> = world
        .pending_events()
        .into_iter()
        .filter(|(_, q)| q.event.kind == 31)
        .map(|(_, q)| q.event.data.ints()[3])
        .collect();
    assert_eq!(hands, [0]);
}

#[test]
fn a_miss_queues_the_evade_before_the_targets_next_command_step() {
    check_miss_reaction(true);
}

#[test]
fn a_cached_replacement_cannot_interrupt_a_command_on_a_miss() {
    check_miss_reaction(false);
}

fn check_miss_reaction(has_evade: bool) {
    use crate::scripting::install_data::test_table;
    use crate::scripting::performer::Performer;
    use crate::scripting::performer::clips::tree_file;
    use crate::world::level::{ClipTree, Install};
    use paragon_core::animation::trees::TreeSet;
    use paragon_core::game::combat::attack::RESULT_MISS;
    use paragon_core::game::commands::{CommandData, MOVE_TO_LOCATION, PLAY_ANIMATION};
    use paragon_core::game::performing::{EVADE_V1, EVADE_V2};
    use paragon_core::math::Vec3;
    use paragon_formats::gda::Cell::{Int, Text};

    let (mut app, entity, _) = creature_with_a_hood();
    let attacker = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    let w = rules::rules_mut(app.world_mut());
    let area = w.place(attacker).unwrap().area;
    let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
    w.place_mut(attacker).unwrap().position = Vec3::Y;
    w.place_mut(target).unwrap().orientation = Vec3::Y;
    let hand = &mut w.creature_mut(attacker).unwrap().attack.hands[0];
    hand.result = RESULT_MISS;
    hand.target = target;
    w.add_command(
        target,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ..default()
        },
    );
    let mut expected = *w.random();
    let order = if has_evade {
        (
            PLAY_ANIMATION,
            if expected.crt_rand() & 1 == 0 {
                EVADE_V2
            } else {
                EVADE_V1
            },
        )
    } else {
        (MOVE_TO_LOCATION, 0)
    };
    // Like the wolf's evade_v1, a missing row can still resolve to a playable pause.
    let install = crate::scripting::performer::tests_support::pose_install();
    let name = if has_evade { "die" } else { "absent" };
    install.add_virtual_file(
        "test",
        "anim_base.gda",
        test_table(
            &["ID", "AnimName", "Replacement"],
            &[
                &[Int(EVADE_V1.into()), Text(name.into()), Int(1)],
                &[Int(1), Text("rise".into()), Int(0)],
            ],
        ),
    );
    let mut trees = TreeSet::default();
    trees.add("pose");
    let file = tree_file(&install, &trees, EVADE_V1).unwrap();
    assert_eq!(file, if has_evade { "die.ani" } else { "rise.ani" });
    let mut performer = Performer::new(AnimationNodeIndex::new(0), default());
    performer.clips.follow(&trees, |t, row| tree_file(&install, t, row));
    performer.clips.insert(EVADE_V1, (AnimationNodeIndex::new(1), 1.0));
    app.insert_resource(Install(std::sync::Arc::new(install)));
    crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        target,
        (
            performer,
            ClipTree {
                appearance: 0,
                gender: 0,
            },
        ),
    );
    app.world_mut()
        .entity_mut(entity)
        .insert(Performer::new(AnimationNodeIndex::new(0), default()));

    // With a deferred evade, the target would start its move in the world pass first.
    cross(&mut app, entity, 2, "");
    let w = rules::rules_mut(app.world_mut());
    let pending = &w.orders(target).unwrap().commands;
    assert_eq!(pending.len(), 1);
    assert_eq!((pending[0].kind, pending[0].int(0)), order);
    assert_eq!(*w.random(), expected);
}

#[test]
fn a_weapon_mark_reaches_its_hand_even_outside_a_sheathing_command() {
    let (mut app, entity, _) = creature_with_a_hood();
    let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    for (mark, expected) in [
        (4, (false, true)),
        (3, (true, true)),
        (5, (false, true)),
        (6, (false, false)),
    ] {
        cross(&mut app, entity, mark, "");
        let c = &rules::rules(app.world()).creature(id).unwrap().combat;
        assert_eq!((c.main_hand_drawn(), c.off_hand_drawn()), expected, "mark {mark}");
    }
}

/// The party picker lifts pause (0x0072B5B0) but runs no client pass (0x00641FA8).
/// AnimationManager keeps events until the next client dispatch (0x0064A4A1).
#[test]
fn a_draw_crossing_the_party_picker_switch_delivers_each_hand_once_on_return() {
    use crate::frame::{
        Animation, Frame, FrameOrderPlugin, FrameStepSet, WorldPassSet, frame_step, step_animation_clock,
    };
    use crate::scripting::world_pass::ClientPass;
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_core::frame::{FrameRun, HostPart, OpenHost};
    use paragon_core::game_modes::game_mode_controller::NoHost;
    use paragon_core::gui::GameMode;
    use paragon_core::world::state::timer::WorldClock;
    use std::time::{Duration, Instant};

    fn client(world: &mut World) {
        let time = world.resource::<Time>();
        let (elapsed, dt) = (time.elapsed_secs_f64(), time.delta_secs());
        let mut run = FrameRun::begin(rules::rules_mut(world), &mut NoHost, elapsed, dt, dt);
        let mut game = paragon_core::game::Game::bare(rules::rules_mut(world));
        let mut done = default();
        while let Some(part) = run.next(&mut game, &OpenHost, &mut done) {
            match part {
                HostPart::Switched => continue,
                HostPart::Client => game.world.ecs_mut().run_schedule(ClientPass),
                _ => break,
            }
        }
    }

    fn animate(frame: Res<Time<Frame>>, clock: Res<WorldClock>, mut animation: ResMut<Time<Animation>>) {
        step_animation_clock(&mut animation, frame.delta_secs(), 1.0, clock.animation_pause.paused());
    }

    let (mut app, entity, _) = creature_with_a_hood();
    let id = crate::scripting::objects::drawn_id(app.world(), entity).unwrap();
    let start = Instant::now();
    let dt = Duration::from_millis(100);
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        AnimationPlugin,
        FrameOrderPlugin,
        crate::creature::clipset::ClipSetPlugin,
    ))
    .insert_resource(Time::new_with(Frame::made_at(start)))
    .insert_resource(TimeUpdateStrategy::ManualDuration(dt))
    .add_systems(Update, client.in_set(WorldPassSet))
    .add_systems(Update, animate.after(frame_step).in_set(FrameStepSet));

    let mut clip = AnimationClip::default();
    clip.set_duration(1.2);
    let marks = [(0.30, 4), (0.63, 3)].map(|(time, id)| paragon_assets::ClipEvent {
        time,
        id,
        target: 1,
        text: String::new(),
    });
    add_events("mh_c.sw_o_ent.ani", &marks, &mut clip, |_| false);
    let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    let (graph, node) = AnimationGraph::from_clip(clip);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
    let mut player = AnimationPlayer::default();
    player.play(node);
    app.world_mut()
        .entity_mut(entity)
        .insert((player, AnimationGraphHandle(graph)));

    let step = |app: &mut App, tick| {
        app.world_mut().resource_mut::<Time<Frame>>().context_mut().next = Some(start + dt * tick);
        app.update();
    };
    let state = |app: &App| {
        let c = rules::rules(app.world()).creature(id).unwrap();
        (
            c.combat.main_hand_drawn(),
            c.combat.off_hand_drawn(),
            c.tree_orders.len(),
        )
    };
    let playhead = |app: &App| {
        app.world()
            .get::<AnimationPlayer>(entity)
            .unwrap()
            .animation(node)
            .unwrap()
            .seek_time()
    };
    // EquipL crossed in the last Explore PostUpdate. EquipR crosses with the picker open.
    for tick in 1..=4 {
        step(&mut app, tick);
    }
    assert!((0.30..0.63).contains(&playhead(&app)));
    let world = rules::rules_mut(app.world_mut());
    world.set_game_mode(GameMode::PartyPicker, false);
    paragon_core::gui::panels::party::kept_pause_lifted(world);
    for tick in 5..=10 {
        step(&mut app, tick);
        assert_eq!(
            rules::rules(app.world()).game_mode_controller().mode(),
            GameMode::PartyPicker
        );
        assert_eq!(state(&app), (false, false, 0));
    }
    assert!(playhead(&app) > 0.63);
    rules::rules_mut(app.world_mut()).finish_party_picker();
    for tick in 11..=12 {
        step(&mut app, tick);
        assert_eq!(
            rules::rules(app.world()).game_mode_controller().mode(),
            GameMode::Explore
        );
        assert_eq!(state(&app), (true, true, 2));
    }
}

/// Multi-wrap playback (`dt * speed > 2 * length`) on any active looping animation (including non-main movement or
/// overlay clips without a `ClipSet::main()` match) replays every in-range `.evt` event and `ClipSound` for the
/// intermediate cycles (`SweepEvents` 0x00815990).
#[test]
fn multi_wrap_looping_clip_replays_all_events_and_sounds_even_without_clipset_main() {
    use crate::audio::creature_sound::{ClipNames, ClipSound};
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    use paragon_core::animation::clip_events::ClipEventKind;
    use std::time::Duration;

    #[derive(Resource, Default)]
    struct Heard {
        crossed: Vec<u32>,
        sounds: Vec<u32>,
    }

    /// One frame's step: two and a half cycles of the one-second clip.
    const STEP: Duration = Duration::from_millis(2500);

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin))
        .init_resource::<ClipNames>()
        .init_resource::<Heard>()
        .add_message::<ClipEventCrossed>()
        .add_message::<ClipSound>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
        .add_systems(
            Last,
            |mut events: MessageReader<ClipEventCrossed>,
             mut sounds: MessageReader<ClipSound>,
             mut heard: ResMut<Heard>| {
                heard.crossed.extend(
                    events
                        .read()
                        .filter(|m| m.id != ClipEventKind::AnimationDone.id())
                        .map(|m| m.id),
                );
                heard.sounds.extend(sounds.read().map(|m| m.id));
            },
        );
    // The animation's clock is `Time<Virtual>`, which cuts a frame's step to its cap (a quarter second unless set).
    app.world_mut().resource_mut::<Time<Virtual>>().set_max_delta(STEP);

    let mut clip = AnimationClip::default();
    clip.set_duration(1.0);
    let marks = [
        paragon_assets::ClipEvent {
            time: 0.25,
            id: 1, // attack impact (non-AbilityImpact)
            target: 1,
            text: "hit".into(),
        },
        paragon_assets::ClipEvent {
            time: 0.75,
            id: 100, // footstep sound mark
            target: 1,
            text: "step".into(),
        },
    ];
    add_events("mov.walkf.ani", &marks, &mut clip, |id| id == 100);
    let handle = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    app.world_mut()
        .resource_mut::<ClipNames>()
        .insert(&handle, "mov.walkf.ani", 1.0);
    let (graph, node) = AnimationGraph::from_clip(handle);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

    // No `ClipSet` component at all (covering movement, overlay, and cutscene looping nodes).
    let mut player = AnimationPlayer::default();
    player.play(node).repeat();
    app.world_mut().spawn((player, AnimationGraphHandle(graph)));

    // First update is Bevy's zero-delta warmup; second update steps by 2.5 s across 2.5 cycles of the 1.0 s clip:
    // cycle 0 tail (0.25, 0.75) + cycle 1 intermediate (0.25, 0.75) + cycle 2 head (0.25) = 3 impacts, 2 sounds.
    app.update();
    app.update();

    let heard = app.world().resource::<Heard>();
    assert_eq!(
        heard.crossed.iter().filter(|&&id| id == 1).count(),
        3,
        "expected 3 attack-impact marks across 2.5 cycles, got {:?}",
        heard.crossed
    );
    assert_eq!(
        heard.crossed.iter().filter(|&&id| id == 100).count(),
        2,
        "expected 2 footstep marks across 2.5 cycles, got {:?}",
        heard.crossed
    );
    assert_eq!(
        heard.sounds.len(),
        2,
        "expected 2 ClipSound messages across 2.5 cycles, got {:?}",
        heard.sounds
    );
}
