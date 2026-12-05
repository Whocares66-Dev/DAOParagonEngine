//! The clips and rows fetched from the install: the animation table's rows, the trees' files.

use crate::scripting::abilities::cast_events;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::{Draws, rules};
use bevy::ecs::system::{SystemParam, SystemState};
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
///
/// Exclusive, at the creature's turn in the world pass: the rows are read from core's world, then loaded on the figures.
pub(in crate::scripting) fn fetch_clips(world: &mut World, figures: &mut SystemState<FetchFigures>) {
    let Some(install) = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone())
    else {
        return;
    };
    let Some((pass_id, pass_entity)) = world
        .get_resource::<crate::scripting::world_pass::PassCreature>()
        .map(|p| (p.id, p.entity))
    else {
        return;
    };
    if !rules::has_rules(world) {
        return;
    }
    let data = InstallData::new(&install, None);
    // The turn's creature, read off the object its drawing draws.
    let turn_orders = pass_entity
        .and_then(|e| world.get::<Draws>(e))
        .and_then(|d| world.get::<paragon_core::game::commands::queue::Orders>(d.0));
    let rules = rules::rules(world);
    // An interaction's creature partner plays its clip of the other side in the actor's step (`InteractWithObject` 0x007A6EA0),
    // whether or not it has a command of its own: this step, the actor's, readies the partner's rows, its entity found by
    // its id.
    let partner = paragon_core::game::commands::interact::partner_rows(rules, pass_id, &data); // CALL 0x007A7206
    // The rows the turn's command asks for: an interaction's clips, or a PlayAnimation's and an ability's first rows, each
    // with the chain after it.
    let wanted = turn_orders.and_then(|o| {
        if o.sub_actions.plays_animation() {
            return None;
        }
        let command = o.current.as_ref().or(o.commands.front()).filter(|c| {
            c.kind == PLAY_ANIMATION || c.kind == USE_ABILITY || c.kind == paragon_core::game::commands::INTERACT
        })?;
        Some(if command.kind == paragon_core::game::commands::INTERACT {
            Wanted::Interact(paragon_core::game::commands::interact::clip_rows(rules, &data, command))
        } else {
            let first = command.ints.first().copied().unwrap_or(0);
            Wanted::Starts(paragon_core::game::performing::start_rows(
                &data,
                command.kind == PLAY_ANIMATION,
                first,
            ))
        })
    });
    let Ok(FetchFigures {
        mut graphs,
        mut clip_assets,
        mut creatures,
        objects,
    }) = figures.get_mut(world)
    else {
        return;
    };
    if let Some((partner, owed)) = partner
        && let Some(entity) = objects.entity(partner)
        && let Ok((mut performer, graph, rest, tree)) = creatures.get_mut(entity)
    {
        for &row in &owed {
            if !performer.clips.contains_key(&row) {
                load_row(
                    &install,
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
    let (Some(wanted), Some(entity)) = (wanted, pass_entity) else {
        return;
    };
    // The creature's entity where it is not of this query (no performer) is passed by.
    let Ok((mut performer, graph, rest, tree)) = creatures.get_mut(entity) else {
        return;
    };
    match wanted {
        Wanted::Interact(rows) => {
            // An interaction's clips: its table's cells for this creature's side (sub-action 53, 0x007A4BC0), each made as
            // the row is, with no chain after it.
            for row in rows {
                if !performer.clips.contains_key(&row) {
                    load_row(
                        &install,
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
        Wanted::Starts(starts) => {
            // A PlayAnimation's row; an ability's conjure and cast rows (its CastAnim, the talents' `sw_tal_*` among them,
            // which the creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
            for mut row in starts {
                // The chain of rows, a loop's exit and a one-shot's next, as far as the exe's sub-action goes (two).
                for _ in 0..3 {
                    if row <= 0 || performer.clips.contains_key(&row) {
                        break;
                    }
                    load_row(
                        &install,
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
}

/// The rows a creature's command asks [`fetch_clips`] for.
enum Wanted {
    /// An interaction's clips, each alone.
    Interact(Vec<i32>),
    /// The first rows of a PlayAnimation or an ability, each with the chain after it.
    Starts(Vec<i32>),
}

/// What [`fetch_clips`] loads the clips with and on: the graphs, the clips, the figures and the index of their objects.
#[derive(SystemParam)]
pub(in crate::scripting) struct FetchFigures<'w, 's> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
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
