//! The clips and rows fetched from the install: the animation table's rows, the trees' files.

use crate::scripting::abilities::cast_events;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::{ScriptObject, ScriptWorld};
use bevy::prelude::*;
use paragon_core::game::commands::{PLAY_ANIMATION, USE_ABILITY};
use paragon_core::game::performing::{Tree, row_transition};

/// The animation tables' number among the m2da tables (anim_base): `TransitionTo` is a row's next.
pub(crate) const TABLE_ANIMATIONS: i32 = 0;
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
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
    pass: Res<crate::scripting::world_pass::PassCreature>,
    objects: crate::scripting::Objects,
) {
    // An interaction's creature partner plays its clip of the other side in the actor's step (`InteractWithObject` 0x007A6EA0),
    // whether or not it has a command of its own: this step, the actor's, readies the partner's rows, its entity found by
    // its id.
    let rows = InstallData::new(&install.0, None);
    let partner = paragon_core::game::commands::interact::partner_rows(&world.0, pass.id, &rows); // CALL 0x007A7206
    if let Some((partner, owed)) = partner
        && let Some(entity) = objects.entity(partner)
        && let Ok((_, mut performer, graph, rest, tree)) = creatures.get_mut(entity)
    {
        for &row in &owed {
            if !performer.clips.contains_key(&row) {
                load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    row,
                );
            }
        }
    }
    let mut turn = creatures.iter_many_mut(&pass.entity);
    while let Some(item) = turn.fetch_next() {
        // The creature's entity where it is not of this query (no performer) is passed by.
        let Ok((object, mut performer, graph, rest, tree)) = item else {
            continue;
        };
        let Some(o) = world.0.get(object.0) else { continue };
        if o.sub_actions.plays_animation() {
            continue;
        }
        let Some(command) = o.current.as_ref().or(o.commands.front()).filter(|c| {
            c.kind == PLAY_ANIMATION || c.kind == USE_ABILITY || c.kind == paragon_core::game::commands::INTERACT
        }) else {
            continue;
        };
        let data = InstallData::new(&install.0, None);
        if command.kind == paragon_core::game::commands::INTERACT {
            // An interaction's clips: its table's cells for this creature's side (sub-action 53, 0x007A4BC0), each made as
            // the row is, with no chain after it.
            for row in paragon_core::game::commands::interact::clip_rows(&world.0, &data, command) {
                if !performer.clips.contains_key(&row) {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    );
                }
            }
            continue;
        }
        // A PlayAnimation's row; an ability's conjure and cast rows (its CastAnim, the talents' `sw_tal_*` among them,
        // which the creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
        let first = command.ints.first().copied().unwrap_or(0);
        let starts = paragon_core::game::performing::start_rows(&data, command.kind == PLAY_ANIMATION, first);
        for mut row in starts {
            // The chain of rows, a loop's exit and a one-shot's next, as far as the exe's sub-action goes (two).
            for _ in 0..3 {
                if row <= 0 || performer.clips.contains_key(&row) {
                    break;
                }
                load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    row,
                );
                row = row_transition(&data, row);
            }
        }
    }
}

/// The file a row's clip is read from, and whether it is the effect creator's override tree's: the creator's tree is
/// searched first (the tree is loaded with `ApplyAnimationTree` kind 1, which moves it to position 0 of the creature's tree list:
/// `AnimBase::MoveTreeToPosition` 0x00A60810 called at 0x006B5CB4; the humanoid's own trees have no clip for the monster's grab
/// rows, which the override tree holds), then the creature's own trees in the list's order (`HasAnimation` 0x00694E70 and
/// `AnimBase::GetNodeById` 0x00A5E390 take the first tree from index 0 that has the row, as `own_cast_clip`'s).
/// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780) of the clip `file`: the first event of this id in whole
/// milliseconds, none where the clip has none or no events file (`paragon_core::animation::event_time_ms`).
pub(crate) fn clip_event_ms(install: &daolib_sys::Index, file: &str, id: u32) -> Option<i32> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())?;
    paragon_core::animation::event_time_ms(events.iter().map(|e| (e.id, e.time)), id)
}

pub(crate) fn row_file(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<(String, Tree)> {
    let borrowed = performer
        .borrowed
        .as_deref()
        .and_then(|name| install.anim_clip_in_tree(name, row));
    if let Some(file) = borrowed {
        return Some((file, Tree::Lent));
    }
    tree_file(install, tree, performer.clips.trees(), row).map(|file| (file, Tree::Own))
}

/// The file a row's clip is read from in a list of trees: the first tree of the list that has the row (the animation set's
/// search, 0x00A5E390 over each tree from index 0), else core's lookup, which takes the row's `Replacement` where the creature's
/// trees lack the row (`CCObject::Play` 0x0069B3D0).
pub(crate) fn tree_file(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    tree_clip(install, trees, row).or_else(|| install.anim_clip(tree.appearance, tree.gender, row))
}

/// The file of a row's clip in the first tree of the list that has the row, with no Replacement (`HasAnimation` 0x00694E70, the
/// test over each tree from index 0).
pub(crate) fn tree_clip(
    install: &daolib_sys::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    trees.find_node_by_animation_id(row, |name, row| install.anim_clip_in_tree(&format!("{name}.anb"), row))
}

pub(crate) fn load_row(
    install: &daolib_sys::Index,
    graphs: &mut Assets<AnimationGraph>,
    clip_assets: &mut crate::audio::creature_sound::NamedClips,
    graph: &AnimationGraphHandle,
    rest: &crate::world::level::ClipRest,
    tree: &crate::world::level::ClipTree,
    performer: &mut Performer,
    row: i32,
) -> Option<(AnimationNodeIndex, f32)> {
    let mut make = |file: &str, clip: &daolib_sys::Clip| {
        crate::creature::anim::figure_clip(
            clip_assets,
            install,
            file,
            clip,
            &rest.0,
            rest.1,
            crate::creature::anim::Marks::Raised,
        )
    };
    load_row_with(install, graphs, &mut make, graph, tree, performer, row)
}

/// [`load_row`] with the clip of a file made by `make` (the clip another creature of the same rest and scale made, else
/// made now for the area's cache: `crate::creature::anim::figure_clip` over the app's clips, or over clips held apart
/// from the app's world across a rule, scripting/commands.rs).
pub(crate) fn load_row_with(
    install: &daolib_sys::Index,
    graphs: &mut Assets<AnimationGraph>,
    make: &mut dyn FnMut(&str, &daolib_sys::Clip) -> Handle<AnimationClip>,
    graph: &AnimationGraphHandle,
    tree: &crate::world::level::ClipTree,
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
        performer.clips.insert_loaded(row, made);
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
            performer.clips.insert_loaded(row, (node, clip.length));
            performer
                .cast_events
                .entry(row)
                .or_insert_with(|| cast_events(install, &file));
        }
    }
    Some((node, clip.length))
}
