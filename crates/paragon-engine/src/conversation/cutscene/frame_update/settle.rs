//! Restore the movement and animations of actors released from a cutscene.

use crate::conversation::cutscene::{Acting, Released};
use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::performer::clips::RowAssets;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::scene_objects::{ReleasePlay, ReleaseShown};
use paragon_core::game::performing::PAUSE_ROW;

/// A creature let go has its walker turned as it was left, and its animation back: a line cut's actor its pause; a
/// creature released (a [`ReleasePlay`](paragon_core::conversation::scene_objects::ReleasePlay) told, each release made
/// inside the call that let it go: a script cut's end, a conversation's participants) gets its current row applied
/// again at once (`AnimBase::ReapplyCurrentAnimation` 0x00A5FDA0:
/// `SetCurrentAnimation(0, 1.0, 2.5, …)` then the row at -1.0, the weight set at once, root motion enabled),
/// then the row `ReplayEffectAnimation` (0x006964D0) asks, at once (-1.0).
///
/// The system runs at the three places of the frame that make releases (the plugin's registrations), and each release
/// is played once, at the first of them after it is made: the releases told are drained from their buffer, since a
/// `MessageReader` at each place would have a cursor of its own and play each release at every place.
pub(crate) fn settle(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut told: ResMut<Messages<ReleasePlay>>,
    mut assets: RowAssets,
    mut released: Query<
        (
            Entity,
            &Transform,
            Option<&mut AnimationPlayer>,
            Option<&mut ClipSet>,
            Option<&mut crate::scripting::performer::Performer>,
            Option<&mut crate::world::level::Walker>,
            Option<&Draws>,
            Has<Released>,
            Option<(
                &mut AnimationGraphHandle,
                &crate::world::level::ClipRest,
                &crate::world::level::ClipTree,
            )>,
        ),
        (Without<Acting>, Or<(With<Draws>, With<Released>)>),
    >,
    ids: Query<&paragon_core::world::state::object_table::ObjectId>,
    mut bodies: crate::creature::clipset::RowsMut,
    released_drawings: Query<(), (With<Transform>, With<Released>, Without<Acting>)>,
    mut shown: Local<HashMap<u32, (ReleaseShown, Option<i32>)>>,
) {
    // Taken three times a frame, nearly always none.
    if told.is_empty() && released_drawings.is_empty() {
        return;
    }
    let data = crate::scripting::install_data::InstallData::new(&install.0, None);
    shown.clear();
    if !told.is_empty() {
        shown.extend(
            told.drain()
                .map(|release| (release.creature, (release.shown, release.current))),
        );
    }
    for (entity, at, player, transitions, performer, walker, object, cut_let_go, mut figure) in &mut released {
        let release = object
            .and_then(|draws| ids.get(draws.0).ok())
            .and_then(|id| shown.get(&id.0))
            .copied();
        if !cut_let_go && release.is_none() {
            continue;
        }
        if let Some(mut walker) = walker {
            let orientation = crate::vector::orientation_of(at.rotation);
            if walker.orientation != orientation {
                walker.orientation = orientation;
            }
        }
        if let (Some(mut player), Some(mut transitions), Some(mut performer), Some(mut recorded)) =
            (player, transitions, performer, bodies.of_mut(entity))
        {
            // Keep the drawing's clip cache aligned with `PlayingRows::trees` (which `BindLookAt`'s
            // `UpdateWeaponTrees(false)` / `SetCombatTrees(false)` mutates synchronously in `paragon-core`)
            // before resolving the release/pause clip.
            if performer.clips.trees().stamp() != recorded.trees().stamp() {
                crate::scripting::performer::clips::follow_trees(Some(&install.0), &mut performer, recorded.trees());
            }
            player.stop_all();
            let rows = if let Some((shown, before)) = release {
                paragon_core::conversation::cutscene::follower_ani_hack::release_rows(shown, before, recorded.current())
            } else {
                // A line cut with no participant release still puts the actor back in pause.
                recorded.reapply(PAUSE_ROW, Some(&data));
                vec![PAUSE_ROW]
            };
            for row in rows {
                let node = match &mut figure {
                    Some((graph, rest, tree)) => assets
                        .load_row(&install.0, graph, rest, **tree, &mut performer, row)
                        .map(|c| c.0),
                    None => performer.clips.get(&row).map(|c| c.0),
                }
                .or((row == PAUSE_ROW).then_some(performer.pause));
                // A release's rows are core's record already (the pause made current, the replay played,
                // `release_look_at`): the clips are shown. A cut's actor let go plays its pause.
                if let Some(node) = node {
                    let active = transitions.show(&mut player, row, node, std::time::Duration::ZERO, true);
                    if paragon_core::animation::body_animation_loops(&data, Some(recorded.trees()), row) {
                        active.repeat();
                    }
                }
            }
        }
        if cut_let_go {
            commands.entity(entity).try_remove::<Released>();
        }
    }
}
