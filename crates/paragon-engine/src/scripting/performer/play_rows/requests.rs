//! Queued animation requests (`CCObject::UpdateMovement` 0x00697C90).

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{RowAssets, RowLookup};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::state::object_table::ObjectId;

/// The animation requests queued on creatures (`CCObject::Play` of a row whose Type has bit 2) as
/// `CCObject::UpdateMovement` (0x00697C90) runs them: a request not yet started is played beside the body's main clip
/// at its speed by `AnimBase::PlayAnimationById(id, speed, 0, 1, 1, 0, true)` (both new-request branches: its weight
/// rising to 1 at the rate 1, over a second, [`ClipSet::play_beside`]; its root motion begun anew on the row's clip,
/// core's [`begin_root_motion`](paragon_core::animation::play::begin_root_motion)), a held one's end taken off it
/// (slot 0x60), only while the creature is active and its playing animation is not 0
/// (`paragon_core::animation::play::Requests::update_movement`; none with no [`ClipSet`]).
pub(in crate::scripting) fn animation_requests(
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    time: Res<Time>,
    mut b: RequestBodies,
    mut requests: Query<(
        &mut paragon_core::animation::play::Requests,
        Option<&paragon_core::world::state::activity::Activity>,
    )>,
) {
    let Some(install) = install else { return };
    let install = install.0.as_ref();
    let dt = time.delta_secs();
    if requests.is_empty() {
        return;
    }
    let data = InstallData::new(install, None);
    for (entity, draws, mut performer, mut player, mut graph, rest, mut set) in &mut b.creatures {
        let Ok((mut requests, activity)) = requests.get_mut(draws.0) else {
            continue;
        };
        if requests.once.is_empty() && requests.held.is_empty() {
            continue;
        }
        let active = activity.is_some_and(|o| o.active);
        if !active {
            continue;
        }
        let recorded = set.as_ref().and_then(|_| b.rows.of(entity)).map(PlayingRows::current);
        let playing = paragon_core::animation::play::get_playing_animation(recorded);
        if playing == 0 {
            continue;
        }
        let steps = requests.update_movement(active, Some(playing), dt);
        for step in steps {
            match step {
                paragon_core::animation::play::RequestStep::Start { row, speed } => {
                    let Some(set) = set.as_deref_mut() else {
                        continue;
                    };
                    let node = if let Some(&(node, _)) = performer.clips.get(&row) {
                        node
                    } else if let Some((node, _)) = b.assets.load_row_into(
                        install,
                        &mut graph,
                        rest,
                        &mut performer,
                        row,
                        Some(set),
                        RowLookup::Exact,
                    ) {
                        node
                    } else {
                        continue;
                    };
                    // The blend rate 1: one weight a second (`AnimBase::PlayAnimationByName` 0x00A5F860).
                    let blend = std::time::Duration::from_secs(1);
                    if performer.kinds.of(node) != paragon_core::animation::clip_set::Sampling::Additive {
                        set.fade_in_tree_if_silent(node, blend);
                    }
                    let playing = set.play_beside(&mut player, node, blend);
                    playing.set_speed(speed);
                    let trees = b.rows.of(entity).map(PlayingRows::trees);
                    let looping = body_animation_loops(&data, trees, row);
                    if looping {
                        playing.repeat();
                    } else {
                        set.track_overlay(node, row);
                    }
                    let object = draws.0;
                    commands.queue(move |world: &mut World| {
                        let Some(&ObjectId(object)) = world.get::<ObjectId>(object) else {
                            return;
                        };
                        crate::scripting::rules::with_tables(world, |game| {
                            paragon_core::animation::play::begin_root_motion(
                                game.world,
                                game.tables,
                                object,
                                row,
                                speed,
                            );
                        });
                    });
                }
                paragon_core::animation::play::RequestStep::Stop { row } => {
                    if let Some(&(node, _)) = performer.clips.get(&row) {
                        let clip = paragon_core::animation::rows::get_anim_name(&data, row).unwrap_or_default();
                        if let Some(set) = set.as_deref_mut() {
                            set.finish_overlay(&mut player, node);
                        } else {
                            player.stop(node);
                        }
                        commands.entity(entity).queue_silenced(move |mut e: EntityWorldMut| {
                            crate::creature::clipset::stop_animation(&mut e, &clip, node);
                        });
                    }
                }
            }
        }
    }
}

/// What [`animation_requests`] plays the requests on: the graphs, the clips and the bodies.
#[derive(SystemParam)]
pub(in crate::scripting) struct RequestBodies<'w, 's> {
    assets: RowAssets<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            Option<&'static mut ClipSet>,
        ),
        With<crate::world::level::ClipTree>,
    >,
    rows: crate::creature::clipset::Rows<'w, 's>,
}
