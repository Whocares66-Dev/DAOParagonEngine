//! Restore the movement and animations of actors released from a cutscene.

use crate::conversation::cutscene::{Acting, Released};
use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::conversation::scene_objects::{ReleasePlay, ReleaseShown};
use paragon_core::game::performing::PAUSE_ROW;

/// A creature let go has its walker turned as it was left, and its animation back: a line cut's actor its pause; a
/// creature released (a [`ReleasePlay`](paragon_core::conversation::scene_objects::ReleasePlay) told, each release made
/// inside the call that let it go: a script cut's end, a conversation's participants) gets its current row applied
/// again at once (`AnimBase::ReapplyCurrentAnimation` 0x00A5FDA0:
/// `SetCurrentAnimation(0, 1.0, 2.5, …)` then the row at -1.0, the weight set at once; looping, its last argument 1),
/// then the row `ReplayEffectAnimation` (0x006964D0) asks, at once (-1.0).
///
/// The system runs at the three places of the frame that make releases (the plugin's registrations), and each release
/// is played once, at the first of them after it is made: the releases told are drained from their buffer, since a
/// `MessageReader` at each place would have a cursor of its own and play each release at every place.
pub(crate) fn settle(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut told: ResMut<Messages<ReleasePlay>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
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
                &AnimationGraphHandle,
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
    shown.clear();
    if !told.is_empty() {
        shown.extend(
            told.drain()
                .map(|release| (release.creature, (release.shown, release.current))),
        );
    }
    for (entity, at, player, transitions, performer, walker, object, cut_let_go, figure) in &mut released {
        let release = object
            .and_then(|draws| ids.get(draws.0).ok())
            .and_then(|id| shown.get(&id.0))
            .copied();
        if !cut_let_go && release.is_none() {
            continue;
        }
        if let Some(mut walker) = walker {
            let orientation = crate::vector::orientation_of(at.rotation);
            if walker.orientation != orientation || !walker.path.is_empty() || walker.next != 0 || walker.speed != 0.0 {
                walker.orientation = orientation;
                walker.path.clear();
                walker.next = 0;
                walker.speed = 0.0;
            }
        }
        if let (Some(mut player), Some(mut transitions), Some(mut performer), Some(mut recorded)) =
            (player, transitions, performer, bodies.of_mut(entity))
        {
            player.stop_all();
            let rows = release.map_or([Some(PAUSE_ROW), None], |(shown, before)| {
                let row = if shown.pause {
                    PAUSE_ROW
                } else {
                    before.unwrap_or_else(|| recorded.current())
                };
                [Some(row), shown.replay]
            });
            for row in rows.into_iter().flatten() {
                let node = match figure {
                    Some((graph, rest, tree)) => crate::scripting::performer::clips::load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        row,
                    )
                    .map(|c| c.0),
                    None => performer.clips.get(&row).map(|c| c.0),
                }
                .or((row == PAUSE_ROW).then_some(performer.pause));
                if let Some(node) = node {
                    transitions
                        .play(&mut recorded, &mut player, row, node, std::time::Duration::ZERO)
                        .repeat();
                }
            }
        }
        if cut_let_go {
            commands.entity(entity).try_remove::<Released>();
        }
    }
}
