//! The performer's combat moves: overlays, additive animations, the evade, the ended deathblows' safe places.

use crate::creature::clipset::ClipSet;
use crate::scripting::install_data::InstallData;
use crate::scripting::objects::{Naming, named_in};
use crate::scripting::performer::Performer;
use crate::scripting::performer::stops::hard_stop;
use crate::scripting::{Draws, creature_clock, rules};
use bevy::ecs::system::SystemState;
use bevy::prelude::*;
use paragon_core::animation::play::AdditivePlay;
use paragon_core::game::performing::EVADE_V1;
use paragon_core::world::state::object_table::ObjectId;

/// `CCObject::PlayOverlayAnimation` (0x00696B50) of the draw or sheathe row at a 3.0 blend, not forced: played only where the
/// weapons are not as asked, the creature has the clip, an override or additive one, and its own layer has no weight yet
/// (0x00696B99; the other row's clip does not matter). Whether the clip was played.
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
    let row = paragon_core::game::performing::overlay_row(drawn);
    let blocked = paragon_core::game::performing::overlay_blocked(performer.drawing.map(|d| (d.1, now - d.0)), drawn);
    if was != drawn
        && let Some((node, seconds)) = performer.clips.get(&row).copied()
        && paragon_core::game::performing::play_overlay_animation(performer.kinds.of(node), false, blocked)
    {
        player.play(node).set_weight(0.0);
        performer.upper = Some((node, now, seconds));
        performer.drawing = Some((now, row, 0));
        return true;
    }
    false
}

/// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`,
/// lib-agent-2 anim2-hits: the hit reaction, row 103, an override clip that keys only the body and
/// face bones it moves): played once on a node of its own (the transitions leave it be), weighed in
/// and out over the base clips. The asks are the rules' [`AdditivePlay`]s, read in the frame they are told, in their order.
///
/// Exclusive: each creature's combat state and drawn weapons are read in core's world (the unequip's end asks them),
/// before the clips are played; nothing here changes either.
pub(in crate::scripting) fn additive_animations(
    world: &mut World,
    creatures: &mut SystemState<(
        Query<
            'static,
            'static,
            (
                Entity,
                &'static Draws,
                &'static mut Performer,
                &'static mut AnimationPlayer,
                &'static mut ClipSet,
            ),
        >,
        Query<'static, 'static, &'static ObjectId>,
        crate::creature::clipset::Rows<'static, 'static>,
        MessageReader<'static, 'static, AdditivePlay>,
    )>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    let Ok((ids, asked)) = creatures.get_mut(world).map(|(creatures, objects, _, mut told)| {
        let ids = creatures
            .iter()
            .filter_map(|(_, draws, ..)| objects.get(draws.0).ok().map(|id| id.0))
            .collect::<Vec<u32>>();
        // Read every frame, nearly always none.
        (ids, told.read().copied().collect::<Vec<AdditivePlay>>())
    }) else {
        return;
    };
    let now = creature_clock(rules::rules(world));
    // Each creature's combat state and whether its weapons are drawn, as its unequip's end reads them.
    let combat: bevy::platform::collections::HashMap<u32, _> = {
        let w = rules::rules(world);
        ids.iter()
            .filter_map(|&id| {
                w.creature(id)
                    .map(|c| (id, (c.combat.state(), c.combat.weapons_drawn())))
            })
            .collect()
    };
    // The animation table's states decide a request; with no install there is no table to read them from.
    let data = install.as_deref().map(|install| InstallData::new(install, None));
    let Ok((mut creatures, objects, bodies, _)) = creatures.get_mut(world) else {
        return;
    };
    for (entity, draws, mut performer, mut player, mut set) in &mut creatures {
        let Ok(&ObjectId(object)) = objects.get(draws.0) else {
            continue;
        };
        // GetPlayingAnimation 0x006956B0, the recorded +0x13C.
        let playing = bodies
            .of(entity)
            .map(paragon_core::animation::playing::PlayingRows::current);
        for &AdditivePlay { row, force, .. } in asked.iter().filter(|a| a.creature == object) {
            let Some(data) = data.as_ref() else { continue };
            // PLAYOVERLAYANIMATION (0x00659300) declines while the playing animation's State is 1 (0x00659387).
            if !playing.is_some_and(|playing| {
                paragon_core::game::performing::script_command_play_overlay_animation(data, playing)
            }) {
                continue;
            }
            if let Some(&(node, length)) = performer.clips.get(&row) {
                // CCObject::PlayOverlayAnimation (0x00696B50): an override or additive clip, and, unforced, one whose weight
                // is 0 (a clip not playing has none).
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
                // The layer's clip is done: an override row is State 1 or 2, whose Done is `CCObject::FadeOutFinishedAnimation`
                // (0x00694E90): its weight 0 at once, then the clip stopped on the base (`AnimBase::StopAnimationById`
                // 0x00A5D2E0, slot +0x60 at 0x00694ECB, whose `StopAnimation` 0x00A606B0 lets the clip's sounds go at
                // 0x00A6072A).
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
                    // The override row's end is `CCCreature::FadeOutFinishedAnimation` (0x006AA8F0): the unequip row 109
                    // alone, out of combat with the weapons not drawn, takes the combat trees away (SetCombatTrees(0)); the
                    // draw's 108 ending leaves them on.
                    let unequip = performer
                        .clips
                        .get(&paragon_core::game::performing::UNEQUIP_ROW)
                        .map(|c| c.0)
                        == Some(node);
                    if unequip
                        && let Some(&(state, drawn)) = combat.get(&object)
                        && paragon_core::game::performing::finished_animation_ends_stance(
                            paragon_core::game::performing::UNEQUIP_ROW,
                            state,
                            drawn,
                        )
                    {
                        performer.stance_wanted = false;
                    }
                }
            } else {
                // The weight rises over the blend it was played at, and holds to the clip's end: an override row is State 1
                // or 2, whose Done is `FadeOutFinishedAnimation` (0x00694E90): weight 0 at once (blend -1.0, `SetImmediate`)
                // and the clip stopped, so there is no fall (the clip stopping above).
                // The equip overlay's BlendStart (event 11 of its `.evt`) fades it out (`CCObject::OnAnimEventBlendStart`
                // 0x00696BD0: weight 1e-6 at a 3.0 blend, for an override or additive clip); a normal clip's is its Done,
                // which hands on only the current clip, so a layer goes on. The flinch's layer gets no BlendStart here (the app loads no `.evt` for its
                // row: left, in the rule's doc).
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
                    // An override clip (`mh_o.rct_odmg_v1`, the equip overlays) at its share of the pose; one with neither
                    // flag in the normal tree's ratio (0x008149D0).
                    set.set_override(node, weight);
                }
            }
        }
    }
    // What was asked of a creature without clips for it is let go.
}

/// The target's evade on a miss (lib-agent-2, anim2hit 3 and cbt-ev, 0x006AAE20): the attacker's swing clip reached its event 2 with
/// the blow a miss (the event's own hand's record: the "Left" event the off hand's, so a dual wielder's hit and miss can be
/// evaded on the miss). The rule is `paragon_core::game::performing::play_miss_evade_reaction`; here the target's evade clip (row
/// 181, its tree's own), its attack under way and its draw are handed to it. The evade queued in front with override 2
/// (`0x0073D150`: `ClearAllCommands(1, 0)` first) clears the target's whole queue (its own swing cancelled, -2).
///
/// Exclusive: the evade is core's over the whole world. The target's small generator (its performer's) is lent to the rule
/// and kept after it.
pub(in crate::scripting) fn evade(
    world: &mut World,
    bodies: &mut SystemState<(
        Query<'static, 'static, (Naming, &'static mut Performer)>,
        crate::scripting::ObjectDrawings<'static, 'static>,
        Query<'static, 'static, &'static ObjectId>,
    )>,
) {
    if !rules::has_rules(world) {
        return;
    }
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    // The tables the target's ranged weapon and the attacker's reach are read from.
    let data = install.as_deref().map(|install| InstallData::new(install, None));
    let asked: Vec<(u32, u32)> = {
        let Ok((mut creatures, _, objects)) = bodies.get_mut(world) else {
            return;
        };
        creatures
            .iter_mut()
            .filter_map(|(naming, mut performer)| {
                // An attacker destroyed earlier in the frame is named by the drawing it left.
                let attacker = named_in(&objects, naming)?;
                performer.evade_for.take().map(|t| (attacker, t))
            })
            .collect()
    };
    let now = creature_clock(rules::rules(world));
    for (attacker, target) in asked {
        let w = rules::rules(world);
        if w.creature_dead(target) || w.update_held(target) {
            continue;
        }
        // The target's body: whether it has its own evade clip, and its generator.
        let (entity, has_clip, mut rng) = {
            let Ok((mut creatures, objects, _)) = bodies.get_mut(world) else {
                continue;
            };
            let Some(entity) = objects.entity(target) else {
                continue;
            };
            let Ok((_, performer)) = creatures.get_mut(entity) else {
                continue;
            };
            // The clip must be the tree's own: a creature without an evade node (wolf, ogre) resolves row 181 to its pause.
            let has_clip = performer.clips.get(&EVADE_V1).is_some_and(|c| c.0 != performer.pause);
            (entity, has_clip, performer.rng)
        };
        let evaded = {
            let mut functions = paragon_core::scripting::delivery::functions(rules::rules_mut(world));
            functions.game.tables = data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data);
            paragon_core::game::performing::play_miss_evade_reaction(&mut functions, attacker, target, has_clip, || {
                paragon_core::game::performing::xorshift(&mut rng)
            })
        };
        if let Ok((mut creatures, ..)) = bodies.get_mut(world)
            && let Ok((_, mut performer)) = creatures.get_mut(entity)
        {
            performer.rng = rng;
        }
        if let Some(row) = evaded {
            info!("{now:.2} s: object {target} evades {attacker} (row {row})");
        }
    }
}

/// The ended manual placements' snaps (`EndManualPlacement` 0x006BA870, from DeathblowEnd, ExecuteEffectEnd and InteractEnd) and
/// the ended deathblows' safe places (`Commands::DeathblowEnd` 0x00747360, the search at 0x00747447), whatever ended them:
/// core's `Functions::deathblow_safe_places`, run here because it asks the level's search with the install's tables. The
/// deathblow's start and its cast are the command step's (core's `carry_out/step/deathblow.rs`).
/// Exclusive: the search runs over the whole world.
pub(in crate::scripting) fn deathblow_safe_places(world: &mut World) {
    if !rules::has_rules(world) {
        return;
    }
    let w = rules::rules(world);
    if !w.deathblow_ends.is_empty() || !w.placement_snaps.is_empty() {
        rules::with_game(world, |f| {
            paragon_core::game::combat::deathblow::deathblow_safe_places(&mut f.game)
        });
    }
}

/// What `Conversation::BindLookAt` (0x007F2460) does to a creature a cut binds besides the look-at: `HardStop` (the movement
/// controller to idle, its tree weights zeroed and leaf clips stopped: 0x00A6BE10) and `SetCombatTrees(0)` (0x006A7F30, the
/// combat trees off), and `StopAllSounds` (0x0069E590: `SoundEmitter::StopAllInstances` on the emitters at +0x870, the call at
/// 0x0069E599, and +0x8D0, the tail jump at 0x0069E5A5: [`crate::audio::creature_sound::StopAllSounds`]). The equip events 5 and 6
/// are the cut's weapons (`ActionDrawWeapon`). Not done: the physics controller's destruction.
/// Run right after the cutscenes' binds (`load`, `follow_dialogue` in conversation/cutscene.rs), so a creature bound in a
/// frame is stopped in that frame, before the cut's first update, as the exe's bind stops it inside the call.
pub(crate) fn bound_to_cut(
    mut commands: Commands,
    mut stops: MessageWriter<crate::audio::creature_sound::StopAllSounds>,
    mut bound: Query<
        (Entity, &mut Performer, &mut crate::world::level::Walker),
        Added<crate::conversation::cutscene::Acting>,
    >,
) {
    for (entity, mut performer, mut walker) in &mut bound {
        // `StopAllSounds` (0x0069E590): the emitter at +0x870 (the call at 0x0069E599), the one at +0x8D0 (the tail jump, 0x0069E5A5).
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

    /// `CCCreature::FadeOutFinishedAnimation` 0x006AA8F0 ends with `CCObject::FadeOutFinishedAnimation` (0x00694E90, called at
    /// 0x006AA92A) for every row: the equip overlay that has run out is stopped and its layer let go, whether or not its end
    /// took the combat trees off (the draw's 108, the sheathe's 109 in combat and out).
    #[test]
    fn fade_out_finished_animation_stops_every_finished_overlay() {
        use paragon_core::game::performing::UNEQUIP_ROW;
        for (row, combat, trees_off) in [(108, 0, false), (UNEQUIP_ROW, 1, false), (UNEQUIP_ROW, 0, true)] {
            let mut app = App::new();
            rules::rules_into(app.world_mut(), paragon_core::world::World::default());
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
            rules::rules_mut(app.world_mut()).clock_mut().now = 2.0;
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
}
