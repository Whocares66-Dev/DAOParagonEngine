//! The clips and rows fetched from the install: the animation table's rows, the trees' files.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::combat::ability::AbilityRow;
use paragon_core::game::commands::queue::Orders;
use paragon_core::game::commands::{ATTACK, INTERACT, PLAY_ANIMATION, USE_ABILITY, interact};
use paragon_core::game::performing::{DEATHBLOW_DEFAULT_CAST, Tree, row_transition};
use paragon_core::game::swing::FIRE;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;

/// apr_base, the appearances.
pub(in crate::scripting) const TABLE_APPEARANCE_ROWS: i32 = 2;

/// The clips of the PlayAnimation a creature is about to begin, made as it is asked, from its
/// appearance's trees (core's anb::ClipOf): the animation and what its `TransitionTo`s lead on to
/// (650 "Crouch Pray Enter", 652 its loop, 654 its exit), added to its graph and to its
/// `Performer`. The exe looks a clip up by the animation's row when the command runs, so a pattern
/// set by a script at run time (Lily's, 32, by bhm000ar_generic_area's Ambient_Start) is played as
/// one in the template is; Paragon once loaded the template's pattern's clips with the creature and
/// so played none of the other.
pub(in crate::scripting) fn fetch_clips(
    install: Option<Res<crate::world::level::Install>>,
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    table: Option<Res<Objects>>,
    draws: Query<&Draws>,
    orders: Query<&Orders>,
    objects: Query<&Object>,
    mut figures: FetchFigures,
) {
    let (Some(install), Some(pass), Some(table)) = (install, pass, table) else {
        return;
    };
    let install = &install.0;
    let data = InstallData::new(install, None);
    let command_of = |entity| {
        let orders = orders.get(entity).ok()?;
        orders.current.as_ref().or(orders.commands.front())
    };
    let is_creature = |id: u32| {
        table
            .entity(id)
            .and_then(|entity| objects.get(entity).ok())
            .is_some_and(|object| object.kind == ObjectType::Creature)
    };
    // The actor's step also readies the other side's clips, even if the partner has no command of its own.
    if let Some(command) = table.entity(pass.id).and_then(command_of)
        && let Some((partner, rows)) = interact::partner_rows(&data, pass.id, command, is_creature)
        && let Some(entity) = figures.objects.entity(partner)
    {
        figures.load(install, entity, rows, None);
    }

    let Some(entity) = pass.entity else { return };
    let Ok(draws) = draws.get(entity) else { return };
    if orders.get(draws.0).is_ok_and(|o| o.sub_actions.plays_animation()) {
        return;
    }
    let Some(command) = command_of(draws.0) else { return };
    match command.kind {
        INTERACT => figures.load(install, entity, interact::clip_rows(&data, command, is_creature), None),
        PLAY_ANIMATION => figures.load(install, entity, [command.int(0)], Some(&data)),
        USE_ABILITY => {
            if let Some(row) = AbilityRow::read(&data, command.int(0)) {
                figures.load(install, entity, [row.conjure_anim, row.cast_anim], Some(&data));
            }
        }
        ATTACK => {
            let needs_swings = figures.creatures.get(entity).is_ok_and(|(performer, ..)| {
                !performer.clips.contains_key(&DEATHBLOW_DEFAULT_CAST) && !performer.clips.contains_key(&FIRE)
            });
            if needs_swings {
                let swings = crate::scripting::attack::swings(install);
                figures.load(install, entity, swings.iter().copied(), None);
            }
        }
        _ => {}
    }
}

/// What [`fetch_clips`] loads the clips with and on: the graphs, the clips, the figures and the index of their objects.
#[derive(SystemParam)]
pub(in crate::scripting) struct FetchFigures<'w, 's> {
    assets: RowAssets<'w>,
    creatures: Query<
        'w,
        's,
        (
            &'static mut Performer,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
        ),
    >,
    objects: crate::scripting::ObjectDrawings<'w, 's>,
}

impl FetchFigures<'_, '_> {
    /// Interactions load each phase alone. Animation and ability starts also load up to two transitions.
    fn load(
        &mut self,
        install: &paragon_assets::Index,
        entity: Entity,
        rows: impl IntoIterator<Item = i32>,
        transitions: Option<&InstallData>,
    ) {
        let Ok((mut performer, graph, rest, tree)) = self.creatures.get_mut(entity) else {
            return;
        };
        for mut row in rows {
            for _ in 0..3 {
                if row <= 0 || performer.clips.contains_key(&row) {
                    break;
                }
                self.assets.load_row(install, graph, rest, *tree, &mut performer, row);
                let Some(data) = transitions else { break };
                row = row_transition(data, row);
            }
        }
    }
}

type EventTrack = Arc<[paragon_assets::ClipEvent]>;

/// A row can select a different clip after a weapon draw. Keep events with their file,
/// shared by playback, sound and gameplay. Mounting an override clears this cache.
#[derive(Default)]
struct EventTracks(Mutex<HashMap<String, Option<EventTrack>>>);

/// A clip's events in file order, if its event track exists and parses.
pub(crate) fn clip_events(install: &paragon_assets::Index, file: &str) -> Option<EventTrack> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let cache = install.kept(EventTracks::default);
    if let Some(events) = cache.0.lock().unwrap_or_else(PoisonError::into_inner).get(stem) {
        return events.clone();
    }
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|bytes| paragon_assets::clip_events(&bytes).ok())
        .map(EventTrack::from);
    cache
        .0
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(stem.to_owned(), events.clone());
    events
}

/// Read the clip's event file and pass its events to [`paragon_core::animation::event_time_ms`].
pub(crate) fn clip_event_ms(install: &paragon_assets::Index, file: &str, id: u32) -> Option<i32> {
    let events = clip_events(install, file)?;
    paragon_core::animation::event_time_ms(events.iter().map(|e| (e.id, e.time)), id)
}

/// The clip a creature plays for `row` (its own tree, or one lent: [`row_file`]), kept where its `.gad` holds a gob
/// track (field 4008, `AnimClip::HasGobAnim` 0x00A38F20), as `RootMotion::Start` (0x00A65BD0) keeps it and as an
/// effect's clip is (`effects::start_motion`); none for a clip without one, or no clip.
pub(crate) fn row_root_clip(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<paragon_core::ai::movement::root_motion::Clip> {
    let (file, _) = row_file(install, tree, performer, row)?;
    crate::creature::root_motion::gad(install, &file)
        .filter(|g| g.has_gob_anim())
        .map(crate::creature::root_motion::record_clip)
}

pub(crate) fn row_file(
    install: &paragon_assets::Index,
    _tree: crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<(String, Tree)> {
    played_file(install, performer.clips.trees(), performer.borrowed.as_deref(), row)
}

/// Search the active trees both for the requested row and for its single Replacement. A tree lent by an effect
/// comes first (ApplyAnimationTree kind 1, MoveTreeToPosition at 0x006B5CB4) in each search.
fn played_file(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    borrowed: Option<&str>,
    row: i32,
) -> Option<(String, Tree)> {
    paragon_core::animation::rows::play_lookup(&InstallData::new(install, None), row, true, |id| {
        if id == 0 {
            return None;
        }
        borrowed
            .and_then(|name| install.anim_clip_in_tree(name, id))
            .map(|file| (file, Tree::Lent))
            .or_else(|| tree_clip(install, trees, id).map(|file| (file, Tree::Own)))
    })
}

pub(crate) fn tree_file(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    played_file(install, trees, None, row).map(|(file, _)| file)
}

/// The file of a row's clip in the first tree of the list that has the row, with no Replacement (`HasAnimation`
/// 0x00694E70, the test over each tree from index 0).
pub(crate) fn tree_clip(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    trees.find_node_by_animation_id(row, |name, row| install.anim_clip_in_tree(&format!("{name}.anb"), row))
}

#[derive(SystemParam)]
pub(crate) struct RowAssets<'w> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
}

impl RowAssets<'_> {
    pub(crate) fn load_row(
        &mut self,
        install: &paragon_assets::Index,
        graph: &AnimationGraphHandle,
        rest: &crate::world::level::ClipRest,
        tree: crate::world::level::ClipTree,
        performer: &mut Performer,
        row: i32,
    ) -> Option<(AnimationNodeIndex, f32)> {
        let mut make = |file: &str, clip: &paragon_assets::Clip| {
            crate::creature::anim::figure_clip(
                &mut self.clip_assets,
                install,
                file,
                clip,
                &rest.0,
                rest.1,
                crate::creature::anim::Marks::Raised,
            )
        };
        load_row_with(install, &mut self.graphs, &mut make, graph, tree, performer, row)
    }
}

/// [`RowAssets::load_row`] with the clip of a file made by `make` (the clip another creature of the same rest and scale made, else
/// made now for the area's cache: `crate::creature::anim::figure_clip` over the app's clips, or over clips held apart
/// from the app's world across a rule, scripting/commands.rs).
pub(crate) fn load_row_with(
    install: &paragon_assets::Index,
    graphs: &mut Assets<AnimationGraph>,
    make: &mut dyn FnMut(&str, &paragon_assets::Clip) -> Handle<AnimationClip>,
    graph: &AnimationGraphHandle,
    tree: crate::world::level::ClipTree,
    performer: &mut Performer,
    row: i32,
) -> Option<(AnimationNodeIndex, f32)> {
    let Some((file, from)) = row_file(install, tree, performer, row) else {
        return performer.clips.get(&row).copied();
    };
    let have = match from {
        Tree::Lent => performer.borrowed_clips.get(&row),
        Tree::Own => performer.clips.get(&row),
    };
    if let Some(&have) = have {
        return Some(have);
    }
    // A clip made for the file already (another row or another arrangement of the list found it) is the row's now.
    if from == Tree::Own
        && let Some(&made) = performer.clips.file_clip(&file)
    {
        performer.clips.insert(row, made);
        return Some(made);
    }
    let clip = paragon_data::animation_clips::read_clip(install, &file).ok()?;
    let mut animations = graphs.get_mut(&graph.0)?;
    let handle = make(&file, &clip);
    let sampling = paragon_core::animation::clip_set::Sampling::of(clip.additive, clip.is_override);
    let parent = performer.layers.map_or(animations.root, |l| l.parent(sampling));
    let node = animations.add_clip(handle, 1.0, parent);
    performer.kinds.insert(node, sampling);
    match from {
        Tree::Lent => _ = performer.borrowed_clips.insert(row, (node, clip.length)),
        Tree::Own => {
            performer.clips.insert_file(&file, (node, clip.length));
            performer.clips.insert(row, (node, clip.length));
        }
    }
    Some((node, clip.length))
}

#[test]
fn event_tracks_preserve_suffix_order_and_round_the_millisecond_product() {
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-event-track"), None, None).unwrap();
    install.add_virtual_file("test", "bad.evt", vec![0]);
    assert!(clip_events(&install, "bad.ani").is_none());
    assert!(clip_events(&install, "absent.ani").is_none());
    let times = [0.999_999_999, 0.1];
    install.add_virtual_file("test", "rise.evt", super::tests_support::event_track(7, &times));
    assert!(clip_events(&install, "rise.ANI").is_none());
    // GetEventTimeMs (0x00A38780) rounds the product to 24 bits before truncation.
    assert_eq!(clip_event_ms(&install, "rise.ani", 7), Some(1000));
    assert_eq!(
        crate::scripting::abilities::cast_events(&install, "rise.ani"),
        [Some(1.0), None, None]
    );
    let track = clip_events(&install, "rise").unwrap();
    assert_eq!(track[1].time, times[1]);
    assert!(Arc::ptr_eq(&track, &clip_events(&install, "rise.ani").unwrap()));
    install.add_virtual_file("test", "rise.evt", super::tests_support::event_track(7, &[0.25]));
    assert_eq!(clip_events(&install, "rise.ani").unwrap()[0].time, 0.25);
}

#[test]
fn replacement_uses_the_current_trees_including_lent_nodes() {
    let install = super::tests_support::pose_install();
    let mut trees = paragon_core::animation::trees::TreeSet::default();
    assert_eq!(tree_file(&install, &trees, 149), None);
    trees.add("pose");
    assert_eq!(tree_clip(&install, &trees, 149), None);
    assert_eq!(tree_file(&install, &trees, 149).as_deref(), Some("rise.ani"));
    assert!(
        matches!(played_file(&install, &trees, Some("pose.anb"), 149), Some((file, Tree::Lent)) if file == "rise.ani")
    );
}
