//! Resolve cast events and animation lengths from the creature’s clips and trees.

use crate::scripting::install_data::InstallData;
use crate::scripting::performer::effects::ability_impacts_of;
use paragon_core::game::cast::cast_command_seconds;
use paragon_core::game::cast::use_ability::OwnCast;
use paragon_core::game::performing::CASTS;
use paragon_core::tables::TABLE_ANIMATIONS;
use paragon_core::world::World;

/// A cast clip's events (anim2-cast): when the projectile is made (9 Projectile Load), launched (10
/// Projectile Fire) and an area cast lands (7 Ability Cast Impact), seconds into the clip.
pub fn cast_events(install: &paragon_assets::Index, file: &str) -> [Option<f32>; 3] {
    let _phase = paragon_assets::profile::phase("cast_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| paragon_assets::clip_events(&b).ok())
        .unwrap_or_default();
    let first = |id: u32| events.iter().find(|e| e.id == id).map(|e| e.time as f32);
    [first(7), first(9), first(10)]
}
/// The clip of a cast row in a creature's animation set's trees, in the order the list has them; none where core's
/// lookup falls back to the pause (not a cast). The weapon set's tree is in the creature's animation set (0x006C1812 ->
/// 0x006B78D0, DAOLib dev/ANIMATION.md "Drawing"; `HasAnimation` 0x00694E70 asks each of its trees), and the talents'
/// cast rows are there (#304).
fn own_cast_clip(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    trees
        .ask("", |name| install.anim_clip_in_tree(&format!("{name}.anb"), row))
        .or_else(|| {
            let file = install.anim_clip(tree.appearance, tree.gender, row)?;
            (install.anim_clip(tree.appearance, tree.gender, 1).as_deref() != Some(file.as_str())).then_some(file)
        })
}

/// How long the use command of a cast row a creature has no loaded clip for lasts, and the cast clip's events, from
/// the files. The cast is sub-action 37 with flag 3 (0x007A767F), whose duration is `L - L * 20 / 100` in integer
/// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L being `AnimationStepLength` (0x006957A0): the cast clip plus
/// its TransitionTo chain up to the first looping clip (DAOLib dev/ANIMATION.md, "Sub-action 8, the use"; dev/PARTY.md
/// "Activating with an animation queues a Wait" has the other length, the single clip). Each clip is the creature's
/// own (`InstallData::animation_length`, 0x00A5F7A0). None where the tree has no clip of its own for the row (core's
/// lookup then falls back to the pause, which is not a cast).
/// The clip is looked up in the animation set's trees in the list's order (`AnimBase::GetNodeById` 0x00A5E390 walks the
/// tree names from index 0 and takes the first node found; the weapon set's tree is in the list, `own_cast_clip`), then
/// in apr_base's (#304). With the clip's ability
/// impacts (event 7), each raised in its turn (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 7 ->
/// `RaiseAbilityImpact` 0x006AF430): Assault's `sw_tal_aslt` has four, at 0.60, 1.23, 1.80 and 2.43 s, vanilla's
/// four ABILITY_CAST_IMPACTs at those times with nHit 1 to 4 (Eluvian, #304).
pub(super) fn own_cast_timing(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> Option<OwnCast> {
    let tree = tree.or_else(|| crate::scripting::approach::clip_tree_of(world, object))?;
    let trees = &*trees_or_appearance(install, trees, tree);
    let file = own_cast_clip(install, tree, trees, row)?;
    let command = cast_command_seconds_of(install, talks, world, object, row, None, Some(tree), Some(trees));
    let impacts = ability_impacts_of(install, &file)
        .into_iter()
        .map(|(at, _)| at)
        .collect();
    Some(OwnCast {
        command,
        events: cast_events(install, &file),
        impacts,
    })
}

/// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F): `L - L * 20 / 100` integer
/// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L the cast row's `AnimationStepLength` (0x006957A0,
/// [`paragon_core::animation::animation_step_length`]) over the creature's own nodes. `loaded` answers for the rows a
/// creature is given clips for (`CASTS`, its own nodes in its trees and its weapon style's, the pause fallback dropped:
/// level.rs); any other row is looked up in its apr_base trees. An object that is no creature of the world has no
/// model, and its step is the 0 `AnimationStepLength` answers with none (the test at 0x006957A6).
pub(super) fn cast_command_seconds_of(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    loaded: Option<&dyn Fn(i32) -> Option<f32>>,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> f32 {
    use paragon_core::world::game::Data;
    let Some(tree) = tree.or_else(|| crate::scripting::approach::clip_tree_of(world, object)) else {
        return cast_command_seconds(0);
    };
    let (appearance, gender) = (tree.appearance, tree.gender);
    let trees = &*trees_or_appearance(install, trees, tree);
    let in_trees = |r: i32| crate::scripting::performer::clips::tree_clip(install, trees, r);
    let data = InstallData::new(install, talks);
    let own_length = |r: i32| own_node_seconds(install, trees, loaded, r);
    // No node of its own in the creature's trees: the row's AnimName is asked of the model (0x005CB720, 0x00A5EE50;
    // core's `get_node_length_by_id`).
    let node =
        |r: i32| -> i32 { paragon_core::animation::get_node_length_by_id(r, own_length(r), has_anim_name(&data, r)) };
    // `AnimationStepLength` (0x006957A0) asks `CCObject::IsAnimationLooping` (0x00695390): the body's trees before the
    // table.
    let looping = |r: i32| paragon_core::game::effects::animation::object_animation_loops(world, &data, object, r);
    let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
    // The row's clip, where its events are read (the weapon set's node first, then apr_base's trees').
    let file = |r: i32| in_trees(r).or_else(|| install.anim_clip(appearance, gender, r));
    let step = paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &node,
            has_node: &|r| own_length(r).is_some(),
            loops: &looping,
            transition_to: &next,
            event_ms: &|r, id| {
                file(r).and_then(|f| crate::scripting::performer::clips::clip_event_ms(install, &f, id as u32))
            },
            killer: paragon_core::game::effects::death::killer_rows(world, object),
        },
        row,
    );
    cast_command_seconds(step)
}

/// The creature's trees: those given, else its appearance's set read from the install.
fn trees_or_appearance<'t>(
    install: &paragon_assets::Index,
    trees: Option<&'t paragon_core::animation::trees::TreeSet>,
    tree: crate::world::level::ClipTree,
) -> std::borrow::Cow<'t, paragon_core::animation::trees::TreeSet> {
    trees.map_or_else(
        || {
            std::borrow::Cow::Owned(crate::creature::trees::appearance_set(
                install,
                tree.appearance,
                tree.gender,
            ))
        },
        std::borrow::Cow::Borrowed,
    )
}

/// The length in seconds of the node a creature's own trees have for `row` (`AnimBase::GetNodeById` 0x00A5E390), none
/// where they have none or for row 0: `loaded`'s clip for a cast row it was given one for, else the first tree of the
/// set that has the node (#304: the weapon set's among them), read from the install.
fn own_node_seconds(
    install: &paragon_assets::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    loaded: Option<&dyn Fn(i32) -> Option<f32>>,
    row: i32,
) -> Option<f32> {
    if row == 0 {
        return None;
    }
    match loaded.filter(|_| CASTS.contains(&row)) {
        Some(loaded) => loaded(row),
        None => trees
            .ask("", |name| install.anim_clip_in_tree(&format!("{name}.anb"), row))
            .map(|file| {
                paragon_data::animation_clips::read_clip(install, &file)
                    .ok()
                    .map_or(0.0, |clip| clip.length)
            }),
    }
}

/// Whether the animation table's `row` names a clip (`GdaTables::GetAnimName` 0x005CB720's found flag, as 0x00A5F7FB
/// tests it): core's [`paragon_core::animation::rows::get_anim_name`] files a name under the row.
fn has_anim_name(data: &InstallData<'_>, row: i32) -> bool {
    paragon_core::animation::rows::get_anim_name(data, row).is_some()
}

/// `CCCreature::AnimationLength` (0x00694E50) of a creature's row, in seconds (core's
/// [`paragon_core::animation::animation_length`]): 0 for an object with no model (no clip tree: the animation object
/// the exe tests at 0x00694E56); else the row's node over the creature's own trees, as [`cast_command_seconds_of`]
/// reads them.
pub(super) fn animation_seconds_of(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    loaded: Option<&dyn Fn(i32) -> Option<f32>>,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> f32 {
    let ms = match tree.or_else(|| crate::scripting::approach::clip_tree_of(world, object)) {
        None => paragon_core::animation::animation_length(false, row, None, false),
        Some(tree) => {
            let trees = &*trees_or_appearance(install, trees, tree);
            let data = InstallData::new(install, talks);
            let own = own_node_seconds(install, trees, loaded, row);
            paragon_core::animation::animation_length(true, row, own, has_anim_name(&data, row))
        }
    };
    paragon_core::ai::movement::ms_seconds(ms)
}
