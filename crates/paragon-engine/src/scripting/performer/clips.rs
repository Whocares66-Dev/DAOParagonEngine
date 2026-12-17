//! The clips and rows fetched from the install: the animation table's rows, the trees' files.

use crate::scripting::Draws;
use crate::scripting::abilities::cast_events;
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

/// The interact command's initiator flag (Commands::InteractStart).
const INTERACT_INITIATOR: usize = 2;
const INTERACT_POSE_PHASE: u8 = 1;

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
    let creature_partner = |command: &paragon_core::game::commands::CommandData| {
        command.objects.first().copied().filter(|&partner| {
            table
                .entity(partner)
                .and_then(|entity| objects.get(entity).ok())
                .is_some_and(|object| object.kind == ObjectType::Creature)
        })
    };
    // The actor's step also readies the other side's clips, even if the partner has no command of its own.
    if let Some(command) = table.entity(pass.id).and_then(command_of)
        && command.kind == INTERACT
        && let Some(partner) = creature_partner(command).filter(|&partner| partner != pass.id)
        && let Some(entity) = figures.objects.entity(partner)
    {
        let table = paragon_core::tables::synccreatureanimations::ID;
        figures.load(
            install,
            entity,
            interaction_rows(&data, table, !command.flag(INTERACT_INITIATOR), command.int(0)),
            None,
        );
    }

    let Some(entity) = pass.entity else { return };
    let Ok(draws) = draws.get(entity) else { return };
    if orders.get(draws.0).is_ok_and(|o| o.sub_actions.plays_animation()) {
        return;
    }
    let Some(command) = command_of(draws.0) else { return };
    match command.kind {
        INTERACT => {
            let creature = creature_partner(command).is_some();
            let table = if creature {
                paragon_core::tables::synccreatureanimations::ID
            } else {
                paragon_core::tables::syncplaceableanimations::ID
            };
            let first = command.flag(INTERACT_INITIATOR) || !creature;
            figures.load(
                install,
                entity,
                interaction_rows(&data, table, first, command.int(0)),
                None,
            );
        }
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

/// The enter, three poses, and exit for one side, omitting missing rows and consecutive duplicates.
fn interaction_rows(data: &InstallData, table: i32, first: bool, id: i32) -> impl Iterator<Item = i32> {
    let mut last = 0;
    [
        (interact::ENTER, 0),
        (INTERACT_POSE_PHASE, 1),
        (INTERACT_POSE_PHASE, 2),
        (INTERACT_POSE_PHASE, 3),
        (interact::EXIT, 0),
    ]
    .into_iter()
    .map(move |(phase, pose)| interact::clip_of(data, table, first, phase, id, pose))
    .filter(move |&row| row > 0 && row != std::mem::replace(&mut last, row))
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

/// A clip's events in file order, if its event track exists and parses.
pub(crate) fn clip_events(install: &paragon_assets::Index, file: &str) -> Option<Vec<paragon_assets::ClipEvent>> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let bytes = install.read(&format!("{stem}.evt")).ok()?;
    paragon_assets::clip_events(&bytes).ok()
}

/// The file a row's clip is read from, and whether it is the effect creator's override tree's: the creator's tree is
/// searched first (the tree is loaded with `ApplyAnimationTree` kind 1, which moves it to position 0 of the creature's
/// tree list: `AnimBase::MoveTreeToPosition` 0x00A60810 called at 0x006B5CB4; the humanoid's own trees have no clip for
/// the monster's grab rows, which the override tree holds), then the creature's own trees in the list's order
/// (`HasAnimation` 0x00694E70 and `AnimBase::GetNodeById` 0x00A5E390 take the first tree from index 0 that has the row,
/// as `own_cast_clip`'s). `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780) of the clip `file`: the first event
/// of this id in whole milliseconds, none where the clip has none or no events file
/// (`paragon_core::animation::event_time_ms`).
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
    tree: crate::world::level::ClipTree,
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

/// The file a row's clip is read from in a list of trees: the first tree of the list that has the row (the animation
/// set's search, 0x00A5E390 over each tree from index 0), else core's lookup, which takes the row's `Replacement` where
/// the creature's trees lack the row (`CCObject::Play` 0x0069B3D0).
pub(crate) fn tree_file(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    tree_clip(install, trees, row).or_else(|| install.anim_clip(tree.appearance, tree.gender, row))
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
            performer
                .cast_events
                .entry(row)
                .or_insert_with(|| cast_events(install, &file));
        }
    }
    Some((node, clip.length))
}

#[test]
fn event_tracks_preserve_suffix_order_and_double_precision_until_truncation() {
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-event-track"), None, None).unwrap();
    install.add_virtual_file("test", "bad.evt", vec![0]);
    assert!(clip_events(&install, "bad.ani").is_none());
    assert!(clip_events(&install, "absent.ani").is_none());
    let times = [0.999_999_999, 0.1];
    install.add_virtual_file("test", "rise.evt", super::tests_support::event_track(7, &times));
    assert!(clip_events(&install, "rise.ANI").is_none());
    assert_eq!(clip_event_ms(&install, "rise.ani", 7), Some(999));
    assert_eq!(cast_events(&install, "rise.ani"), [Some(1.0), None, None]);
    assert_eq!(clip_events(&install, "rise").unwrap()[1].time, times[1]);
}
