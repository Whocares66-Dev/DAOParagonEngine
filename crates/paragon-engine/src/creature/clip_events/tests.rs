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
    add_events("stop", &[], &mut clip, |_| false);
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
    assert!(
        app.world().resource::<Heard>().0.is_empty(),
        "a Done before the clip ran out"
    );
    for _ in 0..3 {
        app.update();
    }
    let done = ClipEventKind::AnimationDone.id();
    let heard = &app.world().resource::<Heard>().0;
    for entity in [silent, full] {
        let dones: Vec<_> = heard.iter().filter(|h| h.0 == entity && h.1 == done).collect();
        assert_eq!(dones.len(), 1, "{entity}: {heard:?}");
    }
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
            .run_system_once(
                move |children: Query<&Children>, names: Query<&Name>, mut visibility: Query<&mut Visibility>| {
                    update_head_part_visibility(figure, headless, None, &children, &names, &mut visibility);
                },
            )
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
