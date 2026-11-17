//! The performer's combat moves: overlays, additive animations, the evade, the deathblow.

use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::clips::load_row;
use crate::scripting::performer::stops::{hard_stop, state_zero};
use crate::scripting::performer::weapons::Blow;
use crate::scripting::performer::{BLEND, Performer, effects};
use crate::scripting::{ScriptCache, ScriptObject, ScriptWorld, creature_clock, with_functions};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::game::commands::SUCCESSFUL;
use paragon_core::game::performing::{EVADE_V1, row_loops, row_transition};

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
    let Some(was) = world
        .get(object)
        .map(paragon_core::world::creature::drawn_weapons::weapons_drawn)
    else {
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
/// and out over the base clips.
pub(in crate::scripting) fn additive_animations(
    mut world: ResMut<ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &mut AnimationPlayer, &mut ClipSet)>,
) {
    let now = creature_clock(&world);
    let asked = std::mem::take(&mut world.0.additive_animations);
    // The animation table's states decide a request; with no install there is no table to read them from.
    let data = install.as_deref().map(|install| InstallData::new(&install.0, None));
    for (object, mut performer, mut player, mut set) in &mut creatures {
        for (_, row, force) in asked.iter().filter(|(o, ..)| *o == object.0) {
            let Some(data) = data.as_ref() else { continue };
            // PLAYOVERLAYANIMATION (0x00659300) declines while the playing animation's State is 1 (0x00659387).
            // GetPlayingAnimation 0x006956B0, the recorded +0x13C.
            if !paragon_core::game::performing::script_command_play_overlay_animation(data, set.row()) {
                continue;
            }
            if let Some(&(node, length)) = performer.clips.get(row) {
                // CCObject::PlayOverlayAnimation (0x00696B50): an override or additive clip, and, unforced, one whose weight
                // is 0 (a clip not playing has none).
                let weighted = player.animation(node).is_some_and(|a| a.weight() != 0.0);
                if !paragon_core::game::performing::play_overlay_animation(performer.kinds.of(node), *force, weighted) {
                    continue;
                }
                if let Some((old, ..)) = performer.flinch.take() {
                    player.stop(old);
                }
                player.play(node).set_weight(0.0);
                performer.flinch = Some((node, now, length));
                info!(
                    "{now:.2} s: object {} plays additive row {row} ({length:.2} s)",
                    object.0
                );
            } else {
                debug!("{now:.2} s: object {} has no clip for additive row {row}", object.0);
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
                        && let Some(o) = world.0.get(object.0)
                        && paragon_core::game::performing::finished_animation_ends_stance(
                            paragon_core::game::performing::UNEQUIP_ROW,
                            o.state.get("combat_state").copied().unwrap_or(0),
                            paragon_core::world::creature::drawn_weapons::weapons_drawn(o),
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
                let fades = paragon_core::game::performing::on_anim_event_blend_start(performer.kinds.of(node))
                    == paragon_core::game::performing::BlendStart::Fade;
                let blend_start = (slot != 0 && fades)
                    .then(|| performer.drawing.map(|d| d.1))
                    .flatten()
                    .and_then(|row| performer.events.get(&row))
                    .and_then(|events| {
                        events
                            .iter()
                            .find(|e| e.1 == paragon_core::game::performing::EVENT_BLEND_START)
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
pub(in crate::scripting) fn evade(
    mut world: ResMut<ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
    mut creatures: Query<(&ScriptObject, &mut Performer)>,
) {
    let now = creature_clock(&world);
    // The tables the target's ranged weapon and the attacker's reach are read from.
    let data = install.as_deref().map(|install| InstallData::new(&install.0, None));
    let asked: Vec<(u32, u32)> = creatures
        .iter_mut()
        .filter_map(|(object, mut performer, ..)| performer.evade_for.take().map(|t| (object.0, t)))
        .collect();
    for (attacker, target) in asked {
        for (object, mut performer) in &mut creatures {
            if object.0 != target || world.0.creature_dead(target) || world.0.update_held(target) {
                continue;
            }
            // The clip must be the tree's own: a creature without an evade node (wolf, ogre) resolves row 181 to its pause.
            let has_clip = performer.clips.get(&EVADE_V1).is_some_and(|c| c.0 != performer.pause);
            let Performer { carrying, rng, .. } = &mut *performer;
            let mut functions = paragon_core::scripting::commands::Functions::new(&mut world.0);
            functions.data = data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data);
            if let Some(row) = paragon_core::game::performing::play_miss_evade_reaction(
                &mut functions,
                attacker,
                target,
                carrying.attack.as_ref(),
                has_clip,
                || paragon_core::game::performing::xorshift(rng),
            ) {
                info!("{now:.2} s: object {target} evades {attacker} (row {row})");
            }
        }
    }
}

/// CommandDeathBlow (type 38, on the attacker alone: the scripts queue it at the front after SetAttackResult 4, combat_h.nss:957),
/// its start handler 0x00745E10 (DAOLib dev/ANIMATION.md, "The deathblow", and the Deathblow entry above it; lib-agent-2,
/// 2026-10-23; its disassembly re-read 2026-11-06), run by `paragon_core::game::combat::deathblow::deathblow_start` up to the cast this plays (the
/// humanoid gate, the temporary trees, the kill, the lent sync tree and the pair's binding): the row, placement and victim by
/// `paragon_core::game::combat::attack::deathblow_start::deathblow_choice` (the
/// exact match, `rand() % n` among several; the plain death for a target busy with a static command other than ExecuteEffect,
/// no kill for one already under a death effect; with no target creature the row looked up all the same and the cast played).
/// The kill lands here, at the start: a type-7 death effect on the target, the attacker its creator, its ints the row and 1
/// (`Functions::deathblow_death`, 0x007461C3-0x00746234 through 0x007A1A20), whose handler 0x007A12E0 raises APPLY_EFFECT and
/// queues the target's ExecuteEffect (32), which plays the row's React (`die`, from the effect's animation). No animation
/// event and no scripted damage: event 30 only paints a visual effect (0x006A62F0). The target is given no command and is
/// neither moved nor turned; the attacker plays the row's CastAnim (sub-action 37, 0x007A5FC0) where it stands, turned to the
/// target. Its placement record (0x0074639D's 0.15 s) reaches only the root-motion object, whose update (0x00A65ED0) moves a
/// creature for a clip with a gob track (field 4008) alone, which no deathblow clip has (DAOLib dev/ANIMATION.md, "Who carries
/// out the placement"): in vanilla the attacker moved 0.004 m across a deathblow (#298, Eluvian). No row: the attacker plays
/// 107 and the target dies table 103's
/// row 1. Its cast begun, the attacker holds the time scale and, at a large creature's spot, the camera's follow, and is out of
/// the other creatures' way until the clip runs out (`World::deathblow_begun`, core's combat/deathblow.rs); the command's end,
/// however it ends, gives them back and puts the attacker on a safe place (`Commands::DeathblowEnd` 0x00747360, run by core
/// at the end; the place here, `Functions::deathblow_safe_places`). The attacker is bound to its victim, its cast placed
/// (`paragon_core::game::combat::deathblow::deathblow_bind`: the large creatures' own spots, tables 118 to 122, or the stand-off from the victim), and the
/// cast's clip, where it has a gob track, slides it there (`start_motion`); the clips' attach-point events then walk its root
/// (`creature/root_motion.rs`'s `apply_sync`).
pub(in crate::scripting) fn deathblow(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::talks::Talks>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut crate::world::level::Walker,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        &mut Transform,
        Entity,
    )>,
) {
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    // The deathblows begun this frame: attacker, its command and the target.
    let starts: Vec<(u32, u64, u32, i32)> = creatures
        .iter()
        .filter_map(|(object, performer, ..)| {
            // A finished deathblow (its sub-actions done, waiting for its next step) is not begun again.
            let c = world.0.under_way(object.0)?;
            (c.kind == paragon_core::game::commands::DEATHBLOW && performer.blow.is_none()).then(|| {
                (
                    object.0,
                    c.id,
                    c.objects
                        .first()
                        .copied()
                        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID),
                    c.ints.first().copied().unwrap_or(0),
                )
            })
        })
        .collect();
    for (attacker, command, target, kind) in starts {
        let (from, wield) = creatures
            .iter()
            .find(|c| c.0.0 == attacker)
            .map_or((Vec2::ZERO, 1), |c| (c.8.translation.truncate(), c.1.wield));
        // A creature with nothing equipped in the script world (a bare model; placed and created creatures carry their
        // template's items, level.rs give_template_items and objects.rs create_object) is taken as wielding a blade in the
        // style its model was built in, where the engine would find no row for an empty hand.
        let look = creatures.iter().find(|c| c.0.0 == target).map(|c| c.7.appearance);
        // The target's playing animation (`GetPlayingAnimation` 0x006956B0), whose state the automatic choice reads.
        let playing = creatures.iter().find(|c| c.0.0 == target).map(|c| c.3.row()); // 0x006956B8
        let standin = world
            .0
            .get(attacker)
            .is_some_and(|o| o.equipped.is_empty())
            .then_some((1, wield));
        let attacker_look = creatures.iter().find(|c| c.0.0 == attacker).map(|c| c.7.appearance);
        // The start (paragon_core::game::combat::deathblow::deathblow_start, the handler 0x00745E10), the gore option taken as on (the game's default; its
        // byte, 0x00838210, is not identified).
        let started = {
            let mut rand = || {
                creatures
                    .iter_mut()
                    .find(|c| c.0.0 == attacker)
                    .map_or(0, |mut c| c.1.random())
            };
            let host = paragon_core::game::combat::deathblow::DeathblowHost {
                gore: true,
                standin,
                attacker_look,
                target_look: look,
                target_playing: playing,
                rand: &mut rand,
            };
            with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
                paragon_core::game::combat::deathblow::deathblow_start(f, attacker, target, kind, host)
            })
        };
        let (choice, cast, placed) = match started {
            paragon_core::game::combat::deathblow::DeathblowStarted::NotHumanoid => {
                // The handler answers 0; `StartNextCommand` (0x0073C7D0) drops it and the command, with no sub-action, ends in
                // success at the next step's head (`paragon_core::game::commands::START_REFUSED_END`, `StepCommands` 0x0073D320).
                world
                    .0
                    .complete(attacker, paragon_core::game::commands::START_REFUSED_END);
                info!(
                    "{now:.2} s: object {attacker}'s deathblow on {target} is refused: the attacker is no combat humanoid"
                );
                continue;
            }
            paragon_core::game::combat::deathblow::DeathblowStarted::Refused(choice) => {
                // The weapon class test refused it (0x00745F3D), the movement controller already in state 0 (0x00745EC4).
                info!(
                    "{now:.2} s: object {attacker}'s deathblow on {target} is refused ({})",
                    choice.why
                );
                if let Some(mut c) = creatures.iter_mut().find(|c| c.0.0 == attacker) {
                    state_zero(&mut c.1, &mut c.4);
                }
                world
                    .0
                    .complete(attacker, paragon_core::game::commands::START_REFUSED_END);
                continue;
            }
            paragon_core::game::combat::deathblow::DeathblowStarted::Begun { choice, cast, placed } => {
                (choice, cast, placed)
            }
        };
        let paragon_core::game::combat::attack::deathblow_start::DeathblowChoice {
            row,
            placement,
            victim,
            why,
        } = choice;
        info!("{now:.2} s: object {attacker}'s deathblow row {row}, placement {placement}, victim {victim:?} ({why})");
        if let Some(victim) = victim {
            world.0.melee.release(victim, None);
        }
        let chosen = creatures
            .iter_mut()
            .find(|c| c.0.0 == attacker)
            .and_then(|mut c| load_row(&install.0, &mut graphs, &mut clip_assets, c.5, c.6, c.7, &mut c.1, cast));
        let Some((cast_node, cast_len)) = chosen else {
            // No clip to play: the command done.
            world.0.complete(attacker, SUCCESSFUL);
            info!("{now:.2} s: object {attacker}'s deathblow on {target} has no clip (row {row}, cast {cast})");
            continue;
        };
        // Turned to the victim (the placement record is made only with one, 0x0074631D).
        let to = victim.and_then(|v| {
            creatures
                .iter()
                .find(|c| c.0.0 == v)
                .map(|c| c.8.translation.truncate())
        });
        if let Some(mut c) = creatures.iter_mut().find(|c| c.0.0 == attacker) {
            let p = &mut *c.1;
            p.carrying.attack = None;
            p.carrying.until = None;
            p.carrying.moving = false;
            p.blow = Some(Blow {
                command,
                until: now + cast_len,
            });
            c.4.stop_movement(true);
            c.4.speed = 0.0;
            c.4.running = false;
            c.3.play(&mut c.2, cast, cast_node, BLEND);
            // The cast's placement reaches the root motion (`ApplyAnimationPlacement` 0x007A3370 through `PlayAnimation` 0x007A4390, at
            // its step length): a clip with a gob track slides the attacker to it over the share of the clip, by the controller (here
            // plainly: its manual placement is set).
            let lengths = paragon_core::game::performing::death_chain_lengths(&data, cast, |r| {
                load_row(&install.0, &mut graphs, &mut clip_assets, c.5, c.6, c.7, &mut c.1, r).map(|x| x.1)
            });
            let step_seconds =
                effects::clip_step_seconds(&install.0, &data, c.7, &c.1, &world.0, attacker, cast, &lengths);
            effects::start_motion(
                &mut commands,
                c.9,
                &install.0,
                c.7,
                &c.1,
                cast,
                step_seconds,
                c.8.translation,
                c.4.orientation,
                placed,
            );
            // The cast clip hands back to the pause when it is done (0x00696C50, at 3.0), the command ending with it.
            let pause = c.1.pause;
            let (graph, rest, tree) = (c.5, c.6, c.7);
            let (performer, clips) = (&mut c.1, &mut c.3);
            clips.follow(
                cast,
                pause,
                |r| row_transition(&data, r),
                |r| row_loops(&data, r),
                |r| {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        performer,
                        r,
                    )
                    .map(|c| c.0)
                },
            );
            if let Some(to) = to {
                c.4.orientation = paragon_core::math::Vec3::from_angle((to - from).extend(0.0).core().to_angle());
            }
        }
        // The cast added: the time scale held, the camera's follow at a placement, the controller out of the way.
        world.0.deathblow_begun(attacker, placement);
        info!(
            "{now:.2} s: object {attacker} deathblows {target}: row {row}, cast {cast} ({cast_len:.2} s), victim {victim:?}"
        );
    }
    // The blows under way: their end.
    for (object, mut performer, mut player, mut transitions, _, _, _, _, _, _) in &mut creatures {
        if let Some(blow) = performer.blow.as_ref()
            && now >= blow.until
        {
            let command = blow.command;
            performer.blow = None;
            // The cast's clip run out: the controller counted in again (PlayAnimation 0x007A467E).
            world.0.deathblow_cast_ended(object.0);
            if world.0.get(object.0).and_then(|o| o.current.as_ref()).map(|c| c.id) == Some(command) {
                world.0.complete(object.0, SUCCESSFUL);
            }
            // The pause comes by the clip's Done, asked at its start; a clip that had not ended is handed back now.
            if !transitions.handing_on() {
                let pause = performer.pause;
                transitions.play(&mut player, PAUSE_ROW, pause, BLEND).repeat();
            }
        }
    }
    // The ended manual placements' snaps (`EndManualPlacement` 0x006BA870, from DeathblowEnd, ExecuteEffectEnd and InteractEnd) and the ended
    // blows' safe places (DeathblowEnd 0x00747447), whatever ended them.
    if !world.0.deathblow_ends.is_empty() || !world.0.placement_snaps.is_empty() {
        with_functions(&mut world, &install.0, &mut cache, talks.as_deref(), |f| {
            f.deathblow_safe_places()
        });
    }
}

/// What `Conversation::BindLookAt` (0x007F2460) does to a creature a cut binds besides the look-at: `HardStop` (the movement
/// controller to idle, its tree weights zeroed and leaf clips stopped: 0x00A6BE10) and `SetCombatTrees(0)` (0x006A7F30, the
/// combat trees off), and `StopAllSounds` (0x0069E590: `SoundEmitter::StopAllInstances` on the emitters at +0x870, the call at
/// 0x0069E599, and +0x8D0, the tail jump at 0x0069E5A5: [`crate::audio::creature_sound::StopAllSounds`]). The equip events 5 and 6
/// are the cut's weapons (`ActionDrawWeapon`). Not done: the physics controller's destruction.
pub(in crate::scripting) fn bound_to_cut(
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
        hard_stop(&mut commands, entity, &mut performer, &mut walker);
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
            app.init_resource::<ScriptWorld>()
                .add_systems(Update, additive_animations);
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
            app.world_mut().resource_mut::<ScriptWorld>().0.now = 2.0;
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
