//! The rows the host asks played ([`play_rows`], through core's play) and what core's plays tell the bodies to show
//! ([`show_played`]).

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{RowAssets, RowLookup};
use crate::scripting::rules;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::play::{Played, RowPlay};
use std::time::Duration;

/// The rows the host asks played ([`RowPlay`]), each, in the order asked, `CCCreature::Play` (0x006AA7E0) with its
/// fourth argument set: core's [`played`](paragon_core::animation::play::played), whose shown row the bodies show
/// ([`show_played`]).
pub(in crate::scripting) fn play_rows(mut commands: Commands, mut asked: MessageReader<RowPlay>) {
    for &RowPlay { object, row, blend } in asked.read() {
        commands.queue(move |world: &mut World| {
            rules::with_tables(world, |game| {
                paragon_core::animation::play::played(game.world, game.tables, object, row, 1.0, blend, true);
            });
        });
    }
}

/// The world pass and a model rebuilt after it show the same stream of plays. A shared cursor keeps
/// a rebuilt figure's clip from restarting at the next world pass. Doors read this stream separately.
#[derive(Resource, Default)]
pub(crate) struct Shown(bevy::ecs::message::MessageCursor<Played>);

/// Part of `CCObject::PlayOnAnimBase` (0x006958F0): what core's plays handed the animation base ([`Played`]), in the
/// order told, shown on the bodies: the row's clip (the pause's own node for row 1) taken up over the blend (a rate
/// per second, 1000 over the fade's milliseconds; one not over 0 the weight jumping at once), started again where core
/// says so ([`ClipSet::show`]), at the play's speed. A looping row repeats. For a one-shot, core's Done handler
/// (0x00696C50) reads the next row at the clip's end and issues another [`Played`].
pub(crate) fn show_played(
    install: Option<Res<crate::world::level::Install>>,
    told: Res<Messages<Played>>,
    mut shown: ResMut<Shown>,
    mut b: ShowBodies,
) {
    let Some(install) = install else { return };
    let install = install.0.as_ref();
    let data = InstallData::new(install, None);
    for played in shown.0.read(&told) {
        let Some(entity) = b.drawings.entity(played.object) else {
            continue;
        };
        let Ok((mut performer, mut player, mut set, mut graph, rest)) = b.creatures.get_mut(entity) else {
            continue;
        };
        let Some(rows) = b.rows.of(entity) else {
            continue;
        };
        // Keep the drawing's clip cache aligned with `PlayingRows::trees` (which `paragon-core` mutates synchronously)
        // before resolving `played.row`.
        if performer.clips.trees().stamp() != rows.trees().stamp() {
            crate::scripting::performer::clips::follow_trees(Some(install), &mut performer, rows.trees());
        }
        let Some(node) = b
            .assets
            .load_row_into(
                install,
                &mut graph,
                rest,
                &mut performer,
                played.row,
                Some(&mut set),
                RowLookup::WithReplacement,
            )
            .map(|(node, _)| node)
            .or_else(|| (played.row == paragon_core::game::performing::PAUSE_ROW).then_some(performer.pause))
        else {
            continue;
        };
        let blend = if played.blend > 0.0 {
            Duration::from_secs_f32(1.0 / played.blend)
        } else {
            Duration::ZERO
        };
        let active = set.show(&mut player, played.row, node, blend, played.restart);
        if body_animation_loops(&data, Some(rows.trees()), played.row) {
            active.repeat();
        }
        active.set_speed(played.speed);
        // `paragon-core`'s `played()` already applied `SetCombatTrees` onto `rows.combat_trees()` for rows 100/101/110/111;
        // also honor any `Played` message written directly in unit tests that bypassed `played()`.
        if let Some(on) = paragon_core::game::performing::combat_trees_asked_by(played.row) {
            performer.stance_wanted = on;
        } else if performer.stance_known && rows.combat_trees() != performer.in_combat() {
            performer.stance_wanted = rows.combat_trees();
        }
        debug!("object {} shows row {}", played.object, played.row);
    }
}

/// What [`show_played`] shows the plays on: the drawings, their clips and their bodies' rows.
#[derive(SystemParam)]
pub(crate) struct ShowBodies<'w, 's> {
    drawings: crate::scripting::objects::ObjectDrawings<'w, 's>,
    assets: RowAssets<'w>,
    creatures: Query<
        'w,
        's,
        (
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
            &'static mut AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
        ),
        With<crate::world::level::ClipTree>,
    >,
    rows: crate::creature::clipset::Rows<'w, 's>,
}
