use bevy::animation::{AnimationPlayer, RepeatAnimation};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::clip_end::{EndedClip, clip_done};
use paragon_core::animation::playing::PlayingRows;
use paragon_core::world::state::object_table::ObjectId;
use paragon_core::world::state::object_table::Objects;

use super::weights::advance_weights_mut;
use super::{ClipSet, MOVEMENT_ANIMATION, RowsMut};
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

/// The main clip's end as core's Done hears it ([`clip_done`](paragon_core::animation::clip_end::clip_done)): the clip
/// and the row played, none where nothing is handed on. A movement clip is the movement tree's, whose current animation
/// is 0 ([`MOVEMENT_ANIMATION`]) where the clip's own id is its name's row: never the current one, so its end does
/// nothing.
fn ended_clip(
    set: &ClipSet,
    rows: &PlayingRows,
    player: &AnimationPlayer,
    kinds: &ClipKinds,
    install: Option<&paragon_assets::Index>,
) -> Option<(EndedClip, i32)> {
    let main = set.main?;
    let playing = rows.current();
    if playing == MOVEMENT_ANIMATION {
        return None; // not the current animation, 0x00696CB2
    }
    let looping = player
        .animation(main)
        .is_some_and(|a| a.repeat_mode() == RepeatAnimation::Forever);
    let row = event_row(playing, install);
    let clip = EndedClip {
        row,
        looping,
        sampling: kinds.of(main),
    };
    Some((clip, playing))
}

/// Fades advanced and the Done rule applied, before the players advance their clips. The kinds of a creature's clips
/// are its performer's (the graph it plays); a player with none plays every clip as the normal tree's. A set whose body
/// has no rows yet (put on its drawing in this frame's commands, not yet applied) waits a frame.
///
/// The hand-on of an object's body is core's Done (its next row played, or its deactivation, in the order the sets
/// raised Done and before Bevy advances the players): what was asked of [`ClipSet::then`] is let go. A body that draws
/// no object hands on through it ([`ClipSet::play_next`]).
pub fn advance(
    mut commands: Commands,
    mut frame: super::Advancing,
    rules: Option<Res<Objects>>,
    install: Option<Res<crate::world::level::Install>>,
) {
    let dt = frame.time.delta_secs();
    let install = install.as_deref().map(|i| i.0.as_ref());
    for (entity, mut set, mut player, performer, naming) in &mut frame.sets {
        let Some(rows) = frame.rows.of(entity) else {
            continue;
        };
        let kinds = performer.map_or(&*frame.plain, |p| &p.kinds);
        if rules.is_some()
            && !set.done_raised
            && set.done(&player)
            && let Some(object) = crate::scripting::objects::named_in(&frame.ids, naming)
        {
            set.done_raised = true;
            set.next.clear();
            let ended = ended_clip(&set, rows, &player, kinds, install);
            commands.queue(move |world: &mut World| -> Result {
                if let Some((clip, playing)) = ended {
                    rules::with_tables(world, |game| clip_done(game, object, clip, playing));
                }
                world.run_system_cached_with(finish_done, (entity, dt))?;
                Ok(())
            });
            continue;
        }
        advance_set(
            entity,
            &mut set,
            &mut frame.rows,
            &mut player,
            kinds,
            dt,
            frame.random.as_deref_mut(),
        );
    }
}

fn finish_done(In((entity, dt)): In<(Entity, f32)>, mut frame: super::Advancing) {
    if let Ok((_, mut set, mut player, performer, _)) = frame.sets.get_mut(entity)
        && frame.rows.of(entity).is_some()
    {
        advance_set(
            entity,
            &mut set,
            &mut frame.rows,
            &mut player,
            performer.map_or(&*frame.plain, |p| &p.kinds),
            dt,
            frame.random.as_deref_mut(),
        );
    }
}

/// The clip sets' frame: the sets, their players, their creatures' performers and the objects they draw (with each
/// object's id), their bodies' rows, and the frame's time.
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
            crate::scripting::objects::Naming,
        ),
        Without<crate::creature::pose_gate::DormantAnimation>,
    >,
    ids: Query<'w, 's, &'static ObjectId>,
}

/// A set's frame after its Done: the Done rule (0x00696C50: the main clip finished, its next played at 3.0), the fades
/// advanced, and the overrides cleared, as they are asked for every frame.
fn advance_set(
    entity: Entity,
    set: &mut Mut<'_, ClipSet>,
    rows: &mut RowsMut<'_, '_>,
    player: &mut Mut<'_, AnimationPlayer>,
    kinds: &ClipKinds,
    dt: f32,
    random: Option<&mut paragon_core::random::Randoms>,
) {
    if !set.next.is_empty()
        && set.done(player)
        && let Some(mut body_rows) = rows.of_mut(entity)
    {
        set.play_next(&mut body_rows, player, random);
    }
    advance_weights_mut(set, player, kinds, dt);
    if !set.overrides.is_empty() {
        set.overrides.clear();
    }
}
