//! Queued animation requests (`CCObject::UpdateMovement` 0x00697C90).

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::load_row;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::playing::PlayingRows;

/// The animation requests queued on creatures (`CCObject::Play` of a row whose Type has bit 2) as
/// `CCObject::UpdateMovement` (0x00697C90) runs them: a request not yet started is played on the creature's base at its
/// speed and weight 1.0 (the base's slot 0x58), a held one's end taken off it (slot 0x60), only while the creature is
/// active and its playing animation is not 0 (`paragon_core::animation::play::Requests::update_movement`; none with no
/// [`ClipSet`]).
///
/// The playing rows are read from the bodies, then the requests and their clips are updated directly.
pub(in crate::scripting) fn animation_requests(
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
    for (entity, draws, mut performer, mut player, graph, rest, tree, set) in &mut b.creatures {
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
        let recorded = set.and_then(|_| b.rows.of(entity)).map(PlayingRows::current);
        let playing = paragon_core::animation::play::get_playing_animation(recorded);
        if playing == 0 {
            continue;
        }
        let steps = requests.update_movement(active, Some(playing), dt);
        for step in steps {
            match step {
                paragon_core::animation::play::RequestStep::Start { row, speed } => {
                    let Some((node, _)) = load_row(
                        install,
                        &mut b.graphs,
                        &mut b.clip_assets,
                        graph,
                        rest,
                        *tree,
                        &mut performer,
                        row,
                    ) else {
                        continue;
                    };
                    let playing = player.play(node);
                    playing.set_speed(speed).set_weight(1.0);
                    let trees = b.rows.of(entity).map(PlayingRows::trees);
                    if body_animation_loops(&data, trees, row) {
                        playing.repeat();
                    }
                }
                paragon_core::animation::play::RequestStep::Stop { row } => {
                    if let Some(&(node, _)) = performer.clips.get(&row) {
                        player.stop(node);
                    }
                }
            }
        }
    }
}

/// What [`animation_requests`] plays the requests on: the graphs, the clips and the bodies.
#[derive(SystemParam)]
pub(in crate::scripting) struct RequestBodies<'w, 's> {
    graphs: ResMut<'w, Assets<AnimationGraph>>,
    clip_assets: crate::audio::creature_sound::NamedClips<'w>,
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
            Option<&'static ClipSet>,
        ),
    >,
    rows: crate::creature::clipset::Rows<'w, 's>,
}
