//! The rows the host asks played ([`play_rows`], through core's play) and what core's plays tell the bodies to show
//! ([`show_played`]).

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::RowAssets;
use crate::scripting::rules;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::body_animation_loops;
use paragon_core::animation::play::Played;
use paragon_core::game::performing::row_transition;
use std::time::Duration;

use paragon_core::animation::play::RowPlay;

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
/// says so ([`ClipSet::show`]), at the play's speed. A looping row repeats; a one-shot is handed to its TransitionTo
/// when it is done (Done, 0x00696C50), and on from a one-shot of its own (an enter clip on to its loop, 800 to 802). A
/// row the body has no clip for shows nothing.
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
        let Ok((mut performer, mut player, mut set, graph, rest, tree)) = b.creatures.get_mut(entity) else {
            continue;
        };
        let node = if played.row == paragon_core::game::performing::PAUSE_ROW {
            Some(performer.pause)
        } else {
            b.assets
                .load_row(install, graph, rest, *tree, &mut performer, played.row)
                .map(|c| c.0)
        };
        let (Some(node), Some(rows)) = (node, b.rows.of(entity)) else {
            continue;
        };
        let blend = if played.blend > 0.0 {
            Duration::from_secs_f32(1.0 / played.blend)
        } else {
            Duration::ZERO
        };
        let trees = rows.trees().clone();
        let shown = set.show(&mut player, played.row, node, blend, played.restart);
        if body_animation_loops(&data, Some(&trees), played.row) {
            shown.repeat();
        } else {
            let pause = performer.pause;
            set.follow(
                played.row,
                pause,
                |r| row_transition(&data, r),
                |r| body_animation_loops(&data, Some(&trees), r),
                |r| {
                    b.assets
                        .load_row(install, graph, rest, *tree, &mut performer, r)
                        .map(|c| c.0)
                },
            );
        }
        if let Some(active) = player.animation_mut(node) {
            active.set_speed(played.speed);
        }
        // Part of `CCCreature::Play` (0x006AA7E0): a creature that has the row asks the combat trees for the enter rows
        // 100 and 110 (on) and the exit rows 101 and 111 (off), `SetCombatTrees` 0x006A7F30, which the stance carries
        // out. The row is the one shown, a replacement's where the creature lacked the asked one.
        if let Some(on) = paragon_core::game::performing::combat_trees_asked_by(played.row) {
            performer.stance_wanted = on;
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
            &'static AnimationGraphHandle,
            &'static crate::world::level::ClipRest,
            &'static crate::world::level::ClipTree,
        ),
    >,
    rows: crate::creature::clipset::Rows<'w, 's>,
}
