//! The clips and rows fetched from the install: the animation table's rows, the trees' files.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::game::commands::queue::Orders;
use paragon_core::game::commands::{ATTACK, USE_ABILITY};
use paragon_core::game::performing::{Tree, ability_start_rows, row_transition};
use paragon_core::game::swing::AIM;
/// apr_base, the appearances.
pub(in crate::scripting) const TABLE_APPEARANCE_ROWS: i32 = 2;

/// Attack and ability commands consult the drawing’s loaded clips before playing.
/// PlayAnimation and InteractWithObject read timing from the active trees. Their
/// actors and partners load only the row selected for playback in show_played.
pub(in crate::scripting) fn fetch_clips(
    install: Option<Res<crate::world::level::Install>>,
    pass: Option<Res<crate::scripting::world_pass::PassCreature>>,
    draws: Query<&Draws>,
    orders: Query<&Orders>,
    mut figures: FetchFigures,
) {
    let (Some(install), Some(entity)) = (install, pass.and_then(|p| p.entity)) else {
        return;
    };
    let Ok(draws) = draws.get(entity) else { return };
    let Ok(orders) = orders.get(draws.0) else { return };
    let Some(command) = orders.current.as_ref().or(orders.commands.front()) else {
        return;
    };
    let install = &install.0;
    match command.kind {
        USE_ABILITY => {
            let data = InstallData::new(install, None);
            figures.load(install, entity, ability_start_rows(&data, command.int(0)), Some(&data));
        }
        ATTACK if !orders.sub_actions.plays_animation() => {
            let needs_swings = figures
                .creatures
                .get(entity)
                .is_ok_and(|(performer, ..)| performer.swings_loaded_stamp != Some(performer.clips.trees().stamp()));
            if needs_swings {
                let swings = crate::scripting::attack::swings(install);
                figures.load(
                    install,
                    entity,
                    swings.iter().copied().chain(std::iter::once(AIM)),
                    None,
                );
                if let Ok((mut performer, ..)) = figures.creatures.get_mut(entity) {
                    performer.swings_loaded_stamp = Some(performer.clips.trees().stamp());
                }
            }
        }
        _ => {}
    }
}

/// What [`fetch_clips`] loads the clips with and on: the graphs, the clips, the figures.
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
            Option<&'static mut crate::creature::clipset::ClipSet>,
        ),
    >,
}

impl FetchFigures<'_, '_> {
    /// Ability starts also load up to two transitions.
    fn load(
        &mut self,
        install: &paragon_assets::Index,
        entity: Entity,
        rows: impl IntoIterator<Item = i32>,
        transitions: Option<&InstallData>,
    ) {
        let Ok((mut performer, graph, rest, tree, mut clip_set)) = self.creatures.get_mut(entity) else {
            return;
        };
        for mut row in rows {
            for _ in 0..3 {
                if row <= 0 || performer.clips.contains_key(&row) {
                    break;
                }
                if let Some((node, _, Some(tree_name))) =
                    self.assets
                        .load_row_with_tree(install, graph, rest, *tree, &mut performer, row)
                    && let Some(set) = clip_set.as_deref_mut()
                {
                    set.set_node_tree(node, tree_name);
                }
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
/// track (field 4008, `AnimClip::HasGobAnim` 0x00A38F20), as `RootMotion::Start` (0x00A65BD0) keeps it.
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

/// Normalizes a root animation tree name: lowercased with any `.anb`/`.cub`/`.dlb` extension stripped
/// (`AnimBase::AddTree` 0x00A61B10, `AnimBase.cpp:2232-2239`; compared case-insensitively at `AnimBase.cpp:1547`).
fn normalize_tree_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    lower
        .strip_suffix(".anb")
        .or_else(|| lower.strip_suffix(".cub"))
        .or_else(|| lower.strip_suffix(".dlb"))
        .unwrap_or(&lower)
        .to_owned()
}

pub(crate) fn row_file(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<(String, Tree)> {
    row_file_with_tree(install, tree, performer, row).map(|(file, from, _)| (file, from))
}

/// Like [`row_file`], also returning the normalized root tree name that supplied the clip
/// (`AnimBase::FindTreeNameForClip` 0x00A5E730).
pub(crate) fn row_file_with_tree(
    install: &paragon_assets::Index,
    _tree: crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<(String, Tree, String)> {
    played_file_with_tree(install, performer.clips.trees(), performer.borrowed.as_deref(), row)
}

/// Search the active trees both for the requested row and for its single Replacement. A tree lent by an effect
/// comes first (ApplyAnimationTree kind 1, MoveTreeToPosition at 0x006B5CB4) in each search.
fn played_file_with_tree(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    borrowed: Option<&str>,
    row: i32,
) -> Option<(String, Tree, String)> {
    paragon_core::animation::rows::play_lookup(&InstallData::new(install, None), row, true, |id| {
        if id == 0 {
            return None;
        }
        borrowed
            .and_then(|name| {
                install
                    .anim_clip_in_tree(name, id)
                    .map(|file| (file, Tree::Lent, normalize_tree_name(name)))
            })
            .or_else(|| tree_clip_with_tree(install, trees, id).map(|(file, tree)| (file, Tree::Own, tree)))
    })
}

pub(crate) fn tree_file(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    played_file_with_tree(install, trees, None, row).map(|(file, _, _)| file)
}

/// The file of a row's clip in the first tree of the list that plays the row, with no Replacement: the trees a clip
/// is found in for playing, from index 0, an override tree passed over (`AnimBase::FindTreeNameForClip` 0x00A5E730
/// tests `isOverrideTree`, so a creature does not play its own sync-victim tree's clips on itself). Row 0 asks no tree
/// (`AnimBase::PlayAnimationById` 0x00A5E670 answers false for it before any lookup).
pub(crate) fn tree_clip(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    tree_clip_with_tree(install, trees, row).map(|(file, _)| file)
}

fn tree_clip_with_tree(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<(String, String)> {
    if row == 0 {
        return None;
    }
    trees.ask("", |name| {
        install
            .anim_clip_in_tree(&format!("{name}.anb"), row)
            .map(|file| (file, normalize_tree_name(name)))
    })
}

fn load_row_inner(
    graphs: &mut ResMut<'_, Assets<AnimationGraph>>,
    named: &mut crate::audio::creature_sound::NamedClips<'_>,
    install: &paragon_assets::Index,
    graph: &AnimationGraphHandle,
    rest: &crate::world::level::ClipRest,
    performer: &mut Performer,
    row: i32,
) -> Option<(AnimationNodeIndex, f32, Option<String>)> {
    let Some((file, from, tree_name)) =
        played_file_with_tree(install, performer.clips.trees(), performer.borrowed.as_deref(), row)
    else {
        return performer.clips.get(&row).map(|&(node, len)| (node, len, None));
    };
    let have = match from {
        Tree::Lent => performer.borrowed_clips.get(&row),
        Tree::Own => performer.clips.get(&row),
    };
    if let Some(&(node, len)) = have {
        return Some((node, len, Some(tree_name)));
    }
    // A clip made for the file already (another row or another arrangement of the list found it) is the row's now.
    if from == Tree::Own
        && let Some(&made) = performer.clips.file_clip(&file)
    {
        performer.clips.insert(row, made);
        return Some((made.0, made.1, Some(tree_name)));
    }
    let clip = paragon_data::animation_clips::read_clip(install, &file).ok()?;
    let mut animations = graphs.get_mut(&graph.0)?;
    let handle = crate::creature::anim::figure_clip(
        named,
        install,
        &file,
        &clip,
        &rest.0,
        rest.1,
        crate::creature::anim::Marks::Raised,
    );
    let sampling = paragon_core::animation::clip_set::Sampling::of(clip.additive, clip.is_override);
    let parent = performer.layers.map_or(animations.root, |l| l.parent(sampling));
    let node = animations.add_clip(handle, 1.0, parent);
    performer.kinds.insert(node, sampling);
    if sampling == paragon_core::animation::clip_set::Sampling::Additive
        && performer.rest_baseline.is_none()
        && let Some(layers) = performer.layers
        && let Some(baseline) = crate::creature::anim::rest_baseline_clip(rest.0.keys().cloned(), &rest.0, &rest.2)
    {
        let baseline_handle = named.assets.add(baseline);
        performer.rest_baseline = Some(animations.add_clip(baseline_handle, 1.0, layers.base));
    }
    match from {
        Tree::Lent => _ = performer.borrowed_clips.insert(row, (node, clip.length)),
        Tree::Own => {
            performer.clips.insert_file(&file, (node, clip.length));
            performer.clips.insert(row, (node, clip.length));
        }
    }
    Some((node, clip.length, Some(tree_name)))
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
        self.load_row_with_tree(install, graph, rest, tree, performer, row)
            .map(|(node, len, _)| (node, len))
    }

    /// Loads `row` into the creature's graph and returns `(node, length, root_tree_name)`.
    pub(crate) fn load_row_with_tree(
        &mut self,
        install: &paragon_assets::Index,
        graph: &AnimationGraphHandle,
        rest: &crate::world::level::ClipRest,
        _tree: crate::world::level::ClipTree,
        performer: &mut Performer,
        row: i32,
    ) -> Option<(AnimationNodeIndex, f32, Option<String>)> {
        load_row_inner(
            &mut self.graphs,
            &mut self.clip_assets,
            install,
            graph,
            rest,
            performer,
            row,
        )
    }
}

/// Optional clip-loading resources for systems that also run in minimal unit tests without animation asset stores.
#[derive(SystemParam)]
pub(in crate::scripting) struct OptionalRowAssets<'w> {
    graphs: Option<ResMut<'w, Assets<AnimationGraph>>>,
    clip_assets: Option<crate::audio::creature_sound::NamedClips<'w>>,
}

impl OptionalRowAssets<'_> {
    pub(in crate::scripting) fn load_row(
        &mut self,
        install: &paragon_assets::Index,
        graph: &AnimationGraphHandle,
        rest: &crate::world::level::ClipRest,
        tree: crate::world::level::ClipTree,
        performer: &mut Performer,
        row: i32,
    ) -> Option<(AnimationNodeIndex, f32)> {
        self.load_row_with_tree(install, graph, rest, tree, performer, row)
            .map(|(node, len, _)| (node, len))
    }

    pub(in crate::scripting) fn load_row_with_tree(
        &mut self,
        install: &paragon_assets::Index,
        graph: &AnimationGraphHandle,
        rest: &crate::world::level::ClipRest,
        _tree: crate::world::level::ClipTree,
        performer: &mut Performer,
        row: i32,
    ) -> Option<(AnimationNodeIndex, f32, Option<String>)> {
        // Neither store is written here: a row with no clip to make leaves both as they were.
        let (Some(graphs), Some(named)) = (self.graphs.as_mut(), self.clip_assets.as_mut()) else {
            return performer.clips.get(&row).map(|&(node, len)| (node, len, None));
        };
        load_row_inner(graphs, named, install, graph, rest, performer, row)
    }
}

/// Loads `row` on demand for `entity` directly against `&mut World` (used by `drive_weapon_state`).
pub(in crate::scripting) fn load_row_in_world(
    world: &mut World,
    entity: Entity,
    row: i32,
) -> Option<(AnimationNodeIndex, f32)> {
    let install = crate::world::level::Install::of(world)?;
    let graph = world.get::<AnimationGraphHandle>(entity)?.clone();
    let tree = *world.get::<crate::world::level::ClipTree>(entity)?;
    let rest = world.get::<crate::world::level::ClipRest>(entity)?.clone();
    let (file, from, tree_name) = {
        let performer = world.get::<Performer>(entity)?;
        let Some((file, from, tree_name)) = row_file_with_tree(&install, tree, performer, row) else {
            return performer.clips.get(&row).copied();
        };
        if from == Tree::Own
            && let Some(&have) = performer.clips.get(&row)
        {
            if let Some(mut set) = world.get_mut::<crate::creature::clipset::ClipSet>(entity) {
                set.set_node_tree(have.0, tree_name);
            }
            return Some(have);
        }
        (file, from, tree_name)
    };
    if from == Tree::Own {
        let cached = world
            .get::<Performer>(entity)
            .and_then(|p| p.clips.file_clip(&file).copied());
        if let Some(made) = cached {
            if let Some(mut performer) = world.get_mut::<Performer>(entity) {
                performer.clips.insert(row, made);
            }
            if let Some(mut set) = world.get_mut::<crate::creature::clipset::ClipSet>(entity) {
                set.set_node_tree(made.0, tree_name);
            }
            return Some(made);
        }
    } else if let Some(&have) = world.get::<Performer>(entity)?.borrowed_clips.get(&row) {
        if let Some(mut set) = world.get_mut::<crate::creature::clipset::ClipSet>(entity) {
            set.set_node_tree(have.0, tree_name);
        }
        return Some(have);
    }
    if !world.contains_resource::<Assets<AnimationGraph>>()
        || !world.contains_resource::<Assets<AnimationClip>>()
        || !world.contains_resource::<crate::audio::creature_sound::ClipNames>()
        || !world.contains_resource::<crate::creature::anim::ClipCache>()
    {
        return None;
    }
    let clip = paragon_data::animation_clips::read_clip(&install, &file).ok()?;
    let mut state = bevy::ecs::system::SystemState::<crate::audio::creature_sound::NamedClips>::new(world);
    let handle = {
        let mut named = state.get_mut(world).ok()?;
        crate::creature::anim::figure_clip(
            &mut named,
            &install,
            &file,
            &clip,
            &rest.0,
            rest.1,
            crate::creature::anim::Marks::Raised,
        )
    };
    let sampling = paragon_core::animation::clip_set::Sampling::of(clip.additive, clip.is_override);
    let (layers, needs_baseline) = {
        let performer = world.get::<Performer>(entity)?;
        (
            performer.layers,
            sampling == paragon_core::animation::clip_set::Sampling::Additive && performer.rest_baseline.is_none(),
        )
    };
    let baseline_handle = if needs_baseline
        && layers.is_some()
        && let Some(baseline) = crate::creature::anim::rest_baseline_clip(rest.0.keys().cloned(), &rest.0, &rest.2)
    {
        Some(world.resource_mut::<Assets<AnimationClip>>().add(baseline))
    } else {
        None
    };
    let (node, baseline_node) = {
        let mut graphs = world.resource_mut::<Assets<AnimationGraph>>();
        let mut animations = graphs.get_mut(&graph.0)?;
        let parent = layers.map_or(animations.root, |l| l.parent(sampling));
        let node = animations.add_clip(handle, 1.0, parent);
        let baseline_node = baseline_handle
            .zip(layers)
            .map(|(h, l)| animations.add_clip(h, 1.0, l.base));
        (node, baseline_node)
    };
    {
        let mut performer = world.get_mut::<Performer>(entity)?;
        performer.kinds.insert(node, sampling);
        if let Some(bn) = baseline_node {
            performer.rest_baseline = Some(bn);
        }
        match from {
            Tree::Lent => _ = performer.borrowed_clips.insert(row, (node, clip.length)),
            Tree::Own => {
                performer.clips.insert_file(&file, (node, clip.length));
                performer.clips.insert(row, (node, clip.length));
            }
        }
    }
    if let Some(mut set) = world.get_mut::<crate::creature::clipset::ClipSet>(entity) {
        set.set_node_tree(node, tree_name);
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
    assert!(matches!(
        played_file_with_tree(&install, &trees, Some("pose.anb"), 149),
        Some((file, Tree::Lent, tree)) if file == "rise.ani" && tree == "pose"
    ));
}
