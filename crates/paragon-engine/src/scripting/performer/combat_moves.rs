//! The performer's combat moves: overlays and additive animations.

use crate::creature::clipset::ClipSet;
use crate::scripting::Draws;
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::Performer;
use crate::scripting::performer::clips::{OptionalRowAssets, RowLookup, load_row_system};
use crate::scripting::performer::stops::hard_stop;
use crate::scripting::performer::weapons::set_weapon_state;
use bevy::prelude::*;
use paragon_core::animation::play::AdditivePlay;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::state::timer::WorldClock;

/// Part of `CCObject::PlayOverlayAnimation` (0x00696B50): the draw or sheathe row's clip put on the body's upper layer
/// at a 3.0 blend, not forced, as the rule allows (`paragon_core::game::performing::play_overlay_animation`): played
/// only where the weapons are not as asked, the creature has the clip, an override or additive one, and the clip has
/// no weight (`GetWeightById` at 0x00696B99, whoever played it). Whether the clip was played.
pub(in crate::scripting) fn play_overlay_for_weapons(
    performer: &Performer,
    player: &mut AnimationPlayer,
    set: &mut ClipSet,
    was: bool,
    drawn: bool,
) -> bool {
    let row = paragon_core::game::performing::overlay_row(drawn);
    was != drawn
        && play_overlay(
            performer,
            player,
            set,
            row,
            false,
            paragon_core::game::performing::WEAPON_BLEND,
        )
}

/// A node can be fading out while the other hand or a hit reaction starts.
fn play_overlay(
    performer: &Performer,
    player: &mut AnimationPlayer,
    set: &mut ClipSet,
    row: i32,
    force: bool,
    blend: f32,
) -> bool {
    let Some(&(node, _)) = performer.clips.get(&row) else {
        return false;
    };
    let weighted = player.animation(node).is_some_and(|a| a.weight() != 0.0);
    if !paragon_core::game::performing::play_overlay_animation(performer.kinds.of(node), force, weighted) {
        return false;
    }
    if performer.kinds.of(node) != paragon_core::animation::clip_set::Sampling::Additive {
        set.fade_in_tree_if_silent(node, std::time::Duration::from_secs_f32(1.0 / blend));
    }
    set.play_overlay(player, node, row, blend);
    true
}

/// [`set_weapon_state`] of the object `object` drawn by `stance`, from a system holding the world (the drive's first run,
/// the command step's walks).
pub(crate) fn drive_weapon_state(world: &mut World, stance: Entity, object: u32, mode: i32) {
    if let Some(wanted) = paragon_core::game::performing::weapon_state_wanted(mode) {
        let row = paragon_core::game::performing::overlay_row(wanted);
        let _ = world.run_system_cached_with(load_row_system, (stance, row, RowLookup::Exact));
    }
    let Some(holder) = world.get_resource::<Objects>().and_then(|table| table.entity(object)) else {
        return;
    };
    let Ok([holder, mut drawing]) = world.get_entity_mut([holder, stance]) else {
        return;
    };
    if let (Some(creature), Ok((mut performer, mut player, mut set))) = (
        holder.get::<CreatureData>(),
        drawing.get_components_mut::<(&mut Performer, &mut AnimationPlayer, &mut ClipSet)>(),
    ) {
        set_weapon_state(creature, &mut performer, &mut player, &mut set, mode);
    }
}

/// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`,
/// lib-agent-2 anim2-hits: the hit reaction, row 103, an override clip that keys only the body and
/// face bones it moves): played once on a node of its own (the transitions leave it be), weighed in
/// and out over the base clips. The asks are the rules' [`AdditivePlay`]s, read in the frame they are told, in their
/// order.
pub(in crate::scripting) fn additive_animations(
    clock: Option<Res<WorldClock>>,
    install: Option<Res<crate::world::level::Install>>,
    mut told: Option<MessageReader<AdditivePlay>>,
    drawings: crate::scripting::ObjectDrawings,
    rows: crate::creature::clipset::Rows,
    mut assets: OptionalRowAssets,
    mut creatures: Query<(
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        Option<&mut AnimationGraphHandle>,
        Option<&crate::world::level::ClipRest>,
        Has<crate::world::level::ClipTree>,
    )>,
) {
    let (Some(clock), Some(told)) = (clock, told.as_mut()) else {
        return;
    };
    if told.is_empty() {
        return;
    }
    let Some(install) = install.as_ref().map(|i| i.0.as_ref()) else {
        told.clear();
        return;
    };
    let data = InstallData::new(install, None);
    for &AdditivePlay {
        creature: object,
        row,
        force,
        ..
    } in told.read()
    {
        let Some(entity) = drawings.live(object) else { continue };
        let Some(playing) = rows.of(entity) else { continue };
        // PLAYOVERLAYANIMATION (0x00659300) declines while the playing animation's State is 1.
        if !paragon_core::game::performing::script_command_play_overlay_animation(&data, playing.current()) {
            continue;
        }
        let Ok((mut performer, mut player, mut set, mut graph, rest, has_tree)) = creatures.get_mut(entity) else {
            continue;
        };
        if !performer.clips.contains_key(&row)
            && let (Some(graph), Some(rest), true) = (graph.as_mut(), rest, has_tree)
        {
            assets.load_row_into(
                install,
                graph,
                rest,
                &mut performer,
                row,
                Some(&mut set),
                RowLookup::Exact,
            );
        }
        if play_overlay(
            &performer,
            &mut player,
            &mut set,
            row,
            force,
            paragon_core::game::performing::OVERLAY_BLEND,
        ) {
            info!("{:.2} s: object {object} plays additive row {row}", clock.now);
        }
    }
}

type PlayingBody = (
    Without<crate::conversation::cutscene::Acting>,
    Without<crate::creature::pose_gate::DormantAnimation>,
);

/// Done (0x00696C50) is dispatched with the previous frame's marks, before a new command
/// can draw again. Finishing a sheathe after the draw would turn its combat trees back off.
pub(crate) fn finish_overlays(
    combat: Query<&CreatureData>,
    mut creatures: Query<(&Draws, &mut Performer, &mut AnimationPlayer, &mut ClipSet), PlayingBody>,
) {
    for (draws, mut performer, mut player, mut set) in &mut creatures {
        for i in (0..set.overlays().len()).rev() {
            let (node, row) = set.overlays()[i];
            let finished = player
                .animation(node)
                .map(bevy::animation::ActiveAnimation::is_finished);
            if set.main() != Some(node) && finished == Some(false) {
                continue;
            }
            set.finish_overlay(&mut player, node);
            if finished != Some(true) {
                continue;
            }
            // CCCreature::FadeOutFinishedAnimation (0x006AA8F0) checks only the completed unequip.
            if row == paragon_core::game::performing::UNEQUIP_ROW
                && let Ok(c) = combat.get(draws.0)
                && paragon_core::game::performing::finished_animation_ends_stance(
                    row,
                    c.combat.state(),
                    c.combat.weapons_drawn(),
                )
            {
                performer.stance_wanted = false;
            }
        }
    }
}

/// What `Conversation::BindLookAt` (0x007F2460) does to a creature a cut binds besides the look-at: `HardStop` (the
/// movement controller to idle, its tree weights zeroed and leaf clips stopped: 0x00A6BE10) and `SetCombatTrees(0)`
/// (0x006A7F30, the combat trees off), and `StopAllSounds` (0x0069E590: `SoundEmitter::StopAllInstances` on the
/// emitters at +0x870, the call at 0x0069E599, and +0x8D0, the tail jump at 0x0069E5A5:
/// [`crate::audio::creature_sound::StopAllSounds`]). The equip events 5 and 6 are the cut's weapons
/// (`ActionDrawWeapon`). Not done: the physics controller's destruction. Part of the bind: each creature core's bind
/// told ([`paragon_core::conversation::participants::BoundForScene`]), a line cut's participant on its first bind only.
/// Run right after the cutscenes' binds (`load`, `follow_dialogue` in conversation/cutscene.rs), so a creature bound in
/// a frame is stopped in that frame, before the cut's first update, as the exe's bind stops it inside the call.
pub(crate) fn bound_to_cut(
    mut commands: Commands,
    mut stops: MessageWriter<crate::audio::creature_sound::StopAllSounds>,
    mut told: MessageReader<paragon_core::conversation::participants::BoundForScene>,
    drawings: crate::scripting::ObjectDrawings,
    mut bound: Query<(&mut Performer, &mut crate::world::level::Walker)>,
) {
    for told in told.read() {
        let Some(entity) = drawings.entity(told.creature) else {
            continue;
        };
        let Ok((mut performer, mut walker)) = bound.get_mut(entity) else {
            continue;
        };
        // `StopAllSounds` (0x0069E590): the emitter at +0x870 (the call at 0x0069E599), the one at +0x8D0 (the tail
        // jump, 0x0069E5A5).
        stops.write(crate::audio::creature_sound::StopAllSounds(entity));
        performer.stance_wanted = false;
        commands.queue(move |world: &mut World| {
            let _ = world.run_system_cached_with(crate::scripting::commands::apply_stance_system, entity);
        });
        hard_stop(&mut commands, entity, &mut walker);
    }
}

#[cfg(test)]
mod figure_tests {
    use crate::scripting::performer::tests_support::set;

    use crate::scripting::performer::tests_support::{creature, hands};

    use super::*;

    /// 0x00696B50 checks GetWeightById, even if the weight came from a different overlay caller.
    #[test]
    fn clip_sites_weapon_overlay_declines_a_weighted_node() {
        let node = AnimationNodeIndex::new(2);
        let mut performer = Performer::new(AnimationNodeIndex::new(1), default());
        performer.clips.insert(108, (node, 1.0));
        performer
            .kinds
            .insert(node, paragon_core::animation::clip_set::Sampling::Override);
        let mut player = AnimationPlayer::default();
        player.play(node).set_weight(0.5);
        assert!(!play_overlay_for_weapons(
            &performer,
            &mut player,
            &mut ClipSet::new(),
            false,
            true
        ));
    }

    /// `CCCreature::FadeOutFinishedAnimation` 0x006AA8F0 ends with `CCObject::FadeOutFinishedAnimation` (0x00694E90,
    /// called at 0x006AA92A) for every row: the equip overlay that has run out is stopped and its layer let go, whether
    /// or not its end took the combat trees off (the draw's 108, the sheathe's 109 in combat and out).
    #[test]
    fn fade_out_finished_animation_stops_every_finished_overlay() {
        use paragon_core::game::performing::UNEQUIP_ROW;
        for (row, combat, trees_off) in [(108, 0, false), (UNEQUIP_ROW, 1, false), (UNEQUIP_ROW, 0, true)] {
            let mut app = App::new();
            crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
            app.add_systems(Update, finish_overlays);
            let (entity, id) = creature(&mut app);
            set(&mut app, id, "combat_state", combat);
            hands(&mut app, id, false);
            let node = AnimationNodeIndex::new(2);
            {
                let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
                performer.clips.insert(row, (node, 1.0));
                performer.stance_wanted = true;
            }
            let mut drawing = app.world_mut().entity_mut(entity);
            let (mut player, mut set) = drawing
                .get_components_mut::<(&mut AnimationPlayer, &mut ClipSet)>()
                .unwrap();
            set.play_overlay(&mut player, node, row, paragon_core::game::performing::WEAPON_BLEND);
            player
                .animation_mut(node)
                .unwrap()
                .set_repeat(bevy::animation::RepeatAnimation::Count(0));
            app.update();
            let performer = app.world().get::<Performer>(entity).unwrap();
            assert!(
                app.world().get::<ClipSet>(entity).unwrap().overlays().is_empty(),
                "row {row}, combat {combat}: the layer is let go"
            );
            assert!(
                app.world()
                    .get::<AnimationPlayer>(entity)
                    .unwrap()
                    .animation(node)
                    .is_none(),
                "row {row}, combat {combat}: the clip is stopped"
            );
            assert_eq!(performer.stance_wanted, !trees_off, "row {row}, combat {combat}");
            // The stop is `AnimBase::StopAnimation` 0x00A606B0, which lets the clip's kept sounds go (0x00A6072A).
            assert_eq!(
                app.world_mut().get_mut::<ClipSet>(entity).unwrap().take_released(),
                [node],
                "row {row}, combat {combat}: the clip's sounds are let go"
            );
        }
    }

    /// `BindParticipant` (0x007F1E90) binds a participant for a scene (`BindLookAt` 0x007F2460) on its first bind
    /// only: the creature core's bind tells is stopped with its sounds; one a following line's cut takes again, its
    /// drawing acting anew with nothing told, is not.
    #[test]
    fn only_a_bind_core_tells_stops_the_creatures_sounds() {
        use crate::audio::creature_sound::StopAllSounds;
        use crate::conversation::cutscene::Acting;
        use paragon_core::conversation::participants::BoundForScene;
        let mut app = App::new();
        paragon_core::world::World::install(app.world_mut());
        app.add_message::<StopAllSounds>()
            .add_systems(Update, super::bound_to_cut);
        let (entity, id) = crate::scripting::performer::tests_support::creature(&mut app);
        app.world_mut().write_message(BoundForScene { creature: id });
        app.world_mut().entity_mut(entity).insert(Acting);
        app.update();
        let stops = |app: &mut App| {
            app.world_mut()
                .resource_mut::<Messages<StopAllSounds>>()
                .drain()
                .count()
        };
        assert_eq!(stops(&mut app), 1, "the bind told");
        app.world_mut().entity_mut(entity).remove::<Acting>().insert(Acting);
        app.update();
        assert_eq!(stops(&mut app), 0, "acting again is no bind");
    }

    /// Done of 109 is handed out in the client pass (0x006AA8F0), before a new walk can
    /// request 108 in the world pass (0x007A4F90). The new draw has yet to move either hand.
    #[test]
    fn a_draw_order_on_the_frame_sheathing_finishes_keeps_combat_trees_on() {
        use crate::creature::clip_events::{ClipEventCrossed, ClipEventsPlugin};
        use crate::frame::WorldPassSet;
        use crate::scripting::world_pass::ClientPass;
        use paragon_core::world::objects::scene::{set_visibility_immediate, set_visible};

        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), default());
        let (entity, id) = creature(&mut app);
        crate::scripting::rules::with_tables(app.world_mut(), |game| {
            set_visibility_immediate(game.world, id, true);
            set_visible(game, id, true, 0.0);
        });
        hands(&mut app, id, false);
        let draw = AnimationNodeIndex::new(2);
        let sheathe = AnimationNodeIndex::new(3);
        {
            let mut drawing = app.world_mut().entity_mut(entity);
            let (mut performer, mut player, mut clips) = drawing
                .get_components_mut::<(&mut Performer, &mut AnimationPlayer, &mut ClipSet)>()
                .unwrap();
            performer.stance_wanted = true;
            for (row, file, node) in [(108, "draw.ani", draw), (109, "sheathe.ani", sheathe)] {
                performer.clips.insert(row, (node, 1.0));
                performer.clips.insert_file(file, (node, 1.0));
                performer
                    .kinds
                    .insert(node, paragon_core::animation::clip_set::Sampling::Override);
            }
            clips.play_overlay(&mut player, sheathe, 109, paragon_core::game::performing::WEAPON_BLEND);
            player
                .animation_mut(sheathe)
                .unwrap()
                .set_repeat(bevy::animation::RepeatAnimation::Count(0));
        }
        app.add_plugins(ClipEventsPlugin)
            .add_systems(PreUpdate, |world: &mut World| world.run_schedule(ClientPass))
            .add_systems(
                Update,
                (move |world: &mut World| drive_weapon_state(world, entity, id, 1)).in_set(WorldPassSet),
            )
            .add_systems(Update, additive_animations.after(WorldPassSet));
        app.world_mut().write_message(ClipEventCrossed {
            entity,
            id: 13,
            clip: "sheathe.ani".into(),
            text: "".into(),
        });
        app.update();

        assert_eq!(app.world().get::<ClipSet>(entity).unwrap().overlays(), &[(draw, 108)]);
        assert!(app.world().get::<Performer>(entity).unwrap().stance_wanted);
    }
}
