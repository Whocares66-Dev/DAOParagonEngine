//! The performer's combat moves: overlays, additive animations, the evade.

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::objects::{Naming, named_in};
use crate::scripting::performer::Performer;
use crate::scripting::performer::stops::hard_stop;
use crate::scripting::{Draws, ObjectDrawings};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_core::animation::play::AdditivePlay;
use paragon_core::game::combat::CreatureData;
use paragon_core::game::performing::EVADE_V1;
use paragon_core::world::state::object_table::{ObjectId, Objects};
use paragon_core::world::state::timer::WorldClock;

/// Part of `CCObject::PlayOverlayAnimation` (0x00696B50): the draw or sheathe row's clip put on the body's upper layer
/// at a 3.0 blend, not forced, as the rule allows (`paragon_core::game::performing::play_overlay_animation`): played
/// only where the weapons are not as asked, the creature has the clip, an override or additive one, and the clip has
/// no weight (`GetWeightById` at 0x00696B99, whoever played it). Whether the clip was played.
pub(in crate::scripting) fn play_overlay_animation(
    world: &paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    object: u32,
    drawn: bool,
    now: f32,
) -> bool {
    let Some(was) = world.creature(object).map(|o| o.combat.weapons_drawn()) else {
        return false;
    };
    play_overlay_for_weapons(performer, player, was, drawn, now)
}

pub(in crate::scripting) fn play_overlay_for_weapons(
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    was: bool,
    drawn: bool,
    now: f32,
) -> bool {
    let row = paragon_core::game::performing::overlay_row(drawn);
    if was != drawn
        && let Some((node, seconds)) = performer.clips.get(&row).copied()
        && let weighted = player.animation(node).is_some_and(|a| a.weight() != 0.0)
        && paragon_core::game::performing::play_overlay_animation(performer.kinds.of(node), false, weighted)
    {
        player.play(node).set_weight(0.0);
        performer.upper = Some((node, now, seconds));
        performer.drawing = Some((now, row, 0));
        return true;
    }
    false
}

/// Apply the drive's weapon overlay after its rules have released the world.
pub(crate) fn drive_weapon_state(world: &mut World, stance: Entity, object: u32, mode: i32, now: f32) {
    use paragon_core::game::combat::combat_data::WeaponSet;
    use paragon_core::game::performing;

    let Some(wanted) = performing::weapon_state_wanted(mode) else {
        return;
    };
    let Some(creature) = paragon_core::world::World::from_ecs(world).creature(object) else {
        return;
    };
    let combat = &creature.combat;
    let (drawn, in_combat, has_weapon_set) = (
        combat.weapons_drawn(),
        combat.state().is_in_combat(),
        combat.weapon_set() != WeaponSet::None,
    );
    let Ok(mut drawing) = world.get_entity_mut(stance) else {
        return;
    };
    let Ok((mut performer, mut player)) = drawing.get_components_mut::<(&mut Performer, &mut AnimationPlayer)>() else {
        return;
    };
    let trees = if drawn == wanted {
        performing::as_asked_trees(performer.stance_wanted, wanted, has_weapon_set)
    } else {
        let has_clip = performer.clips.contains_key(&performing::overlay_row(wanted));
        if has_clip {
            play_overlay_for_weapons(&mut performer, &mut player, drawn, wanted, now);
        }
        performing::overlay_path_trees(has_clip, in_combat, wanted)
    };
    if let Some(on) = trees {
        performer.stance_wanted = on;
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
    table: Option<Res<Objects>>,
    mut told: Option<MessageReader<AdditivePlay>>,
    bodies: AdditiveBodies,
    mut asked: Local<Vec<AdditivePlay>>,
) {
    let (Some(clock), Some(table), Some(told)) = (clock, table, told.as_mut()) else {
        return;
    };
    let now = clock.now as f32;
    let data = InstallData::of(install.as_ref().map(|i| i.0.as_ref()));
    asked.clear();
    if data.is_some() {
        asked.extend(told.read().copied());
    } else {
        told.clear();
    }
    let AdditiveBodies {
        mut creatures,
        objects,
        combat,
        rows,
    } = bodies;
    for (entity, draws, mut performer, mut player, mut set) in &mut creatures {
        let Ok(&ObjectId(object)) = objects.get(draws.0) else {
            continue;
        };
        // Read the recorded playing row only when an overlay is actually requested.
        let mut playing = None;
        for &AdditivePlay { row, force, .. } in asked.iter().filter(|a| a.creature == object) {
            let Some(data) = data.as_ref() else { continue };
            // PLAYOVERLAYANIMATION (0x00659300) declines while the playing animation's State is 1 (0x00659387).
            let playing = *playing.get_or_insert_with(|| {
                rows.of(entity)
                    .map(paragon_core::animation::playing::PlayingRows::current)
            });
            if !playing.is_some_and(|playing| {
                paragon_core::game::performing::script_command_play_overlay_animation(data, playing)
            }) {
                continue;
            }
            if let Some(&(node, length)) = performer.clips.get(&row) {
                // CCObject::PlayOverlayAnimation (0x00696B50): an override or additive clip, and, unforced, one whose
                // weight is 0 (a clip not playing has none).
                let weighted = player.animation(node).is_some_and(|a| a.weight() != 0.0);
                if !paragon_core::game::performing::play_overlay_animation(performer.kinds.of(node), force, weighted) {
                    continue;
                }
                if let Some((old, ..)) = performer.flinch.take() {
                    player.stop(old);
                }
                player.play(node).set_weight(0.0);
                performer.flinch = Some((node, now, length));
                info!("{now:.2} s: object {object} plays additive row {row} ({length:.2} s)");
            } else {
                debug!("{now:.2} s: object {object} has no clip for additive row {row}");
            }
        }
        for slot in [0, 1] {
            let layer = if slot == 0 { performer.flinch } else { performer.upper };
            let Some((node, began, length)) = layer else {
                continue;
            };
            let t = now - began;
            if t >= length {
                // The layer's clip is done: an override row is State 1 or 2, whose Done is
                // `CCObject::FadeOutFinishedAnimation` (0x00694E90): its weight 0 at once, then the clip stopped on the
                // base (`AnimBase::StopAnimationById` 0x00A5D2E0, slot +0x60 at 0x00694ECB, whose `StopAnimation`
                // 0x00A606B0 lets the clip's sounds go at 0x00A6072A).
                if let Some(active) = player.animation_mut(node) {
                    let mut tween = paragon_core::animation::clip_set::WeightTween::at(active.weight());
                    paragon_core::game::performing::fade_out_finished_animation(&mut tween);
                    active.set_weight(tween.weight());
                }
                player.stop(node);
                set.release_attachments(node);
                if slot == 0 {
                    performer.flinch = None;
                } else {
                    performer.upper = None;
                    // The override row's end is `CCCreature::FadeOutFinishedAnimation` (0x006AA8F0): the unequip row
                    // 109 alone, out of combat with the weapons not drawn, takes the combat trees away
                    // (SetCombatTrees(0)); the draw's 108 ending leaves them on.
                    let unequip = performer
                        .clips
                        .get(&paragon_core::game::performing::UNEQUIP_ROW)
                        .map(|c| c.0)
                        == Some(node);
                    if unequip
                        && let Some(combat) = table.entity(object).and_then(|e| combat.get(e).ok())
                        && paragon_core::game::performing::finished_animation_ends_stance(
                            paragon_core::game::performing::UNEQUIP_ROW,
                            combat.combat.state(),
                            combat.combat.weapons_drawn(),
                        )
                    {
                        performer.stance_wanted = false;
                    }
                }
            } else {
                // The weight rises over the blend it was played at, and holds to the clip's end: an override row is
                // State 1 or 2, whose Done is `FadeOutFinishedAnimation` (0x00694E90): weight 0 at once (blend -1.0,
                // `SetImmediate`) and the clip stopped, so there is no fall (the clip stopping above).
                // The equip overlay's BlendStart (event 11 of its `.evt`) fades it out
                // (`CCObject::OnAnimEventBlendStart` 0x00696BD0: weight 1e-6 at a 3.0 blend, for an override or
                // additive clip); a normal clip's is its Done, which hands on only the current clip, so a layer goes
                // on. The flinch's layer gets no BlendStart here (the app loads no `.evt` for its row: left, in the
                // rule's doc).
                let fades = paragon_core::animation::clip_end::blend_start(performer.kinds.of(node))
                    == paragon_core::animation::clip_end::BlendStart::Fade;
                let blend_start = (slot != 0 && fades)
                    .then(|| performer.drawing.map(|d| d.1))
                    .flatten()
                    .and_then(|row| performer.events.get(&row))
                    .and_then(|events| {
                        events
                            .iter()
                            .find(|e| e.1 == paragon_core::animation::clip_end::EVENT_BLEND_START)
                            .map(|e| e.0)
                    });
                let weight = paragon_core::game::performing::layer_weight_fading(t, slot != 0, blend_start);
                if performer.kinds.of(node) == paragon_core::animation::clip_set::Sampling::Additive {
                    // An additive clip (the mabari's `dmg_v1`) goes on at its weight, not in the base's ratio.
                    if let Some(active) = player.animation_mut(node) {
                        active.set_weight(weight.max(f32::MIN_POSITIVE));
                    }
                } else {
                    // An override clip (`mh_o.rct_odmg_v1`, the equip overlays) at its share of the pose; one with
                    // neither flag in the normal tree's ratio (0x008149D0).
                    set.set_override(node, weight);
                }
            }
        }
    }
    // What was asked of a creature without clips for it is let go.
}

#[derive(SystemParam)]
pub(in crate::scripting) struct AdditiveBodies<'w, 's> {
    creatures: Query<
        'w,
        's,
        (
            Entity,
            &'static Draws,
            &'static mut Performer,
            &'static mut AnimationPlayer,
            &'static mut ClipSet,
        ),
    >,
    objects: Query<'w, 's, &'static ObjectId>,
    combat: Query<'w, 's, &'static CreatureData>,
    rows: crate::creature::clipset::Rows<'w, 's>,
}

/// The target's evade on a miss (lib-agent-2, anim2hit 3 and cbt-ev, 0x006AAE20): the attacker's swing clip reached its
/// event 2 with the blow a miss (the event's own hand's record: the "Left" event the off hand's, so a dual wielder's
/// hit and miss can be evaded on the miss). The rule is `paragon_core::game::performing::play_miss_evade_reaction`;
/// here the target's evade clip (row 181, its tree's own), its attack under way and its draw are handed to it. The
/// evade queued in front with override 2 (`0x0073D150`: `ClearAllCommands(1, 0)` first) clears the target's whole queue
/// (its own swing cancelled, -2).
pub(in crate::scripting) fn evade(
    mut commands: Commands,
    clock: Option<Res<WorldClock>>,
    mut creatures: Query<(Naming, &mut Performer)>,
    objects: Query<&ObjectId>,
) {
    let Some(clock) = clock else { return };
    let now = clock.now as f32;
    for (naming, mut performer) in &mut creatures {
        // An attacker destroyed earlier in the frame is named by the drawing it left.
        if let Some(attacker) = named_in(&objects, naming)
            && let Some(target) = performer.evade_for.take()
        {
            commands.run_system_cached_with(queue_evade, (attacker, target, now));
        }
    }
}

fn queue_evade(
    In((attacker, target, now)): In<(u32, u32, f32)>,
    mut commands: Commands,
    drawings: ObjectDrawings,
    performers: Query<&Performer>,
    install: Option<Res<crate::world::level::Install>>,
) {
    let Some(entity) = drawings.entity(target) else {
        return;
    };
    let Ok(performer) = performers.get(entity) else {
        return;
    };
    // A creature without an evade node resolves the row to its pause.
    if performer.clips.get(&EVADE_V1).is_none_or(|c| c.0 == performer.pause) {
        return;
    }
    let mut rng = performer.rng;
    let install = install.map(|i| i.0.clone());
    commands.queue(move |world: &mut World| {
        // Queueing an evade clears the current command through the core command lifecycle.
        let rules = paragon_core::world::World::from_ecs_mut(world);
        if rules.creature_dead(target) || rules.update_held(target) {
            return;
        }
        let data = InstallData::of(install.as_deref());
        let mut functions = paragon_core::scripting::delivery::functions(rules);
        functions.game.tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NO_TABLES);
        let evaded = paragon_core::game::performing::play_miss_evade_reaction(
            &mut functions.game,
            attacker,
            target,
            true,
            || paragon_core::game::performing::xorshift(&mut rng),
        );
        if let Some(mut performer) = world.get_mut::<Performer>(entity) {
            performer.rng = rng;
        }
        if let Some(row) = evaded {
            info!("{now:.2} s: object {target} evades {attacker} (row {row})");
        }
    });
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
        assert!(!play_overlay_for_weapons(&mut performer, &mut player, false, true, 0.5));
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
            app.add_systems(Update, additive_animations);
            let (entity, id) = creature(&mut app);
            set(&mut app, id, "combat_state", combat);
            hands(&mut app, id, false);
            let node = AnimationNodeIndex::new(2);
            {
                let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
                performer.clips.insert(row, (node, 1.0));
                performer.upper = Some((node, 0.0, 1.0));
                performer.stance_wanted = true;
            }
            app.world_mut().get_mut::<AnimationPlayer>(entity).unwrap().play(node);
            // Past the clip's end.
            app.world_mut().resource_mut::<WorldClock>().now = 2.0;
            app.update();
            let performer = app.world().get::<Performer>(entity).unwrap();
            assert!(
                performer.upper.is_none(),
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
}
