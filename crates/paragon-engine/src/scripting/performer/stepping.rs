//! What a command's step asks of a creature's clips: a row's step seconds and its own clip's, a row played, a clip let
//! run out; and the clips traced.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{clip_event_ms, tree_clip};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::game::performing::row_transition;
use paragon_core::world::state::object::Object;

/// PARAGON_ANIM_TRACE: each creature's main clip as it changes, by its anim_base row, in the log ("anim <t> s: object
/// <id> <tag> row <row>, <length> s"), the line Eluvian's animation.played (Eluvian #165) gives of the game, so the two
/// timelines of a fight can be diffed. One observer, so no play call is touched: the clip found back by the Performer's
/// row table.
pub(in crate::scripting) fn trace_clips(
    time: Res<Time>,
    objects: Query<&Object>,
    mut last: Local<HashMap<Entity, AnimationNodeIndex>>,
    creatures: Query<(Entity, &Draws, &Performer, &ClipSet)>,
) {
    for (entity, draws, performer, transitions) in &creatures {
        let Some(main) = transitions.main() else {
            continue;
        };
        if last.insert(entity, main) == Some(main) {
            continue;
        }
        let row = if main == performer.pause {
            Some((1, 0.0))
        } else {
            performer
                .clips
                .iter()
                .find(|(_, (node, _))| *node == main)
                .map(|(row, (_, length))| (*row, *length))
        };
        let Ok(o) = objects.get(draws.0) else {
            continue;
        };
        let (object, tag) = (o.id, o.tag.as_str());
        if let Some((row, length)) = row {
            info!(
                "anim {:.2} s: object {object} {tag} row {row}, {length:.2} s",
                time.elapsed_secs()
            );
        } else {
            info!(
                "anim {:.2} s: object {object} {tag} a clip of no row (walk, run or a cut's)",
                time.elapsed_secs()
            );
        }
    }
}

/// Part of `CCObject::AnimationStepLength` (0x006957A0): [`step_length_ms`] of a creature in the world over its
/// performer's own nodes ([`node_file`]), in seconds, its rows' looping the body's trees before the table
/// (`CCObject::IsAnimationLooping` 0x00695390) and its killer's rows the world's
/// (`paragon_core::game::effects::death::killer_rows`).
pub(in crate::scripting) fn step_seconds(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &paragon_core::world::World,
    object: u32,
    performer: &Performer,
    row: i32,
) -> f32 {
    let data = InstallData::new(install, talks);
    let looping = |r: i32| paragon_core::game::effects::animation::object_animation_loops(world, &data, object, r);
    let killer = paragon_core::game::effects::death::killer_rows(world, object);
    let node = |r| node_file(install, performer, r);
    paragon_core::ai::movement::ms_seconds(step_length_ms(install, &data, &node, row, &looping, killer))
}

/// Part of `CCObject::AnimationStepLength` (0x006957A0): the one builder of the row facts core's
/// `animation_step_length` asks of a creature (`StepRows`), in milliseconds, for every user: a command's step
/// (`PlayAnimation` 0x007A4390), an effect's clip (`PlayClipTimed` 0x007A4D50, at 0x007A4D5F), a play's blend
/// (`CCObject::Play` 0x0069B3D0), a death (the ExecuteEffect sub-action's timer, 0x007AB1D4) and a cast
/// (0x007A44AE). `node` is `FindNodeByAnimationId` (0x00A5E500): the clip file of the creature's own node for a row,
/// none where its trees have none; a row loaded through its Replacement is no node of the creature's, so it gives
/// neither its length nor its events. Each row's length is [`node_length_ms`] (a row its trees lack but which has an
/// AnimName is -1000 ms, not 0); `looping` is `IsAnimationLooping` of a row, `killer` the killer's deathblow and death
/// rows.
pub(crate) fn step_length_ms(
    install: &paragon_assets::Index,
    data: &InstallData,
    node: &dyn Fn(i32) -> Option<String>,
    row: i32,
    looping: &dyn Fn(i32) -> bool,
    killer: Option<(i32, i32)>,
) -> i32 {
    paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &|r| node_length_ms(install, data, node, r),
            has_node: &|r| node(r).is_some(),
            loops: looping,
            transition_to: &|r| row_transition(data, r),
            event_ms: &|r, id| node(r).and_then(|f| clip_event_ms(install, &f, id as u32)),
            killer,
        },
        row,
    )
}

/// Part of `AnimBase::GetNodeLengthById` (0x00A5F7A0): core's `get_node_length_by_id` of a row over the creature's own
/// node (`node`, as [`step_length_ms`] takes it): its clip's length, else -1000 ms for a row with an AnimName
/// (`GdaTables::GetAnimName` 0x005CB720's found flag, tested at 0x00A5F7FB: core's `get_anim_name`), else 0. What
/// `AnimationStepLength` sums and `CCObject::AnimationLength` (0x00694E50) answers.
pub(in crate::scripting) fn node_length_ms(
    install: &paragon_assets::Index,
    data: &InstallData,
    node: &dyn Fn(i32) -> Option<String>,
    row: i32,
) -> i32 {
    let seconds = own_clip_seconds(install, node, row);
    let named = seconds.is_none() && paragon_core::animation::rows::get_anim_name(data, row).is_some();
    paragon_core::animation::get_node_length_by_id(row, seconds, named)
}

/// Part of `AnimBase::FindNodeByAnimationId` (0x00A5E500): the clip file of a performer's own node for a row, its lent
/// tree's first, then core's search of its trees (`clips::tree_clip`). Only a node in the current trees can supply
/// timing or events: a visual replacement can be a long idle clip, for example when the body lacks the modal enter and
/// exit rows.
pub(in crate::scripting) fn node_file(
    install: &paragon_assets::Index,
    performer: &Performer,
    row: i32,
) -> Option<String> {
    performer
        .borrowed
        .as_deref()
        .and_then(|tree| install.anim_clip_in_tree(tree, row))
        .or_else(|| tree_clip(install, performer.clips.trees(), row))
}

#[test]
fn modal_step_does_not_wait_for_a_replacement_idle() {
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Int, Text};

    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-modal-rows"), None, None).unwrap();
    install.add_virtual_file(
        "test",
        "m2da_base.gda",
        test_table(&["ID", "Worksheet"], &[&[Int(0), Text("anim_base".into())]]),
    );
    install.add_virtual_file(
        "test",
        "anim_base.gda",
        test_table(
            &["ID", "AnimName", "Replacement"],
            &[
                &[Int(136), Text("enter".into()), Int(1)],
                &[Int(137), Text("exit".into()), Int(1)],
            ],
        ),
    );
    let mut world = paragon_core::world::World::default();
    let actor = world.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "c",
        "c",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    let idle = AnimationNodeIndex::new(1);
    // The picture already resolved both missing stance rows through their idle replacement.
    let performer = Performer::new(idle, [136, 137].map(|row| (row, (idle, 9.967))).into_iter().collect());
    for row in [136, 137] {
        assert!(performer.clip(row).is_some());
        assert_eq!(step_seconds(&install, None, &world, actor, &performer, row), -1.0);
        // An effect's one-shot (`PlayClipTimed` 0x007A4D50) is timed by the same step length: not the replacement's
        // 9.967 s it was given from the clips loaded for the picture.
        let data = InstallData::new(&install, None);
        let node = |r| node_file(&install, &performer, r);
        assert_eq!(step_length_ms(&install, &data, &node, row, &|_| false, None), -1000);
    }
}

/// `AnimationStepLength` (0x006957A0) sums `GetNodeLengthById` (0x00A5F7A0) along TransitionTo: row 148 ("fall", an
/// AnimName none of the creature's trees has) is -1000 ms, then 152 (1 s) and 364 (2 s), so the step is 2 s. The play's
/// step length (`Data::animation_step_length`, which `CCObject::Play` 0x0069B3D0 blends by) took the missing row as 0
/// (3 s) where the command's step gave 2 s: every user now has the one builder's facts.
#[test]
fn every_step_length_takes_a_missing_named_row_as_minus_1000_ms() {
    use paragon_core::world::game::Data;
    let (app, drawing, creature) = super::tests_support::pose_app();
    let install = &app.world().resource::<crate::world::level::Install>().0;
    let world = crate::scripting::rules::rules(app.world());
    let performer = app.world().get::<Performer>(drawing).unwrap();
    assert_eq!(
        InstallData::new(install, None).animation_step_length(world, creature, 148),
        2000
    );
    assert_eq!(step_seconds(install, None, world, creature, performer, 148), 2.0);
}

#[test]
fn a_cached_replacement_plays_and_records_the_lent_nodes_row() {
    let (mut app, drawing, creature) = super::tests_support::pose_app();
    let install = app.world().resource::<crate::world::level::Install>().0.clone();
    let data = InstallData::new(&install, None);
    // Loading the picture's substitute for 149 must not make 149 a node in the creature's trees.
    app.world_mut()
        .get_mut::<Performer>(drawing)
        .unwrap()
        .clips
        .insert(149, (AnimationNodeIndex::new(2), 1.0));
    let world = crate::scripting::rules::rules_mut(app.world_mut());
    let shown = paragon_core::animation::play::played(world, &data, creature, 149, 1.0, -1.0, false).unwrap();
    assert_eq!(shown.row, 152);
    assert_eq!(world.playing(creature), Some(152));
    assert_eq!(world.playing_rows(creature).unwrap().next(), 364);
}

#[test]
fn a_lent_node_times_the_step_before_its_clip_is_loaded() {
    let (app, drawing, _) = super::tests_support::pose_app();
    let install = app.world().resource::<crate::world::level::Install>();
    let performer = app.world().get::<Performer>(drawing).unwrap();
    assert!(performer.clip(152).is_none());
    let node = |r| node_file(&install.0, performer, r);
    assert_eq!(own_clip_seconds(&install.0, &node, 152), Some(1.0));
}

/// The flight handler (0x007A2B60) reads collision-off and impact from the creature's animation node,
/// even when this is its first play. A cached replacement cannot supply either mark.
pub(in crate::scripting) fn fly_clip(
    install: &paragon_assets::Index,
    performer: &Performer,
    row: i32,
) -> Option<paragon_core::game::carry_out::FlyClip> {
    let file = node_file(install, performer, row)?;
    let length = paragon_data::animation_clips::read_clip(install, &file).ok()?.length;
    let marks = super::clips::clip_events(install, &file).unwrap_or_default();
    let event = |id| paragon_core::animation::event_time_ms(marks.iter().map(|e| (e.id, e.time)), id).unwrap_or(-1);
    Some(paragon_core::game::carry_out::FlyClip {
        collision_ms: event(0x23), // 0x007A2F7A
        impact_ms: event(0x24),    // 0x007A2F9D
        length_ms: paragon_core::animation::get_node_length_by_id(row, Some(length), true),
    })
}

#[test]
fn a_flight_reads_the_tree_and_events_before_the_first_play() {
    let (app, drawing, _) = super::tests_support::pose_app();
    let index = &app.world().resource::<crate::world::level::Install>().0;
    let performer = app.world().get::<Performer>(drawing).unwrap();
    assert!(performer.clip(364).is_none());
    index.add_virtual_file(
        "test",
        "die.evt",
        super::tests_support::event_track(0x23, &[0.25, 0.75]),
    );
    let flight = fly_clip(index, performer, 364).unwrap();
    assert_eq!(
        (flight.collision_ms, flight.impact_ms, flight.length_ms),
        (250, -1, 2000)
    );
    assert_eq!(fly_clip(index, performer, 148), None);
}

/// The seconds of the clip of a creature's own node for a row (`node`, [`node_file`] of its performer), none where its
/// trees have no such node: what times a
/// PlayAnimation's step (core's `step_animation`). The clip played may be a Replacement's (core's lookup, for the
/// picture), but the step is timed by the creature's own node (0x00A5F7A0 takes no Replacement): one its trees lack has
/// the length -1 s (`ModelAnimationTree::GetClipLength` 0x00813E60), so the step is untimed and the command ends at its
/// next step, as vanilla's arcane horror's taunt 149 (talent_threaten, which its trees lack) ends in 0.05 s (#213).
pub(in crate::scripting) fn own_clip_seconds(
    install: &paragon_assets::Index,
    node: &dyn Fn(i32) -> Option<String>,
    row: i32,
) -> Option<f32> {
    let file = node(row)?;
    // A later row in a transition chain may not have been loaded into the animation graph yet.
    paragon_data::animation_clips::read_clip(install, &file)
        .ok()
        .map(|clip| clip.length)
}

/// What a command's end leaves of its clip, as the exe does: nothing is stopped (`Commands::PlayAnimationEnd`
/// 0x00746E80 plays nothing; `CCObject::OnAnimEventAnimationDone` 0x00696C50 returns at once for a looping clip). A
/// looping clip goes on playing; a one-shot runs to its end and hands on to its TransitionTo, the first loop, the pause
/// where there is none (the Done event's handler, 3.0 blend).
pub(crate) fn let_clip_run_out(
    performer: &Performer,
    transitions: &mut ClipSet,
    player: &AnimationPlayer,
    trees: &paragon_core::animation::trees::TreeSet,
    data: &InstallData,
    row: i32,
) {
    let ends = transitions
        .main()
        .and_then(|m| player.animation(m))
        .is_some_and(|a| a.repeat_mode() == bevy::animation::RepeatAnimation::Never);
    if ends {
        // Whether a row loops is the body's (`AnimBase::IsAnimationLooping` 0x00A5E940: its `trees` before the table).
        transitions.follow(
            row,
            performer.pause,
            |r| row_transition(data, r),
            |r| paragon_core::animation::body_animation_loops(data, Some(trees), r),
            |r| performer.clip(r).map(|c| c.0),
        );
    }
}
