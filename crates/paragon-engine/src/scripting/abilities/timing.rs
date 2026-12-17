//! Resolve cast events and animation lengths from the creature’s clips and trees.

use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::tree_clip;
use crate::scripting::performer::effects::ability_impacts_of;
use paragon_core::game::cast::cast_command_seconds;
use paragon_core::game::cast::use_ability::OwnCast;
use paragon_core::world::World;

/// A cast clip's events (anim2-cast): when the projectile is made (9 Projectile Load), launched (10
/// Projectile Fire) and an area cast lands (7 Ability Cast Impact), seconds into the clip.
pub fn cast_events(install: &paragon_assets::Index, file: &str) -> [Option<f32>; 3] {
    let _phase = paragon_assets::profile::phase("cast_events");
    let events = crate::scripting::performer::clips::clip_events(install, file).unwrap_or_default();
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
    let command = cast_command_seconds_of(install, talks, world, object, row, Some(tree), Some(trees));
    Some(OwnCast {
        command,
        events: cast_events(install, &file),
        impacts: ability_impacts_of(install, &file),
    })
}

/// How long a cast's sub-action 37 lasts (flag 3 set by sub-action 8, 0x007A767F): `L - L * 20 / 100` integer
/// milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), L the cast row's `AnimationStepLength` (0x006957A0, the one
/// builder `stepping::step_length_ms`) over the creature's own nodes in its trees (`FindNodeByAnimationId` 0x00A5E500,
/// `clips::tree_clip`; #304: the weapon set's among them). An object that is no creature of the world has no model,
/// and its step is the 0 `AnimationStepLength` answers with none (the test at 0x006957A6).
pub(super) fn cast_command_seconds_of(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> f32 {
    let Some(tree) = tree.or_else(|| crate::scripting::approach::clip_tree_of(world, object)) else {
        return cast_command_seconds(0);
    };
    let trees = &*trees_or_appearance(install, trees, tree);
    let data = InstallData::new(install, talks);
    // `AnimationStepLength` (0x006957A0) asks `CCObject::IsAnimationLooping` (0x00695390): the body's trees before the
    // table.
    let looping = |r: i32| paragon_core::game::effects::animation::object_animation_loops(world, &data, object, r);
    let step = crate::scripting::performer::stepping::step_length_ms(
        install,
        &data,
        &|r| tree_clip(install, trees, r),
        row,
        &looping,
        paragon_core::game::effects::death::killer_rows(world, object),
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

/// Part of `CCObject::AnimationLength` (0x00694E50, core's [`paragon_core::animation::animation_length`]) for a
/// creature's row, in seconds: 0 for an object with no model (no clip tree: the animation object the exe tests at
/// 0x00694E56); else the object's `GetNodeLengthById` of the row (the tail jump at 0x00694E5A) over its own trees
/// (`stepping::node_length_ms`, the length [`cast_command_seconds_of`] sums).
pub(super) fn animation_seconds_of(
    install: &paragon_assets::Index,
    talks: Option<&crate::conversation::dialogue::talks::Talks>,
    world: &World,
    object: u32,
    row: i32,
    tree: Option<crate::world::level::ClipTree>,
    trees: Option<&paragon_core::animation::trees::TreeSet>,
) -> f32 {
    let ms = match tree.or_else(|| crate::scripting::approach::clip_tree_of(world, object)) {
        None => paragon_core::animation::animation_length(false, row, None, false),
        Some(tree) => {
            let trees = &*trees_or_appearance(install, trees, tree);
            let data = InstallData::new(install, talks);
            crate::scripting::performer::stepping::node_length_ms(
                install,
                &data,
                &|r| tree_clip(install, trees, r),
                row,
            )
        }
    };
    paragon_core::ai::movement::ms_seconds(ms)
}
