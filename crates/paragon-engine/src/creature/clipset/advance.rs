use bevy::animation::{AnimationPlayer, RepeatAnimation};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::clip_end::{EndedClip, clip_done};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::state::object_table::ObjectId;

use super::weights::advance_weights_mut;
use super::{ClipSet, RowsMut};
use crate::creature::anim::ClipKinds;
use crate::scripting::rules;

pub(crate) fn event_row(playing: i32, install: Option<&paragon_assets::Index>) -> i32 {
    // The event's row is its clip's name made an id (`AnimationEvent::GetAnimationId` 0x00694C40), against the row
    // played (+0x13C). A set made without the install (the app's own tests) has no names: the row played stands in.
    install.map_or(playing, |install| {
        let data = crate::scripting::install_data::InstallData::new(install, None);
        paragon_core::animation::rows::get_animation_id(&data, playing, |name| {
            crate::movement::transition::row_named(install, name)
        })
    })
}

/// Deliver Done after the other marks from the same sweep and before movement
/// (DispatchAnimationEvents, 0x0069A600). The active player also covers stopped
/// nodes and a main clip ended early by BlendStart.
pub(crate) fn finish_world_clips(
    mut commands: Commands,
    install: Option<Res<crate::world::level::Install>>,
    rows: Query<(&ObjectId, &PlayingRows)>,
    plain: Local<ClipKinds>,
    mut sets: Query<
        (
            &crate::scripting::Draws,
            &mut ClipSet,
            &AnimationPlayer,
            Option<&crate::scripting::performer::Performer>,
        ),
        (
            Without<crate::creature::pose_gate::DormantAnimation>,
            Without<crate::conversation::cutscene::Acting>,
        ),
    >,
) {
    let install = install.as_deref().map(|i| i.0.as_ref());
    for (draws, mut set, player, performer) in &mut sets {
        let (Some(shown), Some(main)) = (set.pending_done, set.main) else {
            continue;
        };
        if !set.done(player) {
            continue;
        }
        let Ok((&ObjectId(object), rows)) = rows.get(draws.0) else {
            continue;
        };
        set.pending_done = None;
        set.next.clear();
        let kinds = performer.map_or(&*plain, |p| &p.kinds);
        let clip = EndedClip {
            row: event_row(shown, install),
            looping: player
                .animation(main)
                .is_some_and(|a| a.repeat_mode() == RepeatAnimation::Forever),
            sampling: kinds.of(main),
        };
        let playing = rows.current();
        commands.queue(move |world: &mut World| {
            rules::with_tables(world, |game| clip_done(game, object, clip, playing));
        });
    }
}

/// Advance fades before Bevy advances the players. Only a standalone model
/// such as the paperdoll follows a local chain of clips.
pub fn advance(mut frame: super::Advancing) {
    let dt = frame.time.delta_secs();
    for (entity, mut set, mut player, performer, bound) in &mut frame.sets {
        if !bound
            && !set.next.is_empty()
            && set.done(&player)
            && let Some(mut rows) = frame.rows.of_mut(entity)
        {
            set.play_next(&mut rows, &mut player, frame.random.as_deref_mut());
        }
        let kinds = performer.map_or(&*frame.plain, |p| &p.kinds);
        advance_weights_mut(&mut set, &mut player, kinds, dt);
    }
}

/// Fade weights for all models and playback state for standalone figures.
#[derive(SystemParam)]
pub struct Advancing<'w, 's> {
    time: Res<'w, Time>,
    random: Option<ResMut<'w, paragon_core::random::Randoms>>,
    plain: Local<'s, ClipKinds>,
    rows: RowsMut<'w, 's>,
    sets: Query<
        'w,
        's,
        (
            Entity,
            &'static mut ClipSet,
            &'static mut AnimationPlayer,
            Option<&'static crate::scripting::performer::Performer>,
            Has<crate::scripting::Draws>,
        ),
        Without<crate::creature::pose_gate::DormantAnimation>,
    >,
}
