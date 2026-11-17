//! A creature's acting: its `Performer` (the clips loaded for it and the one playing), the animation a command asks for
//! fetched and stepped, the weapon drawn and sheathed, the overlays and evades, the deathblow, the idle twitches, the
//! stance's pause and move, the level of detail bands, and the model's places given back to the script world.

use crate::vector::{ToCore, ToGlam};
pub(super) mod effects;

use super::abilities::cast_events;
use super::attack::Body;
use super::install_data::InstallData;
use super::{ScriptCache, ScriptObject, ScriptTrace, ScriptWorld, creature_clock, with_functions};
use crate::creature::clipset::{ClipSet, PAUSE_ROW};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use effects::Pose;
use paragon_core::game::swing::{CombatAnimTable, SwingEvents};
use paragon_core::gui::GameMode;
use paragon_core::{
    game::commands::{CommandData, LOOPING, PLAY_ANIMATION, SUCCESSFUL, USE_ABILITY, animation::AnimationStep},
    world::World,
};
use std::time::Duration;

/// A creature's clips by animation row, as its animation set finds them (`paragon_core::game::performing::ClipCache`, which holds the
/// trees' order, `CCCreature::SetCombatTrees` 0x006A7F30): each row's clip is its graph node and seconds. The exe's other half
/// of the call is the movement controller's combat-speed flag (`SetCombatSpeed`, the
/// controller's +0xF9, `Performer::in_combat`). A row loaded for one order is not the other's; a row the figure was built
/// with (its idle, walk, draw and swings, chosen by their trees when it was made) is the same in both.
pub type ClipCache = paragon_core::game::performing::ClipCache<AnimationNodeIndex>;

/// A creature's animations for its commands: its pause, and each animation it has a clip for
/// by its row of the animation tables (graph node, seconds); and when what it is doing ends.
#[derive(Component)]
pub struct Performer {
    pub pause: AnimationNodeIndex,
    pub clips: ClipCache,
    /// The override tree of an effect's creator, loaded into this creature's trees while the effect shows
    /// (`CCCreature::vfunction29` 0x006B9170 through `0x006B5B30`(1, name, 0)), and its clips by row: a row the tree has is
    /// played from it, not from the creature's own trees (`load_row`).
    borrowed: Option<String>,
    borrowed_clips: HashMap<i32, (AnimationNodeIndex, f32)>,
    /// Its walk cycle and the rate it plays at (its walking speed over the cycle's).
    pub walk: Option<(AnimationNodeIndex, f32)>,
    /// Its command as it is carried out: what the sub-actions keep between its updates (core's `Carrying`, which
    /// `paragon_core::game::carry_out::step_commands` runs).
    pub carrying: paragon_core::game::carry_out::Carrying,
    /// Which hands' weapons the figure hangs drawn, (main, off): the combat block's bytes as `hang_weapons` last put them.
    pub(super) hung: (bool, bool),
    /// #34: its run cycle and the rate it plays at (its running speed over the cycle's), for a
    /// move that runs (the follow's always, a click's as the party's toggle says).
    pub run: Option<(AnimationNodeIndex, f32)>,
    /// The appearance row (apr_base) its figure was last built with: the movement controller's +0xE8, which
    /// `MovementController::SetAppearanceType` (0x00A63D10) compares a new build's with ([`Performer::refigure`]).
    pub(crate) appearance_row: i32,
    /// Its stances: exploring's pause and walk, and combat's (its combat trees' pause and run, and
    /// the run's ground speed and its cycle's), swapped in as it enters and leaves combat (`stance`).
    pub exploring: Option<Stance>,
    pub fighting: Option<Stance>,
    /// The stance the engine's last call of 0x006A7F30 asked for (its combat trees, the movement controller's +0xF9 and
    /// Game_CbtSpeed on, or the exploring ones): set where the engine calls it (`stance`, `sheathing`, `move_weapons`), applied
    /// by `stance` to the clip cache's combat trees (`ClipCache::set_combat_trees`, `in_combat()`).
    pub(super) stance_wanted: bool,
    /// Whether `stance_wanted` has been given its first value (the creature's load, 0x006BDC70 calling 0x006A7F30 with
    /// the combat state, or 0x006A8580(1, 0) with WeaponsDrawn).
    pub(super) stance_known: bool,
    /// Its idle twitch: the countdown (`CCCreature` +0x7E0, milliseconds; none before the load's roll) (`idle_twitch`).
    twitch_ms: Option<i32>,
    /// The state of its small generator (`random`).
    rng: u32,
    /// Its draw and sheathing clips' events that move its weapons (3 EquipR, 4 EquipL, 5 UnequipR,
    /// 6 UnequipL), by animation row, each its time in seconds and id (`weapon_events`).
    pub events: HashMap<i32, Vec<(f32, i32)>>,
    /// The clip of its draw or sheathing under way: when it began, its row, and how many of the row's
    /// events have fired (`move_weapons`).
    pub(super) drawing: Option<(f32, i32, usize)>,
    /// Its swing clips' events by the clip (`swing_events`): the events are the played clip's own file's, so a row that is
    /// another clip in another arrangement of the list (a dual wielder's off-hand swings drawn, whose impacts say "|Left") has
    /// that clip's (`OnAnimEventAttackImpact` 0x006A6230 reads the string of the event the playing clip raised). Then whether
    /// it fights with two weapons (a DW style: each hand's swing has its own rows), and the last swing it picked (its key and
    /// index).
    pub swing_events: HashMap<AnimationNodeIndex, SwingEvents>,
    /// Its cast clips' events by row (`cast_events`: 7, 9, 10).
    pub cast_events: HashMap<i32, [Option<f32>; 3]>,
    pub dual_wield: bool,
    swing_pick: paragon_core::game::performing::SwingPick,
    /// The override layer playing over what it does (a hit's flinch, anim_base 103): its node, when it
    /// began and its length (`additive_animations`).
    flinch: Option<(AnimationNodeIndex, f32, f32)>,
    /// The graph's layers (creature/anim.rs `Layers`), where it has them, and which of its clips are additive or override by
    /// their own flags (core's `Sampling`, 0x008149D0): an additive clip is played with its weight on the additive layer, an
    /// override clip at its share of the pose on the override layer, and any other as a ratio of the normal tree's.
    pub layers: Option<crate::creature::anim::Layers>,
    pub kinds: crate::creature::anim::ClipKinds,
    /// The upper body's equip or unequip (anim_combat 108, 109) while the legs move: the same kind of layer.
    pub(super) upper: Option<(AnimationNodeIndex, f32, f32)>,
    /// A swing of its own missed at this target and reached its reaction event: the target's evade is asked
    /// (`evade`).
    pub(super) evade_for: Option<u32>,
    /// Its shots' arrows that have left the bow and fly on their own (`paragon_core::game::swing::ArrowAway`), whatever its commands
    /// do meanwhile.
    pub(super) arrows_away: Vec<paragon_core::game::swing::ArrowAway>,
    /// How it wields as its model was built (table 102's WeaponWield: 1 one weapon, 2 two, 3 two-handed): the stand-in for
    /// a creature whose weapons the script world does not hold (spawned from a template, not equipped there).
    pub wield: i32,
    /// A deathblow it gives, under way (`deathblow`).
    pub(super) blow: Option<Blow>,
    /// The pose of an effect it stands under (`effect_poses`).
    pub(super) pose: Option<Pose>,
}

/// Whether the animation table's row has DisableLookAt set (`GdaTables::GetAnimDisableLookAt` 0x005CA660, read by
/// `CCCreature::ResumeLookAt` 0x006A0040): draw and sheathe, the damage and death rows and most reactions.
pub(crate) fn disables_look_at(install: &daolib_sys::Index, row: i32) -> bool {
    paragon_core::game::performing::disables_look_at(&InstallData::new(install, None), row)
}

/// A deathblow under way, on the attacker (CommandDeathBlow, its start 0x00745E10 and sub-action 37: lib-agent-2).
pub(super) struct Blow {
    command: u64,
    /// When the attacker's clip ends.
    until: f32,
}

/// A clip's events that move the weapons: 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL, each its time
/// in seconds and id, by time; and its BlendStart (11), which fades an override layer out (`additive_animations`).
pub fn weapon_events(install: &daolib_sys::Index, file: &str) -> Vec<(f32, i32)> {
    let _phase = daolib_sys::profile::phase("weapon_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut events: Vec<(f32, i32)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| (3..=6).contains(&e.id) || e.id == paragon_core::game::performing::EVENT_BLEND_START as u32)
        .map(|e| (e.time as f32, e.id as i32))
        .collect();
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    events
}

/// A Sheathing command's sub-action 48 (int 0 of 0 sheathes, 1 draws, any other toggles), its wait out
/// (`paragon_core`'s step, `Commands::SheathingStart` 0x007429F0), as the engine runs it: done at once if the weapons are already as
/// asked; else the draw or sheathing clip of its weapon style plays, the row 100 or 101 and, while
/// the combat state is set, 177 or 178, its weapons moving at the clip's events (`move_weapons`) and
/// the command done when it ends (`carry_out`'s `until`). A creature with no such clip changes at once, and plays its unarmed
/// row 110 or 111 where it has one (`paragon_core::game::performing::draw_or_sheathe_step`).
pub(super) fn sheathing(
    world: &mut paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut ClipSet,
    object: u32,
    command: &CommandData,
    now: f32,
) {
    let (was, combat_state) = world.get(object).map_or((false, 0), |o| {
        (
            paragon_core::world::creature::weapons_drawn(o),
            o.state.get("combat_state").copied().unwrap_or(0),
        )
    });
    // 0x007A273A: flag 0 of its data and the combat state 1 end it at once.
    let flag0 = command.flags.first().copied().unwrap_or(false);
    let skipped = paragon_core::game::performing::stance_skipped(flag0, combat_state); // `IsInCombat`, CALL 0x007A2733
    if skipped {
        world.complete(object, SUCCESSFUL); // RET 0x007A298A
        return;
    }
    let drawn = paragon_core::game::performing::sheathing_drawn(command, was);
    // Done at once with the weapons as asked, or while the other half's overlay (108 for a draw, 109 for a sheathe) has weight.
    let overlay = performer.upper.and(performer.drawing.map(|d| d.1));
    if paragon_core::game::performing::stance_already(drawn, was, overlay) {
        world.complete(object, SUCCESSFUL); // RET 0x007A298A
        return;
    }
    let step = play_stance(world, performer, player, transitions, object, drawn, combat_state, now); // CALL 0x007A2883
    match step {
        Some(seconds) => performer.carrying.until = Some(now + seconds),
        None => world.complete(object, SUCCESSFUL),
    }
}

/// Sub-action 48's change of stance (0x007A26E0): the drawn state set, and the draw or sheathing clip of its weapon style
/// begun, its length answered; none for a creature with no such clip.
pub(super) fn play_stance(
    world: &mut paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    transitions: &mut ClipSet,
    object: u32,
    drawn: bool,
    combat_state: i32,
    now: f32,
) -> Option<f32> {
    // `HasAnimation` (0x00694E70, 0x007A2893 and 0x007A2944): the clip cache holds a clip for each row the creature has.
    let step = paragon_core::game::performing::draw_or_sheathe_step(drawn, combat_state, |row| {
        performer.clips.contains_key(&row)
    });
    // CCCreature::Play (0x006AA7E0) calls 0x006A7F30 for rows 100 and 110 (1) and 101 and 111 (0).
    let play = |performer: &mut Performer, player: &mut AnimationPlayer, transitions: &mut ClipSet, row: i32| {
        if paragon_core::game::performing::combat_trees_asked_by(row).is_some() {
            performer.stance_wanted = drawn;
        }
        let (node, seconds) = performer.clips.get(&row).copied()?;
        transitions.play(player, row, node, BLEND);
        // The step's own sub-action 37 has its flag 3 set (0x007A26E0, `CDataArrays::SetFlag(3, 1)` on the row's and the unarmed row's):
        // its duration is `L - L * 20 / 100` in integer milliseconds (0x007A44AE..0x007A44C7, 0x00694FE0), the clip's last fifth left
        // to the animation's own end. Vanilla's quick draw (1.133 s clip) ends its command 0.93 s in, Eluvian 2026-11-04.
        Some((paragon_core::game::performing::stance_step(seconds), row))
    };
    match step {
        paragon_core::game::performing::StanceStep::Clip(row) => {
            let (seconds, _) = play(performer, player, transitions, row)?;
            // The hands follow the clip's events (`move_weapons`): each raises its own byte, and the figure hangs by them.
            performer.drawing = Some((now, row, 0));
            Some(seconds)
        }
        paragon_core::game::performing::StanceStep::Hands { unarmed } => {
            // 0x007A28E8: both hands' bytes change at once, and no weapon is moved (`SetWeaponsDrawn(.., 0)`).
            if let Some(o) = world.get_mut(object) {
                paragon_core::world::creature::set_weapons_drawn(
                    o,
                    drawn,
                    paragon_core::world::creature::DrawnHand::Both,
                );
            }
            match unarmed {
                Some(row) => play(performer, player, transitions, row).map(|(seconds, _)| seconds),
                None => {
                    // 0x007A296D: `SetCombatTrees(!drawn)`.
                    performer.stance_wanted = drawn;
                    None
                }
            }
        }
    }
}

/// `CSSubActionHandler::SetWeaponState` (0x007A4F90) with its overlay set, as `Drive` (0x007A8C20) calls it on its first run: a
/// `mode` of 0 does nothing, 2 sheathes, any other draws. With the weapons already as asked: nothing where the movement
/// controller's combat flag (`CCCreature` +0xB29, +0xF9 of the controller at +0xA30: `stance_wanted`) already is, nothing where the
/// creature has a weapon set (`CCCombatData` +0x1C, not `s_weaponSetNone`, -1), else the combat trees follow (`SetCombatTrees`
/// 0x006A7F30). With them not as asked, the overlay: row 108 or 109 on the upper body at a 3.0 blend, no command, the
/// weapons moving at its events; with no such clip the combat trees change at once.
pub(crate) fn set_weapon_state(
    world: &mut paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    object: u32,
    mode: i32,
    now: f32,
) {
    // 0x007A4FBD: a mode of 0 returns; 0x007A4FC8: 2 sheathes.
    let Some(wanted) = paragon_core::game::performing::weapon_state_wanted(mode) else {
        return;
    };
    let Some(o) = world.get(object) else {
        return;
    };
    if paragon_core::world::creature::weapons_drawn(o) != wanted {
        // The overlay path: the clip of row 108 or 109 where the creature has one (`HasAnimation`, 0x007A5002), played over the legs
        // unless `PlayOverlayAnimation` declines (`play_overlay`); the combat trees by `overlay_path_trees` (0x007A5002,
        // 0x007A502E, 0x007A5036). A declined overlay changes nothing.
        let in_combat = o.state.get("combat_state").copied().unwrap_or(0) == 1;
        let has_clip = performer
            .clips
            .contains_key(&paragon_core::game::performing::overlay_row(wanted));
        // The `PlayOverlayAnimation` call (0x007A5013, 3.0 blend, not forced) is the clip's play.
        if has_clip {
            play_overlay_animation(world, performer, player, object, wanted, now);
        }
        if let Some(on) = paragon_core::game::performing::overlay_path_trees(has_clip, in_combat, wanted) {
            performer.stance_wanted = on;
        }
        return;
    }
    // 0x007A4F90: `CCCombatData::s_weaponSetNone` is a record of -1 (0x00AD2F73's initialiser).
    let has_weapon_set = o
        .state
        .get(paragon_core::world::creature::WEAPON_RECORD)
        .copied()
        .unwrap_or(-1)
        != -1;
    if let Some(on) = paragon_core::game::performing::as_asked_trees(performer.stance_wanted, wanted, has_weapon_set) {
        performer.stance_wanted = on;
    }
}

/// `CCObject::PlayOverlayAnimation` (0x00696B50) of the draw or sheathe row at a 3.0 blend, not forced: played only where the
/// weapons are not as asked, the creature has the clip, an override or additive one, and its own layer has no weight yet
/// (0x00696B99; the other row's clip does not matter). Whether the clip was played.
pub(super) fn play_overlay_animation(
    world: &paragon_core::world::World,
    performer: &mut Performer,
    player: &mut AnimationPlayer,
    object: u32,
    drawn: bool,
    now: f32,
) -> bool {
    let Some(was) = world.get(object).map(paragon_core::world::creature::weapons_drawn) else {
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

/// The events of a draw or sheathing clip under way, raised as the clip reaches them (`CCCreature::OnEquipAnimationEvent`
/// 0x006AAC00 -> `HandleEquipAnimationEvent` 0x006A64B0): each sets its own hand's drawn byte (`paragon_core::world::creature::equip_animation_event`;
/// the left hand's EquipL comes before the right's EquipR in a sword and shield's draw, the right's UnequipR first in its
/// sheathe), and `hang_weapons` hangs the models by the bytes.
pub(super) fn move_weapons(mut world: ResMut<ScriptWorld>, mut creatures: Query<(&ScriptObject, &mut Performer)>) {
    let now = creature_clock(&world);
    for (&ScriptObject(object), mut performer) in &mut creatures {
        let Some((began, row, mut fired)) = performer.drawing else {
            continue;
        };
        let length = performer.clips.get(&row).map_or(0.0, |c| c.1);
        let seen = now - began;
        let events = performer.events.get(&row).cloned().unwrap_or_default();
        let due = paragon_core::game::performing::events_due(&events, fired, seen);
        fired += due.len();
        if let Some(o) = world.0.get_mut(object) {
            for &(_, id) in due {
                paragon_core::world::creature::equip_animation_event(o, id);
            }
        }
        performer.drawing = (seen < length).then_some((began, row, fired));
        // The moving draw's or sheathe's overlay over: `CCCreature::FadeOutFinishedAnimation` (0x006AA8F0) turns the combat
        // trees off for the sheathe's 109 alone, out of combat with the weapons sheathed.
        if performer.drawing.is_none() {
            let (state, unsheathed) = world.0.get(object).map_or((0, false), |o| {
                (
                    o.state.get("combat_state").copied().unwrap_or(0),
                    paragon_core::world::creature::weapons_drawn(o),
                )
            });
            if paragon_core::game::performing::finished_animation_ends_stance(row, state, unsheathed) {
                performer.stance_wanted = false;
            }
        }
    }
}

/// A creature's weapon models hung by its hands' drawn bytes (`CCCombatData` +0x08 and +0x09): each model on its drawn node when its
/// hand's byte is set, else on its sheathed one (`HandleEquipAnimationEvent`'s `AttachWeaponPart` 0x006A1350, which every change of a byte
/// but the no-clip sheathing's goes with). The bytes change at the events of a draw or sheathing clip (`move_weapons`), at
/// an equip (`refresh_wielded_weapons`) and at the creature's load, so a figure built or redrawn is hung by them too. A cut
/// that acts the creature hangs them itself (cutscene.rs `drive_weapons`) and by the bytes when it lets go.
pub(super) fn hang_weapons(
    world: Res<ScriptWorld>,
    mut commands: Commands,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    weapons: crate::creature::figure::Figured<&crate::world::level::Weapons>,
) {
    for (entity, &ScriptObject(object), mut performer, acting) in &mut creatures {
        let Some(o) = world.0.get(object) else { continue };
        let drawn = (
            paragon_core::world::creature::hand_drawn(o, true),
            paragon_core::world::creature::hand_drawn(o, false),
        );
        if drawn == performer.hung {
            continue;
        }
        performer.hung = drawn;
        for w in weapons.of(entity).iter().flat_map(|w| &w.0).filter(|_| !acting) {
            let (node, at) = if w.of_hands(drawn) {
                w.drawn.unwrap_or(w.sheathed)
            } else {
                w.sheathed
            };
            commands.entity(w.holder).insert((ChildOf(node), at));
        }
    }
}

use paragon_core::game::performing::EVADE_V1;

/// The animations the scripts asked a creature to play over what it does (`PlayAdditiveAnimation`,
/// lib-agent-2 anim2-hits: the hit reaction, row 103, an override clip that keys only the body and
/// face bones it moves): played once on a node of its own (the transitions leave it be), weighed in
/// and out over the base clips.
pub(super) fn additive_animations(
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
                            paragon_core::world::creature::weapons_drawn(o),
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
pub(super) fn evade(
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
pub(super) fn deathblow(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
    talks: Option<Res<crate::conversation::dialogue::Talks>>,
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
pub(super) fn bound_to_cut(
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

/// The movement controller to idle at once, with no clip left: `MovementController::HardStop` 0x00A63AF0 (`SetState(0)`, then
/// `MovementAnimController::HardStop` 0x00A6BE10: `SetMode(1, 0)`, tree weights zeroed, leaf clips stopped). Here: the path
/// dropped, the motion idle, the start, stop or turn clip let go (`held`) and the clip's root motion ended: `SetMode(1, 0)`
/// enters idle, `OnEnterIdleMode` (0x00A6B6C0) calls `ClearTransition` (0x00A6B6ED), which resets the root motion
/// (`RootMotion::Reset` 0x00A65CF0, at 0x00A6A2D2) where its held clip is the controller's transition clip. A creature's death
/// does the same: `SEffectsHolder_OnDeath` (0x006B3620) calls `MovementController::HardStop` at 0x006B363B.
pub(crate) fn hard_stop(
    commands: &mut Commands,
    entity: Entity,
    performer: &mut Performer,
    walker: &mut crate::world::level::Walker,
) {
    stop_controller_hard(performer, walker);
    commands
        .entity(entity)
        .remove::<crate::creature::root_motion::RootMotion>();
}

/// `MovementController::SetState(0)` alone (0x00A63800): the controller idle with its target and speed zeroed, and the animation
/// controller told, which settles to its idle on its next update (`UpdateNoMotion` 0x00A6BCC0: a stop or turn clip held is
/// let go for the pause, a start not locked drops to a stop; `Walker::drop_walk`).
pub(crate) fn state_zero(performer: &mut Performer, walker: &mut crate::world::level::Walker) {
    performer.carrying.moving = false;
    walker.drop_walk();
}

/// [`hard_stop`] on the performer and walker alone (`MovementController::hard_stop`); the caller ends the clip's root motion
/// (`RootMotion` taken off). The path is dropped too: the exe's HardStop keeps it and the move sub-action sets the controller
/// moving again on its next run (`SetMoving`, 0x007A935F), where Paragon's walk system sets off from any path left at once.
pub(crate) fn stop_controller_hard(performer: &mut Performer, walker: &mut crate::world::level::Walker) {
    performer.carrying.moving = false;
    walker.clear_path();
    walker.hard_stop();
}

/// Whether a tree of the applied set, named without its `.anb`, has a node for the animation row.
fn tree_has(install: &daolib_sys::Index, tree: &str, row: i32) -> bool {
    install.anim_clip_in_tree(&format!("{tree}.anb"), row).is_some()
}

/// What the script world asked of a creature's animation set, in order: the trees its abilities hold, its wielded items's and
/// its weapon set's (`creature.tree_orders`, as `ApplyAnimationTree` 0x006B5B30 is called by `AddAbility`, `RemoveAbility`,
/// `OnItemEquipped` and `OnItemUnequipped`), the moves `UpdateWeaponTrees` 0x006A56B0 makes at a draw and a sheathe, and the blend
/// trees its switched-off modes lose at once (`creature.blend_tree_changes`, `paragon_core::game::combat::modal::BlendTreeChange`: kind 2,
/// `due_blend_tree_changes`). The set's effect is
/// `TreeSet::apply`, which also says when the removed tree was the playing clip's: that clip is played again (kind 2's tail,
/// `CCCreature::Play` at speed 1.0, blend -2.0), the same row if it loops, else the pause, by a [`PlayRow`] (the playing row is
/// `GetPlayingAnimation` 0x006956B0, AnimBase +0x13C, read at the head of kind 2: [`ClipSet::row`]).
///
/// A mode's change through the queue is a PlayAnimation command of the creature's own (`queue_blend_tree`, 0x0073D150), whose
/// tree order is carried out as it starts or ends (`paragon_core::game::performing::animation_tree_order`); a direct one, and an
/// ability's, is applied at once. A creature with no figure has nothing to show and its orders are dropped.
///
/// After each of `ApplyAnimationTree`'s orders with a name the figure's look-at begins its part clips again
/// (`LookAt::StartPartClips` 0x006C9EF0, CALL at 0x006B5CD8); `UpdateWeaponTrees`' moves are not that function's and begin none.
pub(super) fn apply_mode_trees(
    install: Option<Res<crate::world::level::Install>>,
    mut world: ResMut<ScriptWorld>,
    mut rows: MessageWriter<PlayRow>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        Option<&crate::world::level::ClipTree>,
        Option<&ClipSet>,
    )>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
) {
    use paragon_core::world::properties::TreeOrder;
    let mut drawn = std::collections::HashSet::new();
    for (entity, object, mut performer, tree, set) in &mut creatures {
        // The playing animation (AnimBase +0x13C, `GetPlayingAnimation` 0x006956B0) the trees' order replays.
        let playing = set.map(ClipSet::row);
        drawn.insert(object.0);
        let Some(o) = world.0.get_mut(object.0) else { continue };
        let mut orders = paragon_core::game::performing::due_tree_orders(o);
        orders.extend(
            paragon_core::game::performing::due_blend_tree_changes(o)
                .into_iter()
                .map(|(name, kind)| TreeOrder::Apply { kind, name }),
        );
        for order in orders {
            // The join of every kind at 0x006B5CCF; an empty name has skipped it (0x006B5B6F).
            let restart_look_at = matches!(&order, TreeOrder::Apply { name, .. }
                if paragon_core::animation::trees::apply_animation_tree_restarts_look_at(name));
            let replay = match (order, install.as_deref(), tree) {
                (TreeOrder::Apply { kind, name }, Some(install), Some(tree)) => {
                    apply_tree(&install.0, tree, &mut performer, playing, kind, &name)
                }
                (TreeOrder::Apply { kind, name }, ..) => {
                    performer.clips.arrange(|t| _ = t.apply(kind, &name, None), |_, _| None);
                    None
                }
                (TreeOrder::WeaponTrees { equip }, Some(install), Some(tree)) => {
                    let data = InstallData::new(&install.0, None);
                    let appearance = paragon_core::animation::trees::AppearanceTrees::of(&data, tree.appearance);
                    let wield = paragon_core::animation::trees::wield_trees_of(&world.0, &data, object.0);
                    performer.clips.arrange(
                        |t| t.update_weapon_trees(equip, &appearance, &wield),
                        |set, row| tree_file(&install.0, tree, set, row),
                    );
                    None
                }
                (TreeOrder::WeaponTrees { .. }, ..) => None,
            };
            if let Some(row) = replay {
                rows.write(PlayRow { object: object.0, row });
            }
            if restart_look_at {
                for (of, mut look) in &mut figures {
                    if of.0 == entity {
                        look.start_part_clips(); // StartPartClips CALL 0x006C9EF0 at 0x006B5CD8
                    }
                }
            }
        }
    }
    paragon_core::game::performing::drop_undrawn_blend_trees(&mut world.0, &drawn);
}

/// `ApplyAnimationTree`'s kind and name applied to the performer's set, the row to play again.
fn apply_tree(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &mut Performer,
    row: Option<i32>,
    kind: i32,
    name: &str,
) -> Option<i32> {
    let data = InstallData::new(install, None);
    let has = |tree: &str, row: i32| tree_has(install, tree, row);
    let playing = row.map(|row| paragon_core::animation::trees::Playing {
        row,
        loops: row_loops(&data, row),
        has: &has,
    });
    let mut replay = None;
    performer.clips.arrange(
        |t| replay = t.apply(kind, name, playing),
        |set, row| tree_file(install, tree, set, row),
    );
    replay
}

/// A creature made active with an animation (SetObjectActive's nAnimation: the wisps' 1, the rage demon's 648 by
/// WR_SetObjectActive where apr_base BHasAppearAnim says so) plays its clip at once, as the engine's slot 44 does with an
/// instant blend (0x006618B0; DAOLib PARTY.md:16). The script world has queued the static Wait that holds the creature for
/// 80 % of the clip, and a Wait plays nothing over it.
pub(super) fn appear_clips(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    if world.0.appear_clips.is_empty() {
        return;
    }
    let asked = std::mem::take(&mut world.0.appear_clips);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Some(&(_, row)) = asked.iter().rev().find(|(o, _)| *o == object.0) else {
            continue;
        };
        if let Some((node, length)) = load_row(
            &install.0,
            &mut graphs,
            &mut clip_assets,
            graph,
            rest,
            tree,
            &mut performer,
            row,
        ) {
            transitions.play(&mut player, row, node, Duration::ZERO);
            debug!("object {} appears: row {row} ({length:.2} s)", object.0);
        }
    }
}

/// A row of the animation tables played on a creature outside its commands, through its slot 44 (0x006AA7E0, then
/// 0x0069B3D0) as a conversation's line with no cut asks it: ShowLine (0x0068E250, at 0x0068E973) plays the line's
/// ConversationLineAnimation at speed 1.0 with the blend code -2.0, a fade over a fifth of the clip's length, and the reply
/// taken after a line marked RevertAnim (0x0068D8F0, at 0x0068D98C) plays row 1, the pause, the same way (lib-agent-2,
/// DAOLib dev/ANIMATION.md, "Conversation gestures on a line with no cut"). No command is queued: nothing ends it but
/// the next clip. The same clip again does nothing.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRow {
    pub object: u32,
    pub row: i32,
}

/// A row played with the blend code -1.0, the weight jumping to the clip at once (`CCCreature::Play` with blend -1.0,
/// DAOLib dev/ANIMATION.md, "The blend"): the pause `BeginConversation` (0x006913E0) gives its owner. Otherwise as [`PlayRow`].
#[derive(Message, Clone, Copy, Debug)]
pub struct PlayRowNow {
    pub object: u32,
    pub row: i32,
}

/// The current animation played again after `SetCombatTrees` (0x006A7F30 at 0x006A8301: `Play(anim, 1.0, 2.5, 1)`): as [`PlayRow`]
/// with the blend rate [`paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND`] in place of the fifth-of-the-clip code.
#[derive(Message, Clone, Copy, Debug)]
pub struct ReplayRow {
    pub object: u32,
    pub row: i32,
}

use paragon_core::game::performing::{row_loops, row_transition};

/// The row a creature is placed in as its next animation (`ChooseAmbientIdle` 0x006A26D0's `SetNextAnimation`): played at
/// once by [`start_rows`] when its performer is there.
#[derive(Component, Clone, Copy, Debug)]
pub struct StartRow(pub i32);

/// Each placed creature's [`StartRow`] asked of [`play_rows`] once its clips are in, the weight at the clip at once.
pub(super) fn start_rows(
    mut commands: Commands,
    placed: Query<(Entity, &ScriptObject, &StartRow), With<Performer>>,
    mut rows: MessageWriter<PlayRowNow>,
) {
    for (entity, object, row) in &placed {
        rows.write(PlayRowNow {
            object: object.0,
            row: row.0,
        });
        commands.entity(entity).remove::<StartRow>();
    }
}

/// The idle row a pooled creature's reset plays (`ResetPooledCreature`'s `Play(1, 1.0, -1.0, 1)`, 0x006ABA30:
/// `paragon_core::world::World::idle_plays`), asked of [`play_rows`] at the blend code -1.0 as [`PlayRowNow`].
pub(super) fn idle_plays(mut world: ResMut<ScriptWorld>, mut rows: MessageWriter<PlayRowNow>) {
    if world.0.idle_plays.is_empty() {
        return;
    }
    for object in std::mem::take(&mut world.0.idle_plays) {
        rows.write(PlayRowNow { object, row: 1 });
    }
}

/// The pause a jump to a location plays (`CSSubActionHandler::JumpToLocation` 0x007A4100's `Play(1, 1.0, -2.0, 1)` at
/// 0x007A41F5: `paragon_core::world::World::pause_plays`), asked of [`play_rows`] at the fifth of the clip as [`PlayRow`].
pub(super) fn pause_plays(mut world: ResMut<ScriptWorld>, mut rows: MessageWriter<PlayRow>) {
    if world.0.pause_plays.is_empty() {
        return;
    }
    for object in std::mem::take(&mut world.0.pause_plays) {
        rows.write(PlayRow {
            object,
            row: paragon_core::game::performing::PAUSE_ROW,
        });
    }
}

/// A creature made a statue (`CCCreature::SetIsStatue` 0x0069F4A0): its clips stand paused at speed 0 until it is made a
/// creature again.
#[derive(Component, Clone, Copy, Debug)]
pub struct Statue;

/// The statue changes `SetIsStatue` (0x0069F4A0) queued (`paragon_core::world::World::statues`): a new statue's next animation
/// (`GetNextAnimation` 0x00695700, AnimBase +0x140, nothing for 0) played again from its start, as slot 0xB0's
/// `Play(anim, 1.0, -2.0, 1)` at 0x0069F4F1 does ([`PlayRow`]'s fifth of the clip), and the creature marked [`Statue`] for
/// [`freeze_statues`]; a creature made one again unpaused (slot 0x4C at 0x0069F515) at speed 1 (slot 0x58 at 0x0069F524).
pub(super) fn statues(
    mut world: ResMut<ScriptWorld>,
    mut commands: Commands,
    mut rows: MessageWriter<PlayRow>,
    mut creatures: Query<(Entity, &ScriptObject, &ClipSet, &mut AnimationPlayer)>,
) {
    if world.0.statues.is_empty() {
        return;
    }
    for (object, statue) in std::mem::take(&mut world.0.statues) {
        let Some((entity, _, set, mut player)) = creatures.iter_mut().find(|c| c.1.0 == object) else {
            continue;
        };
        if statue {
            if let Some(row) = set
                .next_animation()
                .filter(|&row| row != crate::creature::clipset::MOVEMENT_ANIMATION)
            {
                rows.write(PlayRow { object, row }); // CALL [slot 0xB0] at 0x0069F4F1
            }
            commands.entity(entity).insert(Statue);
        } else {
            player.resume_all(); // SetAnimationPaused(false), 0x0069F515
            for (_, active) in player.playing_animations_mut() {
                active.set_speed(1.0); // SetAnimationSpeed(1.0), 0x0069F524
            }
            commands.entity(entity).remove::<Statue>();
        }
    }
}

/// A new statue's clips, its replay among them, paused (slot 0x4C at 0x0069F4C9) at speed 0 (slot 0x58 at 0x0069F500), after
/// the replay's play.
pub(super) fn freeze_statues(mut statues: Query<&mut AnimationPlayer, Added<Statue>>) {
    for mut player in &mut statues {
        player.pause_all();
        for (_, active) in player.playing_animations_mut() {
            active.set_speed(0.0);
        }
    }
}

/// The row `CCObject::ReplayEffectAnimation` (0x006964D0) plays on an object whose effects were resumed
/// (`World::effect_animation_replays`, `CCObject::ResumeEffects` 0x006978F0, CALL at 0x00697904): `vfunction45(row, 1.0, -1.0)`
/// then `SetNextAnimation`, asked of [`play_rows`] at the blend code -1.0 as [`PlayRowNow`].
pub(super) fn effect_animation_replays(mut world: ResMut<ScriptWorld>, mut rows: MessageWriter<PlayRowNow>) {
    if world.0.effect_animation_replays.is_empty() {
        return;
    }
    for (object, row) in std::mem::take(&mut world.0.effect_animation_replays) {
        rows.write(PlayRowNow { object, row });
    }
}

/// The rows asked by `PlayRow` played, and a one-shot of them, done, handed to its TransitionTo as the animation set's Done
/// does (0x00696C50, at 3.0: `TRANSITION_BLEND`): a gesture back to the pause, an enter clip on to its loop (800 to 802).
/// A row loops by its Type bit 0 (`row_loops`), any other is a one-shot.
pub(super) fn play_rows(
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut asked: MessageReader<PlayRow>,
    mut asked_now: MessageReader<PlayRowNow>,
    mut replayed: MessageReader<ReplayRow>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
) {
    // Each ask with the blend code it plays at: the fifth of the clip, the jump (-1.0), or `SetCombatTrees`' replay rate.
    let mut asked: Vec<(PlayRow, f32)> = asked
        .read()
        .map(|a| (*a, paragon_core::game::performing::BLEND_CODE_FIFTH))
        .collect();
    asked.extend(asked_now.read().map(|a| {
        (
            PlayRow {
                object: a.object,
                row: a.row,
            },
            -1.0,
        )
    }));
    asked.extend(replayed.read().map(|a| {
        (
            PlayRow {
                object: a.object,
                row: a.row,
            },
            paragon_core::game::performing::COMBAT_TREES_REPLAY_BLEND,
        )
    }));
    let data = InstallData::new(&install.0, None);
    for (object, mut performer, mut player, mut transitions, graph, rest, tree) in &mut creatures {
        let Some((row, code)) = asked
            .iter()
            .rev()
            .find(|a| a.0.object == object.0)
            .map(|a| (a.0.row, a.1))
        else {
            continue;
        };
        let pause_length = || {
            install
                .0
                .anim_clip(tree.appearance, tree.gender, 1)
                .and_then(|f| crate::creature::anim::read_clip(&install.0, &f).ok())
                .map_or(0.0, |c| c.length)
        };
        let pause_node = performer.pause;
        let mut load = |performer: &mut Performer, r: i32| {
            if r == 1 {
                Some((pause_node, pause_length()))
            } else {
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
            }
        };
        // The creature's clips for the row asked, its replacement where it has none (`CCObject::Play` 0x0069B3D0 over
        // `HasAnimation`), and the chain of lengths its step (`AnimationStepLength`) sums where the fade is a code.
        let own = load(&mut performer, row);
        let replacement = if own.is_none() {
            let r = paragon_core::animation::rows::get_anim_replacement(&data, row & 0xffff);
            load(&mut performer, r).map(|c| (r, c))
        } else {
            None
        };
        let lengths = if code == -1.0 {
            std::collections::HashMap::new()
        } else {
            paragon_core::game::performing::death_chain_lengths(&data, row, |r| load(&mut performer, r).map(|c| c.1))
        };
        let events = |r: i32, id: i32| {
            row_file(&install.0, tree, &performer, r).and_then(|(file, _)| clip_event_ms(&install.0, &file, id as u32))
        };
        let killer = paragon_core::game::effects::death::killer_rows(&world.0, object.0);
        let step_ms = |r: i32| {
            paragon_core::animation::animation_step_length(
                &paragon_core::animation::StepRows {
                    length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
                    has_node: &|r| lengths.contains_key(&r),
                    loops: &|r| row_loops(&data, r),
                    transition_to: &|r| row_transition(&data, r),
                    event_ms: &events,
                    killer,
                },
                r,
            )
        };
        // The code -2.0 fades over a fifth of the step; -1.0 is the weight jumping at once (`CCCreature::Play`).
        let blend_code = code;
        let has = |r: i32| (r == row && own.is_some()) || replacement.is_some_and(|(alt, _)| r == alt);
        let Some(played) = paragon_core::animation::play::play(
            &mut world.0,
            &data,
            object.0,
            row,
            1.0,
            blend_code,
            &paragon_core::animation::play::Animation {
                base: true,
                has: &has,
                step_ms: &step_ms,
            },
        ) else {
            continue;
        };
        let (shown, (node, length)) = match (own, replacement) {
            (Some(c), _) if played.row == row => (row, c),
            (_, Some((r, c))) => (r, c),
            _ => continue,
        };
        if transitions.main() == Some(node) {
            continue;
        }
        // The blend is a rate per second (1000 over the fade's milliseconds), a negative one the jump.
        let blend = if played.blend > 0.0 {
            Duration::from_secs_f32(1.0 / played.blend)
        } else {
            Duration::ZERO
        };
        let one_shot = !row_loops(&data, shown);
        let playing = transitions.play(&mut player, shown, node, blend);
        if !one_shot {
            playing.repeat();
        } else {
            // The clip's TransitionTo when it is done (Done, 0x00696C50), and on from a one-shot of its own: a gesture
            // back to the pause, an enter clip on to its loop (800 to 802).
            let pause = performer.pause;
            transitions.follow(
                shown,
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
                        &mut performer,
                        r,
                    )
                    .map(|c| c.0)
                },
            );
        }
        if let Some(active) = player.animation_mut(node) {
            active.set_speed(played.speed);
        }
        debug!("object {} plays row {shown} ({length:.2} s)", object.0);
    }
}

/// The animation requests queued on creatures (`CCObject::Play` of a row whose Type has bit 2) as `CCObject::UpdateMovement`
/// (0x00697C90) runs them: a request not yet started is played on the creature's base at its speed and weight 1.0 (the base's
/// slot 0x58), a held one's end taken off it (slot 0x60), only while the creature is active and its playing animation is not 0
/// (`paragon_core::animation::play::Requests::update_movement`; none with no [`ClipSet`]).
pub(super) fn animation_requests(
    time: Res<Time>,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        Option<&ClipSet>,
    )>,
) {
    if world.0.animation_requests.is_empty() {
        return;
    }
    for (object, mut performer, mut player, graph, rest, tree, set) in &mut creatures {
        let active = world.0.get(object.0).is_some_and(|o| o.active);
        let Some(requests) = world.0.animation_requests.get_mut(&object.0) else {
            continue;
        };
        // GetPlayingAnimation 0x006956B0: the recorded +0x13C, 0 without a base.
        let playing = paragon_core::animation::play::get_playing_animation(set.map(ClipSet::row));
        for step in requests.update_movement(active, Some(playing), time.delta_secs()) {
            match step {
                paragon_core::animation::play::RequestStep::Start { row, speed } => {
                    let Some((node, _)) = load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    ) else {
                        continue;
                    };
                    let playing = player.play(node);
                    playing.set_speed(speed).set_weight(1.0);
                    if row_loops(&InstallData::new(&install.0, None), row) {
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

/// The engine's idle twitch (lib-agent-2, animidle 1.2: `CCCreature::UpdateIdleTwitch`, 0x006AB6E0): a creature out of
/// combat, in its pause (base animation row 1) with no current command, plays one of the twitches when its countdown has
/// run out.
///
/// The tests are the exe's, in its order (0x006AB708 to 0x006AB793): not in the combat state (0x006A2580), the pause
/// the base animation (0x006956B0 == 1), no current command (0x0073C600), and below AI level 2 a party member within 50 m
/// on the ground (0x006AB749: 0x00630120, squared 2500); the countdown (`paragon_core::animation::idle_twitch`,
/// `ResetTwitchCountdown` 0x006A59D0) then runs down by the frame's time, so what it keeps while the creature is busy is
/// not lost. The creature's own update (`CCCreature::Update`) must run: active, not held, in an AI level list. The pause is
/// the recorded row ([`ClipSet::row`]): a mover's is the movement controller's 0, a dead creature's its death's.
///
/// The countdown is rolled at the creature's load (`OnCreated` 0x006C2118, its initial offset), at every command's end
/// (`EndShared`, `World::twitch_resets`) and when it runs out, whatever else happens then (0x006AB8DC). When it runs out
/// and the creature has no active ability with a blend tree (0x0071A530), the weapons are first brought to the area's
/// WeaponsDrawn (0x006A8580(0, 0), read 2026-10-23: a Sheathing queued at the back, a draw (int 0 = 1) where WeaponsDrawn
/// says so, else the toggle (2), with no delay, and no twitch follows); a creature with a weapon drawn (0x007C34C0) stays;
/// else the commands `paragon_core::animation::idle_twitch::queued_commands` gives are queued at the back, a PlayAnimation 111
/// while the combat trees are on and the twitch itself, which then runs as any PlayAnimation does. `rand()` is the C
/// runtime's (`Randoms::crt_rand`), a stream of its own.
pub(super) fn idle_twitch(
    time: Res<Time>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    pass: Res<super::world_pass::PassCreature>,
    mut creatures: Query<(&ScriptObject, &mut Performer, &ClipSet)>,
) {
    let frame_ms = paragon_core::ai::ai_slice::ms_of(time.delta_secs());
    let party = paragon_core::animation::idle_twitch::Party {
        controlled: paragon_core::game::party::selection::controlled(&world.0),
        mode: world.0.interface.game_mode,
    };
    // The creature's command ends since its last turn (`EndShared` rolls the countdown again at once).
    let ended = world.0.twitch_resets.contains(&pass.id);
    world.0.twitch_resets.retain(|o| *o != pass.id);
    let data = InstallData::new(&install.0, None);
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((object, mut performer, transitions)) = item else {
            continue;
        };
        // The update's `ObjectTimer` milliseconds (0x006BE58D): a creature sliced out of frames is given them at its turn.
        let elapsed_ms = world.0.update_ms(object.0, frame_ms) as i32;
        let frame = paragon_core::animation::idle_twitch::Frame {
            elapsed_ms,
            playing: Some(transitions.row()), // the recorded +0x13C, 0x006956B8
            combat_trees: performer.clips.combat_trees(),
            command_ended: ended,
        };
        paragon_core::animation::idle_twitch::update(
            &mut world.0,
            object.0,
            &party,
            &frame,
            &mut performer.twitch_ms,
            &data,
        );
    }
}

/// A stance's idle, its move cycle at its rate, and the move's ground speed and its cycle's; and
/// its run's (#34; combat's is its run again, the combat trees having one cycle).
#[derive(Clone, Copy, Debug)]
pub struct Stance {
    pub pause: AnimationNodeIndex,
    pub walk: Option<(AnimationNodeIndex, f32)>,
    pub speed: f32,
    pub clip_speed: f32,
    pub run: Option<(AnimationNodeIndex, f32)>,
    pub run_speed: f32,
    pub run_clip_speed: f32,
}

impl Performer {
    pub fn new(pause: AnimationNodeIndex, clips: HashMap<i32, (AnimationNodeIndex, f32)>) -> Self {
        Self {
            pause,
            clips: ClipCache::new(clips),
            borrowed: None,
            borrowed_clips: HashMap::default(),
            walk: None,
            carrying: Default::default(),
            hung: (false, false),
            run: None,
            appearance_row: 0,
            exploring: None,
            fighting: None,
            stance_wanted: false,
            stance_known: false,
            twitch_ms: None,
            rng: 0x9E37_79B9,
            events: HashMap::default(),
            swing_events: HashMap::default(),
            cast_events: HashMap::default(),
            dual_wield: false,
            swing_pick: Default::default(),
            flinch: None,
            layers: None,
            kinds: Default::default(),
            upper: None,
            drawing: None,
            evade_for: None,
            arrows_away: Vec::new(),
            wield: 1,
            pose: None,
            blow: None,
        }
    }

    /// A figure drawn again (the hero's shape changed, `level::redraw_hero`): the new figure's clips, cycles, stances and
    /// their events taken, everything the creature is doing kept (its commands' state, its pose, its draw), which
    /// names animations by row. The clips playing on the old graph (the flinch, the upper body's, a stop handing back to the pause) are dropped with it.
    /// The new figure's appearance row is the controller's as `MovementController::SetAppearanceType` (0x00A63D10, from
    /// `CCCreature::BuildModel` 0x006BDC70) keeps it: answers whether it differs from the last built (a shape taken), for
    /// which the caller stops the controller hard ([`stop_controller_hard`]); a figure of the same row (other weapons in hand, a
    /// cut's clothes) walks on.
    pub fn refigure(
        &mut self,
        figure: Performer,
        file_of: impl Fn(&paragon_core::animation::trees::TreeSet, i32) -> Option<String>,
    ) -> bool {
        let changed = figure.appearance_row != self.appearance_row;
        self.appearance_row = figure.appearance_row;
        self.pause = figure.pause;
        // The trees' list is the creature's (its animation set outlives the model: `BuildModel` 0x006BDC70 loads a changed
        // appearance's trees in place, and the weapons' go through `RefreshWeaponStyleTrees` and `UpdateWeaponTrees`), so a figure
        // of the same appearance takes the clips and keeps the list; one of another appearance has its own.
        let (combat_trees, trees) = (self.clips.combat_trees(), self.clips.trees().clone());
        self.clips = figure.clips;
        self.clips.set_combat_flag(combat_trees);
        if !changed {
            self.clips.replace_trees(trees, file_of);
        }
        self.walk = figure.walk;
        self.run = figure.run;
        self.exploring = figure.exploring;
        self.fighting = figure.fighting;
        self.events = figure.events;
        self.swing_events = figure.swing_events;
        self.cast_events = figure.cast_events;
        self.dual_wield = figure.dual_wield;
        self.wield = figure.wield;
        self.layers = figure.layers;
        self.kinds = figure.kinds;
        self.flinch = None;
        self.upper = None;
        // The new figure's weapons hang sheathed: `hang_weapons` hangs them by the creature's hands again.
        self.hung = (false, false);
        changed
    }

    /// The next of a small generator (xorshift), for the picks the engine makes with rand().
    pub(super) fn random(&mut self) -> u32 {
        paragon_core::game::performing::xorshift(&mut self.rng)
    }

    /// The row of a swing's clip (`CombatAnimTable::PickAnimation` 0x00A3B0D0, the picker 0x00A3AFE0, lib-agent-2 anim2-hits): of the
    /// table's rows for the swing's merged result (`paragon_core::game::combat::attack::swing::swing_key`: 1 a hit, 3 a miss, 9 a backstab, or the forced
    /// result) and the hands that landed (`mask`: 1 the main hand's, 2 the off hand's, 3 both, and for every creature that does
    /// not dual wield, which takes the rows of either hand: [`CombatAnimTable::animations_for`]), at random, never the one it
    /// last swung for the same key (with more than two, nor the one before it). The pool is the table's, whatever clips the
    /// creature has: a row it has no clip for plays Attack v1 (`0x006A41A0`'s fallback to row 107, DAOLib dev/ANIMATION.md). An
    /// empty pool (a dual wielder's mask of 0 finds no row) answers the table's row 0's animation (0x00A3B0C6,
    /// `CombatAnimTable::no_rows_animation`), played as any row is. The draws are the C runtime's `rand()` (0x008E6A8E, called
    /// at 0x00A3B057 and 0x00A3B06E), the world's shared stream.
    pub(super) fn pick_swing(
        &mut self,
        table: &CombatAnimTable,
        result: i32,
        mask: u8,
        random: &mut paragon_core::random::Randoms,
    ) -> i32 {
        self.swing_pick
            .pick_non_repeating(table, result, mask, || random.crt_rand())
    }

    /// A move's cycle, where the creature is already moving (a move retargeted, a path found again): from a standstill
    /// the movement controller sets off (movement/walk.rs: a run's start clip, else the cycle), as the engine's anim
    /// controller does when its motion begins (`MovementAnimController::UpdateMotion` 0x00A6BD80, `EnterStart`
    /// 0x00A6AE30), whatever the command.
    pub(super) fn begin_move(
        &self,
        walker: &mut crate::world::level::Walker,
        player: &mut AnimationPlayer,
        transitions: &mut ClipSet,
    ) {
        if walker.motion != paragon_core::ai::movement::Motion::Moving {
            return;
        }
        if let Some((cycle, rate)) = self.cycle(walker.running)
            && transitions.main() != Some(cycle)
            && walker.held.is_none()
        {
            transitions
                .play_movement(player, cycle, MOVE_BLEND)
                .repeat()
                .set_speed(rate);
        }
    }

    /// Whether it fights (its combat trees and the movement controller's combat flag, +0xF9): no transition clips.
    pub fn in_combat(&self) -> bool {
        self.clips.combat_trees()
    }

    /// #34: the cycle a move plays, its run's where it runs and has one.
    pub(crate) fn cycle(&self, running: bool) -> Option<(AnimationNodeIndex, f32)> {
        if running { self.run.or(self.walk) } else { self.walk }
    }
}

/// The blend from one animation into the next: a play call's rate in weight a second, so a fade
/// lasts 1 / rate, and the commands' default rate is 2.5, 0.4 s (lib-agent-2, animfade: sub-action 37
/// at 0x007A4558). A .tbi's per-pair Bezier curve (`AnimBase` 0x00A5F350, core's `WeightTween::set_curve`)
/// never replaces it in the shipped game: the pairs are keyed by clip file names no readable tree holds
/// (DAOLib dev/ANIMATION.md, "The .tbi files"), so every fade is linear.
pub(super) const BLEND: Duration = Duration::from_millis(400);

/// A clip's TransitionTo when it is done (the animation set's Done handler, 0x00696C50): blend 3.0, 1/3 s. Seen in play
/// (Eluvian's animation.played): Aim 249 -> Aim Loop 242, Fire 243 -> Withdraw 248 -> Pause 1, Cast Direct 246 -> Cast
/// Direct end 290 -> Pause, the knockdown's 148 -> 151 -> 152 -> Pause, every one at 3.0 where the commands' own plays are
/// at 2.5.
pub(super) const TRANSITION_BLEND: Duration = Duration::from_nanos(333_333_333);

/// The movement tree's blend (rate 4.0, 0.25 s: animmove, MovementAnimController's [+0x50] = the float at 0x00ADEF1C), for its
/// cycles and the pause it goes back to. The controller sets it entering idle from the modes 2, 4, 8 and 0x10 (the byte table at
/// 0x00A6B700, read in the exe: 0 at those, 1 at the others; 0x00A6B6C0), entering a start from 1, 4, 8 and 0x10 (the table at
/// 0x00A6B750; 0x00A6B710), and entering motion from 1, 4 and 8 (`OnEnterMotionMode` 0x00A6A830: the compares at 0x00A6A865 to
/// 0x00A6A872 and the float's store at 0x00A6A87A); a play
/// through the pause from the tree's own weights is not a mode change.
pub(crate) const MOVE_BLEND: Duration = Duration::from_millis(250);

/// The LodManager's band pass (0x006184E0, tick 0x00619060; DAOLib dev/PARTY.md:529 on), every 1/3 s of game time
/// (0x00B03C10): each creature's 3-D distance from the camera's point to its model, where it is drawn (another area or no model counts
/// 1000; 0x006170F0), the point the area's layout keeps (`[area +0x658]+0x550`, 0x006170B0): in a cut the player's LOD position, not
/// a camera's (0x007D3A10, `Playing::lod_position`; the player has set the layout's +0x580, 0x007E3DFE, so nothing else writes it), and in play the explore camera's focus, not its eye (seen in play,
/// 2026-10-23, Eluvian's frame capture in the camp: in the tactical view Bodahn, 2 m from the hero and 19 m from the
/// eye, kept his level 0 models, and Shale, 13 m from the panned focus and 6 m from the hero, had his level 2 head;
/// its copy is the module update's, after the pass, so the pass reads the previous frame's focus: `ChunkOrigin`, ChunkManager::Update 0x005CA1B0), the band of it (`paragon_core::rendering::lod_band::band_of`: 10 and 29 m, a cutscene 19 and 39), stored on the
/// creature; a change runs UpdateAILevel at once (`set_band`), and the band is the level of detail its models are drawn
/// at (model_lod.rs). The distance (0x006170F0, read 2026-10-23) is x1.5 for a creature under 0.7 of a man's size and
/// x0.5 over 2, the size sqrt((2 PerSpace)^2 + Height^2) of its apr_base row (Height_F for a woman: CAppearance
/// 0x00748A40 and 0x007484A0, by the columns' hashes) over 1.8848; x1.2 for a dead creature that is not the party's.
/// In explore (game mode 0) a creature of LOD class 0, a party member (CCObject +0x240: 2 at construction, 0 when added
/// to the party, 0x00637560, or made a non-party follower, ForScript_AddNonPartyFollower 0x006342E0; 1 when removed,
/// 0x006377E0, or its appearance set, CCCreature::SetAppearance; the active party and the non-party followers taken for the
/// class 0 here), within
/// band 2's outer edge is band 0 whatever its distance (0x00618A90). A placeable is in the pass too (it is scene-controlled, `CCObject::SetSceneControlled` 0x00698E50, as its
/// model loads, `CCPlaceable::LoadModel` 0x00752600, and an inactive object leaves the list, `CCObject::SetActive`
/// 0x00698CD0): its distance is the same 3-D one to its model, a door's x0.5 (the placeable's BaseType +0x638 is 1,
/// 0x00617240), and the pass only shows or hides it (`paragon_core::world::objects::scene::shown_at`); the band an object is put in is used for a
/// creature alone here. Not modelled: the bands' cost cap.
pub(super) fn lod_bands(
    time: Res<Time>,
    real: Res<Time<Real>>,
    mut world: ResMut<ScriptWorld>,
    install: Res<crate::world::level::Install>,
    game_camera: Option<Res<crate::camera::GameCamera>>,
    cut: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    dialogue: Option<Res<crate::conversation::dialogue::Dialogue>>,
    lod_origin: Option<Res<crate::conversation::line_camera::LodOrigin>>,
    cameras: Query<&Transform, With<crate::render::render_path::PathCamera>>,
    figures: Query<(&ScriptObject, Option<&crate::world::level::ClipTree>, &Transform)>,
    mut timing: Local<(
        paragon_core::game::performing::LodManager,
        paragon_core::game::performing::ChunkOrigin,
    )>,
    mut sizes: Local<HashMap<(i32, i32), f32>>,
    mut doors: Local<HashMap<i32, bool>>,
    mut cut_seen: Local<Option<String>>,
    mut line_seen: Local<Option<(String, u32)>>,
    movies: Option<Res<crate::ui::video::Movies>>,
) {
    use paragon_core::game::performing::{Candidate, ChunkOrigin, PassContext};
    // `GameMode::Update` (0x00694640, 0x0069465D) runs `LodManager::Update` only when the mode's slot 0x44 says so; its
    // timer takes no time while it does not (it advances inside the update).
    let movie_playing = movies.as_ref().is_some_and(|m| m.playing());
    let mode = world.0.interface.game_mode;
    let focus = game_camera.as_ref().and_then(|c| c.eye_and_focus()).map(|(_, f)| f);
    let (manager, chunk_origin) = &mut *timing;
    // The pass's point is the ChunkManager's +0x550 as the previous frame's module update left it (`ChunkOrigin`): this
    // frame's camera has set the focus already (slot 0x58), the copy comes after the pass (CCModule::Update, last, below).
    // Before any copy the focus itself stands in.
    let origin = chunk_origin.point().glam().or(focus);
    let (dt, game_dt) = (real.delta_secs(), time.delta_secs());
    let cutscene = mode == GameMode::Cutscene;
    let cx = PassContext {
        explore: mode == GameMode::Explore,
        cutscene,
        dt,
        game_dt,
    };
    // The tick count `ClassifyDistancesTimed` reads (`GetTickCount` 0x00618F89): real milliseconds.
    let began_at = std::time::Instant::now();
    let mut clock = || began_at.elapsed().as_millis() as u64;
    // Each drawn creature's look and its model's place: where it is drawn, which a cut moves while the object's own
    // position stays where the cut found it (#345: Gorim, his object 10 m off at the conversation's start, drew his level
    // 2 armour in close shots).
    let shown: HashMap<u32, (Option<(i32, i32)>, Vec3)> = figures
        .iter()
        .map(|(o, tree, at)| (o.0, (tree.map(|t| (t.appearance, t.gender)), at.translation)))
        .collect();
    // `RebuildBands` over the list of scene-controlled objects (0x00618DC0): each creature's and placeable's `BandDistance`
    // from the point `eye` (`UpdateOrigin` 0x006170B0) and LOD class (+0x240, `Object::lod_class`: 0 for the party and the non-party
    // followers, 1 once removed from either or given an appearance, the constructor's 2 else).
    let mut gather = |w: &paragon_core::world::World, eye: Vec3| -> Vec<Candidate> {
        let mut list = Vec::new();
        // A placeable with no model drawn is not in the list (it is scene-controlled as its model loads), nor is an inactive
        // object, so the pass gives it no band and no AI level change while it is inactive.
        for id in paragon_core::world::objects::scene::scene_controlled_list(w, |id| shown.contains_key(&id)) {
            let Some(o) = w.get(id) else { continue };
            let creature = o.kind == paragon_core::world::state::object::ObjectType::Creature;
            let (look, model) = shown
                .get(&id)
                .map_or((None, None), |(look, at)| (*look, Some(at.core())));
            // The creature's size, of its appearance's row; the placeable's door, of its BaseType.
            let size = match look {
                Some((appearance, gender)) if creature => *sizes
                    .entry((appearance, gender))
                    .or_insert_with(|| crate::world::level::appearance_size(&install.0, appearance, gender)),
                _ => 0.0,
            };
            let door = !creature
                && *doors
                    .entry(o.appearance)
                    .or_insert_with(|| crate::movement::ground::is_door(&install.0, o.appearance));
            list.push(Candidate {
                id,
                distance: paragon_core::game::performing::band_distance(w, id, eye.core(), model, size, door),
                class: usize::try_from(o.lod_class).unwrap_or(0),
            });
        }
        list
    };
    // A due pass's point (`UpdateOrigin` 0x006170B0): the layout's, written below before each update; none, and no rebuild,
    // with no controlled creature's area or no layout point.
    let mut from_origin = |w: &paragon_core::world::World| {
        paragon_core::game::performing::update_origin(w).map(|eye| gather(w, eye.glam()))
    };
    'frame: {
        if !world.0.should_update_lod(movie_playing) {
            break 'frame;
        }
        // The objects `IsObjectInDialogOrCutscene` (0x005D5600) answers for, which the pass leaves as they are: in dialogue
        // mode with no conversation open the player's bound objects (with one open the answer is its participant list's alone,
        // `World::frozen`, which `World::is_participant` reads itself, 0x0068CC30); in a cutscene the player's bound objects
        // (`GameModeCutscene::HasActor`).
        let cut_bound = || {
            cut.as_ref()
                .and_then(|c| c.playing.as_ref())
                .map(|p| p.bound_objects())
                .unwrap_or_default()
        };
        world.0.scene_bound = match mode {
            GameMode::Dialog if dialogue.as_ref().is_some_and(|d| d.is_playing()) => Default::default(),
            GameMode::Dialog | GameMode::Cutscene => cut_bound().into_iter().collect(),
            _ => Default::default(),
        };
        // An activation, a party join or a mode's entry asks for the pass at once (the exe's timer set to -1).
        if std::mem::take(&mut world.0.band_pass_due) {
            manager.ask();
        }
        // A cut's start runs the pass at once from its own LOD origin, as it binds (0x007D3A10 at 0x007E3EE4, then
        // LodManager::Update with 1000 s), so its first frame isn't drawn at the bands the explore camera left.
        let cut_now = cut.as_ref().and_then(|c| c.playing.as_ref()).map(|p| p.name.as_str());
        let began = cut_now.is_some() && cut_now != cut_seen.as_deref();
        if cut_now != cut_seen.as_deref() {
            *cut_seen = cut_now.map(str::to_owned);
        }
        // A no-cut line's origin is the dialogue camera, placed for that line (`LodOrigin`); the line's first pass runs to
        // its end at once (ShowLine 0x0068E250), once the camera is placed for it.
        let line_origin = lod_origin
            .as_ref()
            .and_then(|o| o.0.as_ref())
            .filter(|_| mode == GameMode::Dialog && cut_now.is_none());
        let line_began =
            line_origin.is_some_and(|(file, line, _)| line_seen.as_ref().is_none_or(|s| s.0 != *file || s.1 != *line));
        if let Some((file, line, _)) = line_origin {
            if line_began {
                *line_seen = Some((file.clone(), *line));
            }
        } else {
            *line_seen = None;
        }
        let Ok(camera) = cameras.single() else { break 'frame };
        let eye = match (cut.as_ref().and_then(|c| c.playing.as_ref()), origin) {
            (Some(playing), _) => playing.lod_position(),
            (None, _) if line_origin.is_some() => line_origin.map_or(Vec3::ZERO, |(.., at)| *at),
            (None, Some(origin)) if !cutscene => origin,
            _ => crate::audio::mixer::to_game(camera.translation),
        };
        // The layout's +0x550 (`LodManager::UpdateOrigin` 0x006170B0 reads it): a conversation camera's place (0x0068D4B0) or a
        // cutscene's LOD position (0x007D3A10), else the focus the module's update copied (`ChunkManager::Update` 0x005CA1B0).
        // `IsObjectNearCameraFocus` (0x007C4AE0) reads it from `World::layout_origin`.
        world.0.layout_origin = Some(eye.core());
        // The frame's own call, then the cut's and the line's with a thousand seconds (always due).
        manager.update(&mut world.0, game_dt, cx, &mut from_origin, 0, &mut clock);
        if began || line_began {
            manager.update(&mut world.0, 1000.0, cx, &mut from_origin, 0, &mut clock);
        }
    }
    // `CCModule::Update` (0x006946D0), last: `ChunkManager::Update` 0x005CA1B0 copies the focus the camera set into the
    // origin, in explore and combat (a conversation's camera and a cut's LOD position are written by their own, and the
    // controller's focus is unchanged then), whatever the gate above said. A jump of the viewer in explore forces one pass
    // from the new point, its classification under a 1 ms budget (see `ChunkOrigin::copy_focus`).
    if matches!(mode, GameMode::Explore | GameMode::Combat)
        && let Some(f) = focus
        && {
            let jumped = chunk_origin.copy_focus(f.core(), mode == GameMode::Explore);
            world.0.layout_origin = chunk_origin.point();
            jumped
        }
    {
        manager.update(
            &mut world.0,
            1000.0,
            cx,
            &mut from_origin,
            ChunkOrigin::JUMP_BUDGET_MS,
            &mut clock,
        );
    }
}

/// The fades of the scene's objects each frame (`CCObject::UpdateFade` 0x00695A90, from the client AI master's update, paused
/// or not): an object the band pass hid leaves the scene when its half second is over. The render clock's, not the
/// game's (`paragon_core::world::objects::scene::tick_scene`).
pub(super) fn scene_fades(time: Res<Time>, real: Res<Time<Real>>, mut world: ResMut<ScriptWorld>) {
    paragon_core::world::objects::scene::tick_scene(&mut world.0, real.delta_secs(), time.delta_secs());
}

/// PARAGON_ANIM_TRACE: each creature's main clip as it changes, by its anim_base row, in the log ("anim <t> s: object <id>
/// <tag> row <row>, <length> s"), the line Eluvian's animation.played (Eluvian #165) gives of the game, so the two timelines
/// of a fight can be diffed. One observer, so no play call is touched: the clip found back by the Performer's row table.
pub(super) fn trace_clips(
    time: Res<Time>,
    world: Res<ScriptWorld>,
    mut last: Local<HashMap<Entity, AnimationNodeIndex>>,
    creatures: Query<(Entity, &ScriptObject, &Performer, &ClipSet)>,
) {
    for (entity, object, performer, transitions) in &creatures {
        let Some(main) = transitions.main() else {
            continue;
        };
        if last.insert(entity, main) == Some(main) {
            continue;
        }
        let row = if main == performer.pause {
            Some((1, 0.0))
        } else {
            performer
                .clips
                .iter()
                .find(|(_, (node, _))| *node == main)
                .map(|(row, (_, length))| (*row, *length))
        };
        let tag = world.0.get(object.0).map_or("", |o| o.tag.as_str());
        match row {
            Some((row, length)) => info!(
                "anim {:.2} s: object {} {tag} row {row}, {length:.2} s",
                time.elapsed_secs(),
                object.0
            ),
            None => info!(
                "anim {:.2} s: object {} {tag} a clip of no row (walk, run or a cut's)",
                time.elapsed_secs(),
                object.0
            ),
        }
    }
}

/// Each creature's place and facing into the script world, as it moves (GetPosition, GetLocation,
/// the nearest objects); first, a creature a script placed or turned (SetPosition, SetFacing, ...:
/// the world's `placed`) is moved there, so the script's place is not lost to the drawn one (#22:
/// Mouse's human form set where the mouse is, bhm600cr_mouse's EVENT_TYPE_DIALOGUE). A creature a cut is playing
/// keeps its own place: the cut drives its model's place, not the object's (0x007CF450 sets the model's, not the
/// object's +0x120; DAOLib dev/CUTSCENES.md, "The actors"), so a script asks it where it was bound or where a script
/// put it, and the cut's release (0x007E10A0) can tell a creature a script moved from one it did not.
pub(super) fn places_to_world(
    mut world: ResMut<ScriptWorld>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Transform,
        Option<&mut crate::world::level::Walker>,
        Has<crate::conversation::cutscene::Acting>,
    )>,
    (parents, hooks, named, roots): (
        Query<&ChildOf>,
        Query<(Entity, &crate::creature::model_parts::CrustHook, &GlobalTransform)>,
        Query<(Entity, &NamedNode, &GlobalTransform)>,
        Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    ),
) {
    let to_level = roots
        .single()
        .map_or(bevy::math::Affine3A::IDENTITY, |r| r.affine().inverse());
    // The nodes read below, each given to the object whose model holds it: from the nodes up, not down every node of
    // every model each frame (#333).
    let mut nodes: HashMap<Entity, ModelPlaces> = HashMap::default();
    let owner = |node: Entity| {
        std::iter::successors(Some(node), |e| parents.get(*e).ok().map(ChildOf::parent))
            .find(|e| creatures.contains(*e))
    };
    for (node, hook, global) in &hooks {
        if let Some(object) = owner(node) {
            let at = to_level.transform_point3(global.translation());
            let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
            nodes
                .entry(object)
                .or_default()
                .crust
                .push((i32::from(hook.0), at, turn));
        }
    }
    for (node, name, global) in &named {
        if let Some(object) = owner(node) {
            let places = nodes.entry(object).or_default();
            if matches!(name, NamedNode::Root) {
                let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                places
                    .root
                    .get_or_insert((to_level.transform_point3(global.translation()), turn));
                continue;
            }
            let at = to_level.transform_point3(global.translation());
            match name {
                NamedNode::Head => _ = places.head.get_or_insert(at),
                NamedNode::Prop01 => {
                    let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                    places.prop01.get_or_insert((at, turn));
                }
                NamedNode::Root => continue,
            }
        }
    }
    let placed = std::mem::take(&mut world.0.placed);
    for (entity, object, mut at, walker, acting) in &mut creatures {
        let Some(o) = world.0.get_mut(object.0) else { continue };
        if placed.contains(&object.0) {
            // Its effects' emitters leave no streak along the move (SetPlaceTeleport 0x00547940).
            teleports.write(crate::render::vfx::PlaceTeleport(entity));
            at.translation = o.position.glam();
            at.rotation = Quat::from_rotation_z(o.facing().to_radians());
            if let Some(mut walker) = walker {
                walker.orientation = o.orientation;
            }
            continue;
        }
        if !acting {
            o.position = at.translation.core();
            // The creature's orientation vector (+0x130) is what its movement controller's update leaves in the frame
            // (`MovementController::Update` 0x00A644E0 turns the frame's copy, `CCObject::SetOrientation` 0x00694CE0 writes it
            // back): the walker's vector as it is, not the bearing of the drawn turn made a vector again.
            match walker.as_deref() {
                Some(walker) => o.orientation = walker.orientation,
                None => o.set_facing(at.rotation.to_euler(EulerRot::ZYX).0.to_degrees()),
            }
        }
        let ModelPlaces {
            mut crust,
            head,
            prop01,
            root,
        } = nodes.remove(&entity).unwrap_or_default();
        o.creature.root_node = root.map(|(at, turn)| (at.core(), turn.core()));
        // Its model's crust nodes, where the animation has them (the melee rings 1 to 9 are centred on them,
        // melee_ring.rs: the node's world place as the graphics last updated it, 0x0055DDF0), by id (each reader finds
        // a hook by its id).
        crust.sort_by_key(|(id, ..)| *id);
        o.creature.crust_nodes = crust.iter().map(|(id, at, _)| (*id, at.core())).collect();
        // Their world rotations and the model's own, which the look-at's eye placement reads (`GetModelEyePlacement` 0x006CA450).
        o.creature.crust_turns = crust.iter().map(|(_, _, turn)| turn.core()).collect();
        o.creature.model_turn = Some(at.rotation.core());
        // Its node `head`'s height above the model's own z (the attack's sight ends, 0x0067C750 via slot 0x1B0).
        o.creature.head = head.map(|h| h.z - at.translation.z);
        // Its node Prop01, where a plain ranged attack's arrow is held (as `crate::render::vfx::hold_point` finds it, crust 0).
        o.creature.prop01 = prop01.map(|(at, turn)| (at.core(), turn.core()));
    }
}

/// A creature a script has just placed (`SetPosition`, a pooled creature taken by `CreateObject`: the world's `placed`) is moved
/// where the script put it before any command of this frame begins. The exe's `SetPosition` writes the object's place at
/// once (0x006B5EF0), and the commands that follow read it; `places_to_world`, later in the frame, would leave a command
/// beginning in the frame of the placement to search from the creature's drawn place (a pooled creature taken from its
/// parking at (65505, 65505) found no path, #417). `places_to_world` still takes the list and does the same.
pub(super) fn place_early(
    world: Res<ScriptWorld>,
    mut teleports: MessageWriter<crate::render::vfx::PlaceTeleport>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Transform,
        Option<&mut crate::world::level::Walker>,
    )>,
    pass: Res<super::world_pass::PassCreature>,
) {
    if !world.0.placed.contains(&pass.id) {
        return;
    }
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((entity, object, mut at, walker)) = item else {
            continue;
        };
        if !world.0.placed.contains(&object.0) {
            continue;
        }
        let Some(o) = world.0.get(object.0) else { continue };
        teleports.write(crate::render::vfx::PlaceTeleport(entity));
        at.translation = o.position.glam();
        at.rotation = Quat::from_rotation_z(o.facing().to_radians());
        if let Some(mut walker) = walker {
            walker.orientation = o.orientation;
        }
    }
}

/// The places of an object's model's nodes that `places_to_world` gives the script world, in the level's space.
#[derive(Default)]
struct ModelPlaces {
    /// Each crust node: its id, its world place and its world rotation.
    crust: Vec<(i32, Vec3, Quat)>,
    head: Option<Vec3>,
    /// The node Prop01: its world place and rotation, where a plain ranged attack's arrow is held and leaves from.
    prop01: Option<(Vec3, Quat)>,
    /// The node named "root": its world place and rotation, for the sync-align (`UpdateRecord` 0x007C17C0).
    root: Option<(Vec3, Quat)>,
}

/// A model node `places_to_world` reads by its name, marked as the node is made.
#[derive(Component, Clone, Copy)]
pub(crate) enum NamedNode {
    Head,
    Prop01,
    /// The node `SyncAlign::UpdateRecord` (0x007C17C0) finds by the name "root" (`Object::FindRootNodeByName`, string 0x00B21F50).
    /// The lookup is case-insensitive and goes down the children: `ObjectNode::FindNodeByName` (0x0055E280) compares with
    /// `EqualsNoCase`, from `FindRootNodeByName` (0x005426E0).
    Root,
}

/// The nodes named `head` and `Prop01` (in any case), marked once as they are named.
pub(super) fn mark_named_nodes(mut commands: Commands, named: Query<(Entity, &Name), Added<Name>>) {
    for (entity, name) in &named {
        let node = if name.as_str().eq_ignore_ascii_case("head") {
            NamedNode::Head
        } else if name.as_str().eq_ignore_ascii_case("Prop01") {
            NamedNode::Prop01
        } else if name
            .as_str()
            .eq_ignore_ascii_case(paragon_core::animation::sync_align::ROOT_NODE)
        {
            NamedNode::Root
        } else {
            continue;
        };
        commands.entity(entity).insert(node);
    }
}

/// `CCCreature::AnimationStepLength` (0x006957A0) of a creature's row in seconds: the row's clip and what its `TransitionTo`s
/// lead on to up to the first loop (core's `animation_step_length`), over the creature's own nodes. A row its trees lack but
/// which has an AnimName is -1 s (0x00A5F7FB, core's `get_node_length_by_id`), not 0.
pub(super) fn step_seconds(
    install: &daolib_sys::Index,
    talks: Option<&crate::conversation::dialogue::Talks>,
    world: &paragon_core::world::World,
    object: u32,
    performer: &Performer,
    row: i32,
) -> f32 {
    use paragon_core::world::game::Data;
    let data = InstallData::new(install, talks);
    let tree = super::approach::clip_tree_of(world, object);
    let clips = &performer.clips;
    let node = |r: i32| -> i32 {
        let seconds = clips.get(&r).map(|c| c.1).or_else(|| {
            tree.as_ref()
                .and_then(|t| data.animation_length(t.appearance, t.gender, r))
        });
        let named = data
            .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
            .is_some_and(|n| !n.is_empty());
        paragon_core::animation::get_node_length_by_id(r, seconds, named)
    };
    let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
    let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
    let file = |r: i32| tree.as_ref().and_then(|t| tree_file(install, t, clips.trees(), r));
    paragon_core::ai::movement::ms_seconds(paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &node,
            // `FindNodeByAnimationId` (0x00A5E500) over the creature's trees: a row loaded through its Replacement is no node.
            has_node: &|r| tree_clip(install, clips.trees(), r).is_some(),
            loops: &looping,
            transition_to: &next,
            event_ms: &|r, id| file(r).and_then(|f| clip_event_ms(install, &f, id as u32)),
            killer: paragon_core::game::effects::death::killer_rows(world, object),
        },
        row,
    ))
}

/// The animation tables' number among the m2da tables (anim_base): `TransitionTo` is a row's next.
pub(crate) const TABLE_ANIMATIONS: i32 = 0;
/// apr_base, the appearances.
pub(super) const TABLE_APPEARANCE_ROWS: i32 = 2;

/// The clips of the PlayAnimation a creature is about to begin, made as it is asked, from its
/// appearance's trees (core's anb::ClipOf): the animation and what its `TransitionTo`s lead on to
/// (650 "Crouch Pray Enter", 652 its loop, 654 its exit), added to its graph and to its
/// `Performer`. The exe looks a clip up by the animation's row when the command runs, so a pattern
/// set by a script at run time (Lily's, 32, by bhm000ar_generic_area's Ambient_Start) is played as
/// one in the template is; Paragon once loaded the template's pattern's clips with the creature and
/// so played none of the other.
pub(super) fn fetch_clips(
    install: Res<crate::world::level::Install>,
    world: Res<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: crate::audio::creature_sound::NamedClips,
    mut creatures: Query<(
        &ScriptObject,
        &mut Performer,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
    )>,
    pass: Res<super::world_pass::PassCreature>,
) {
    // An interaction's creature partner plays its clip of the other side in the actor's step (`InteractWithObject` 0x007A6EA0),
    // whether or not it has a command of its own: this step, the actor's, readies the partner's rows, found by its id among
    // the frame's bodies.
    let rows = InstallData::new(&install.0, None);
    let partner = paragon_core::game::commands::interact::partner_rows(&world.0, pass.id, &rows); // CALL 0x007A7206
    if let Some((partner, owed)) = partner {
        for &entity in pass.bodies.get(&partner).into_iter().flatten() {
            let Ok((_, mut performer, graph, rest, tree)) = creatures.get_mut(entity) else {
                continue;
            };
            for &row in &owed {
                if !performer.clips.contains_key(&row) {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    );
                }
            }
        }
    }
    let mut turn = creatures.iter_many_mut(&pass.entities);
    while let Some(item) = turn.fetch_next() {
        // An entity of the creature that is not of this query (no performer, a stale drawing) is passed by.
        let Ok((object, mut performer, graph, rest, tree)) = item else {
            continue;
        };
        if performer.carrying.animation.is_some() {
            continue;
        }
        let Some(o) = world.0.get(object.0) else { continue };
        let Some(command) = o.current.as_ref().or(o.commands.front()).filter(|c| {
            c.kind == PLAY_ANIMATION || c.kind == USE_ABILITY || c.kind == paragon_core::game::commands::INTERACT
        }) else {
            continue;
        };
        let data = InstallData::new(&install.0, None);
        if command.kind == paragon_core::game::commands::INTERACT {
            // An interaction's clips: its table's cells for this creature's side (sub-action 53, 0x007A4BC0), each made as
            // the row is, with no chain after it.
            for row in paragon_core::game::commands::interact::clip_rows(&world.0, &data, command) {
                if !performer.clips.contains_key(&row) {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        row,
                    );
                }
            }
            continue;
        }
        // A PlayAnimation's row; an ability's conjure and cast rows (its CastAnim, the talents' `sw_tal_*` among them,
        // which the creature's load does not preload: #304's hurlocks stood still through Shield Bash and Assault).
        let first = command.ints.first().copied().unwrap_or(0);
        let starts = paragon_core::game::performing::start_rows(&data, command.kind == PLAY_ANIMATION, first);
        for mut row in starts {
            // The chain of rows, a loop's exit and a one-shot's next, as far as the exe's sub-action goes (two).
            for _ in 0..3 {
                if row <= 0 || performer.clips.contains_key(&row) {
                    break;
                }
                load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    row,
                );
                row = row_transition(&data, row);
            }
        }
    }
}

use paragon_core::game::performing::Tree;

/// The file a row's clip is read from, and whether it is the effect creator's override tree's: the creator's tree is
/// searched first (the tree is loaded with `ApplyAnimationTree` kind 1, which moves it to position 0 of the creature's tree list:
/// `AnimBase::MoveTreeToPosition` 0x00A60810 called at 0x006B5CB4; the humanoid's own trees have no clip for the monster's grab
/// rows, which the override tree holds), then the creature's own trees in the list's order (`HasAnimation` 0x00694E70 and
/// `AnimBase::GetNodeById` 0x00A5E390 take the first tree from index 0 that has the row, as `own_cast_clip`'s).
/// `AnimBase::ClipEventsEntry::GetEventTimeMs` (0x00A38780) of the clip `file`: the first event of this id in whole
/// milliseconds, none where the clip has none or no events file (`paragon_core::animation::event_time_ms`).
pub(crate) fn clip_event_ms(install: &daolib_sys::Index, file: &str, id: u32) -> Option<i32> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())?;
    paragon_core::animation::event_time_ms(events.iter().map(|e| (e.id, e.time)), id)
}

pub(crate) fn row_file(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Option<(String, Tree)> {
    let borrowed = performer
        .borrowed
        .as_deref()
        .and_then(|name| install.anim_clip_in_tree(name, row));
    if let Some(file) = borrowed {
        return Some((file, Tree::Lent));
    }
    tree_file(install, tree, performer.clips.trees(), row).map(|file| (file, Tree::Own))
}

/// The file a row's clip is read from in a list of trees: the first tree of the list that has the row (the animation set's
/// search, 0x00A5E390 over each tree from index 0), else core's lookup, which takes the row's `Replacement` where the creature's
/// trees lack the row (`CCObject::Play` 0x0069B3D0).
pub(crate) fn tree_file(
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    tree_clip(install, trees, row).or_else(|| install.anim_clip(tree.appearance, tree.gender, row))
}

/// The file of a row's clip in the first tree of the list that has the row, with no Replacement (`HasAnimation` 0x00694E70, the
/// test over each tree from index 0).
pub(crate) fn tree_clip(
    install: &daolib_sys::Index,
    trees: &paragon_core::animation::trees::TreeSet,
    row: i32,
) -> Option<String> {
    trees.find_node_by_animation_id(row, |name, row| install.anim_clip_in_tree(&format!("{name}.anb"), row))
}

pub(crate) fn load_row(
    install: &daolib_sys::Index,
    graphs: &mut Assets<AnimationGraph>,
    clip_assets: &mut crate::audio::creature_sound::NamedClips,
    graph: &AnimationGraphHandle,
    rest: &crate::world::level::ClipRest,
    tree: &crate::world::level::ClipTree,
    performer: &mut Performer,
    row: i32,
) -> Option<(AnimationNodeIndex, f32)> {
    let Some((file, from)) = row_file(install, tree, performer, row) else {
        return performer.clips.get(&row).copied();
    };
    let have = match from {
        Tree::Lent => performer.borrowed_clips.get(&row),
        Tree::Own => performer.clips.get(&row),
    };
    if let Some(&have) = have {
        return Some(have);
    }
    // A clip made for the file already (another row or another arrangement of the list found it) is the row's now.
    if from == Tree::Own
        && let Some(&made) = performer.clips.file_clip(&file)
    {
        performer.clips.insert_loaded(row, made);
        return Some(made);
    }
    let clip = crate::creature::anim::read_clip(install, &file).ok()?;
    let mut animations = graphs.get_mut(&graph.0)?;
    let mut made = crate::creature::anim::bevy_clip(&clip, &rest.0);
    crate::audio::creature_sound::add_events(install, &file, &mut made);
    let sampling = paragon_core::animation::clip_set::Sampling::of(clip.additive, clip.is_override);
    let parent = performer.layers.map_or(animations.root, |l| l.parent(sampling));
    let handle = clip_assets.add(made, &file, clip.length);
    let node = animations.add_clip(handle, 1.0, parent);
    performer.kinds.insert(node, sampling);
    match from {
        Tree::Lent => _ = performer.borrowed_clips.insert(row, (node, clip.length)),
        Tree::Own => {
            performer.clips.insert_file(&file, (node, clip.length));
            performer.clips.insert_loaded(row, (node, clip.length));
            if super::attack::swings(install).contains(&row) {
                performer
                    .swing_events
                    .insert(node, super::attack::swing_events(install, &file));
            }
            performer
                .cast_events
                .entry(row)
                .or_insert_with(|| cast_events(install, &file));
        }
    }
    Some((node, clip.length))
}

/// One step of a creature's PlayAnimation under way (paragon_core's PlayingAnimation, the exe's
/// sub-action 37): the clip it asks for played, looping, and its next step timed; or the command
/// ended with its status. No end stops a clip: `Commands::PlayAnimationEnd` (0x00746E80, with `EndShared` 0x00746900) plays
/// nothing whatever the status, and the sub-action answers 1 with nothing played where a looping clip's time is out with no
/// next clip asked for (0x007A4390, phase 1, `bVar1` clear), as COMMAND_LOOPING does at once for a count of -1. A looping
/// clip goes on until the next play (an ambient script's next action plays at once, ANIMATION.md); a one-shot is let run
/// out ([`let_clip_run_out`]). Whether it ended.
pub(super) fn step_animation(
    world: &mut World,
    install: &daolib_sys::Index,
    object: u32,
    body: &mut Body<'_>,
    now: f32,
    trace_lines: &mut ScriptTrace,
    trace: bool,
) -> bool {
    let Some(mut playing) = body.performer.carrying.animation.take() else {
        return true;
    };
    let data = InstallData::new(install, None);
    let clips = &body.performer.clips;
    let borrowed = body.performer.borrowed.as_deref();
    let trees = body.performer.clips.trees();
    // The clip played may be a Replacement's (core's lookup, for the picture), but the step is timed by the creature's own
    // node (0x00A5F7A0 takes no Replacement): one its trees lack has the length -1 s (`ModelAnimationTree::GetClipLength` 0x00813E60), so the step is
    // untimed and the command ends at its next step, as vanilla's arcane horror's taunt 149 (talent_threaten, which its
    // trees lack) ends in 0.05 s (#213).
    let own = |a: i32| {
        borrowed.is_some_and(|tree| install.anim_clip_in_tree(tree, a).is_some())
            || trees.names().any(|tree| tree_has(install, tree, a))
    };
    let length = |a: i32| {
        let entry_length = clips.get(&a).filter(|_| own(a)).map(|&(_, seconds)| seconds);
        paragon_core::animation::trees::model_animation_tree_get_clip_length(entry_length)
    };
    // A blend as the play call makes it (paragon_core::game::commands::animation::Blend): the fade's time, the exit clip's a fifth of its length.
    let fade = |blend: paragon_core::game::commands::animation::Blend, row: Option<i32>| {
        let step = row.and_then(|a| clips.get(&a)).map_or(0.0, |&(_, seconds)| seconds);
        Duration::from_secs_f32(blend.seconds(step))
    };
    let set_up = playing.clone();
    let step = {
        let world = &*world;
        let performer = &*body.performer;
        // `CCCreature::AnimationStepLength` (0x006957A0) and `CCObject::IsAnimationLooping` (0x00695390) of the creature.
        let step_length = |a: i32| step_seconds(install, None, world, object, performer, a);
        let loops = |a: i32| paragon_core::game::effects::animation::object_animation_loops(world, &data, object, a);
        playing.step(
            &data,
            &paragon_core::game::commands::animation::PlayRows {
                length: &length,
                step_length: &step_length,
                loops: &loops,
                deactivating: world.get(object).is_some_and(|o| o.deactivating),
            },
        )
    };
    // The sub-action's set-up plays the clip and then drops a creature's walk (`CCCreature::DropWalk` 0x006A2A20, called at
    // 0x007A4636 in `PlayAnimation` 0x007A4390), so a stop its command's start asked for plays no clip.
    if set_up.drops_walk(&step) {
        body.walker.drop_walk();
    }
    match step {
        AnimationStep::Run { play, seconds, blend } => {
            if let (Some(row), Some(&(node, _))) = (play, play.and_then(|a| body.performer.clips.get(&a))) {
                // A looping row loops (the tree node's flag first, 0x00695390, 0x00A5E940; the table's Type bit 0 where no
                // tree has the clip); any other is a one-shot, which holds its last pose until the step ends.
                let looping = row_loops(&data, row);
                // `CCCreature::Play` (0x006AA7E0) asks 0x006A7F30 for the combat trees with the enter rows 100 and 110 (on) and
                // the exit rows 101 and 111 (off), when the creature has the clip.
                if let Some(on) = paragon_core::game::performing::combat_trees_asked_by(row) {
                    body.performer.stance_wanted = on;
                }
                let active = body.transitions.play(body.player, row, node, fade(blend, play));
                if looping {
                    active.repeat();
                }
            }
            body.performer.carrying.until = Some(now + seconds);
            body.performer.carrying.step = Some((now, seconds));
            body.performer.carrying.animation = Some(playing);
            false
        }
        AnimationStep::End { status, play, blend } => {
            // A kind 2 tree change is sub-action 5 at the back: carried out once the clip is done, not for a command that failed.
            if status == SUCCESSFUL
                && let Some(o) = world.get_mut(object)
                && let Some((order, false)) = o
                    .current
                    .as_ref()
                    .and_then(paragon_core::game::performing::animation_tree_order)
            {
                o.creature.tree_orders.push(order);
            }
            world.complete(object, status);
            trace_lines.push(format!("{now:.2} s: object {object} completes its animation, {status}"));
            if trace {
                info!("{now:.2} s: object {object} completes its animation, {status}");
            }
            let looped = play.and_then(|a| body.performer.clips.get(&a).map(|&(node, _)| (a, node)));
            match looped {
                Some((row, node)) if status == LOOPING => {
                    _ = body
                        .transitions
                        .play(body.player, row, node, fade(blend, play))
                        .repeat()
                }
                _ if status == LOOPING => {}
                _ => let_clip_run_out(
                    body.performer,
                    body.transitions,
                    body.player,
                    &data,
                    play.unwrap_or(PAUSE_ROW),
                ),
            }
            true
        }
    }
}

/// What a command's end leaves of its clip, as the exe does: nothing is stopped (`Commands::PlayAnimationEnd` 0x00746E80 plays
/// nothing; `CCObject::OnAnimEventAnimationDone` 0x00696C50 returns at once for a looping clip). A looping clip goes on playing; a
/// one-shot runs to its end and hands on to its TransitionTo, the first loop, the pause where there is none (the Done event's
/// handler, 3.0 blend).
pub(crate) fn let_clip_run_out(
    performer: &Performer,
    transitions: &mut ClipSet,
    player: &AnimationPlayer,
    data: &InstallData,
    row: i32,
) {
    let ends = transitions
        .main()
        .and_then(|m| player.animation(m))
        .is_some_and(|a| a.repeat_mode() == bevy::animation::RepeatAnimation::Never);
    if ends {
        let clips = &performer.clips;
        transitions.follow(
            row,
            performer.pause,
            |r| row_transition(data, r),
            |r| row_loops(data, r),
            |r| clips.get(&r).map(|c| c.0),
        );
    }
}

#[cfg(test)]
mod move_blend_tests {
    use super::*;

    /// `OnEnterIdleMode` (0x00A6B6C0, 0x00A6B6DD..0x00A6B6E3) stores 4.0 (0x00ADEF1C) as the blend (+0x50) before
    /// `ClearTransition` (0x00A6A2D7 reads it) and `EnterIdle` fade the held clip and the tree over it: a quarter second,
    /// the same rate the tree's node weights move at.
    #[test]
    fn on_enter_idle_mode_0x00a6b6c0_blends_over_the_trees_rate() {
        let rate = paragon_core::ai::movement::WEIGHT_RATE;
        assert!((MOVE_BLEND.as_secs_f32() - 1.0 / rate).abs() < 1e-6);
    }
}

#[cfg(test)]
mod run_tests {
    use super::*;

    fn figure_of_row(row: i32) -> Performer {
        let mut p = Performer::new(AnimationNodeIndex::new(0), HashMap::default());
        p.appearance_row = row;
        p
    }

    /// `MovementController::SetAppearanceType` (0x00A63D10, 0x00A63D18): a figure built again of the same appearance row (other
    /// weapons in hand, a cut's clothes) asks no hard stop; the walk goes on.
    #[test]
    fn the_same_appearance_row_asks_no_stop() {
        let mut performer = figure_of_row(1);
        performer.carrying.moving = true;
        assert!(
            !performer.refigure(figure_of_row(1), |_, _| None),
            "the same row walks on"
        );
        assert!(performer.carrying.moving);
        assert_eq!(performer.appearance_row, 1);
    }

    /// 0x00A63D21: a new row is stored, so the next build of that row counts as unchanged.
    #[test]
    fn a_new_appearance_row_is_kept_for_the_next_build() {
        let mut performer = figure_of_row(1);
        assert!(performer.refigure(figure_of_row(9), |_, _| None));
        assert_eq!(performer.appearance_row, 9);
        assert!(
            !performer.refigure(figure_of_row(9), |_, _| None),
            "the row is kept for the next build"
        );
        assert!(
            performer.refigure(figure_of_row(1), |_, _| None),
            "going back is a change again"
        );
    }

    /// 0x00A63D47: a new row loads the new appearance (`LoadAppearance` 0x00A6B2B0): the performer takes the new figure's walk,
    /// run and pause.
    #[test]
    fn a_new_appearance_row_takes_the_new_figures_cycles() {
        let mut performer = figure_of_row(1);
        performer.walk = Some((AnimationNodeIndex::new(1), 1.0));
        performer.run = Some((AnimationNodeIndex::new(2), 1.0));
        let mut new = figure_of_row(9);
        new.pause = AnimationNodeIndex::new(5);
        new.walk = Some((AnimationNodeIndex::new(6), 2.0));
        new.run = Some((AnimationNodeIndex::new(7), 3.0));
        assert!(performer.refigure(new, |_, _| None));
        assert_eq!(performer.pause, AnimationNodeIndex::new(5));
        assert_eq!(performer.walk, Some((AnimationNodeIndex::new(6), 2.0)));
        assert_eq!(performer.run, Some((AnimationNodeIndex::new(7), 3.0)));
    }

    /// 0x00A63D28: a new row (a shape taken) asks the hard stop (`HardStop` 0x00A63AF0), which leaves the controller idle with
    /// no path.
    #[test]
    fn only_a_new_appearance_row_stops_the_walk() {
        let mut performer = figure_of_row(1);
        assert!(
            performer.refigure(figure_of_row(9), |_, _| None),
            "a shape taken stops the walk"
        );
        let mut walker = crate::world::level::Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                path: vec![paragon_core::math::Vec3::ZERO, paragon_core::math::Vec3::X],
                next: 1,
                motion: paragon_core::ai::movement::Motion::Moving,
                ..Default::default()
            },
            ..Default::default()
        };
        performer.carrying.moving = true;
        stop_controller_hard(&mut performer, &mut walker);
        assert!(!performer.carrying.moving && !walker.is_walking());
        assert_eq!(walker.motion, paragon_core::ai::movement::Motion::Idle);
    }
}

#[cfg(test)]
mod acting_places {
    use super::*;
    use paragon_core::world::state::object::ObjectType;

    /// A creature a cut plays keeps its own place in the script world while its drawing moves (0x007CF450: the
    /// cut sets the model's place, not the object's +0x120); one a script places is moved there all the same, and
    /// one no cut plays follows its drawing (#218).
    #[test]
    fn an_acting_creature_keeps_its_own_place() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
        let (acting, walking) = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(
                ObjectType::Area,
                "area",
                "area",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            let a = w.add(
                ObjectType::Creature,
                "teagan",
                "teagan",
                area,
                Vec3::new(1.0, 2.0, 3.0).core(),
            );
            let b = w.add(
                ObjectType::Creature,
                "perth",
                "perth",
                area,
                Vec3::new(1.0, 2.0, 3.0).core(),
            );
            (a, b)
        };
        let moved = Transform::from_xyz(9.0, 9.0, 0.0);
        let drawn = app
            .world_mut()
            .spawn((ScriptObject(acting), moved, crate::conversation::cutscene::Acting))
            .id();
        app.world_mut().spawn((ScriptObject(walking), moved));
        app.update();
        let place = |app: &App, o: u32| app.world().resource::<ScriptWorld>().0.get(o).unwrap().position;
        assert_eq!(place(&app, acting), Vec3::new(1.0, 2.0, 3.0).core());
        assert_eq!(place(&app, walking), Vec3::new(9.0, 9.0, 0.0).core());
        // A script's SetPosition on the acting creature: its place is the script's, and its drawing goes there.
        {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            w.get_mut(acting).unwrap().position = Vec3::new(5.0, 6.0, 7.0).core();
            w.placed.push(acting);
        }
        app.update();
        assert_eq!(place(&app, acting), Vec3::new(5.0, 6.0, 7.0).core());
        assert_eq!(
            app.world().get::<Transform>(drawn).unwrap().translation,
            Vec3::new(5.0, 6.0, 7.0)
        );
    }

    /// A model's crust node is placed where its world matrix's translation column puts it (`GetWorldTranslation`
    /// 0x0055DDF0 reads +0x6C, +0x7C, +0x8C), not at its local offset from its parent.
    #[test]
    fn a_crust_node_is_placed_at_its_world_translation() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_message::<crate::render::vfx::PlaceTeleport>()
            .add_systems(Update, places_to_world);
        let id = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(
                ObjectType::Area,
                "area",
                "area",
                w.module(),
                paragon_core::math::Vec3::ZERO,
            );
            w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
        };
        let creature = app
            .world_mut()
            .spawn((
                ScriptObject(id),
                Transform::from_xyz(1.0, 2.0, 3.0),
                GlobalTransform::from_xyz(1.0, 2.0, 3.0),
            ))
            .id();
        app.world_mut().spawn((
            ChildOf(creature),
            crate::creature::model_parts::CrustHook(3),
            Transform::from_xyz(4.0, 5.0, 6.0),
            GlobalTransform::from_xyz(5.0, 7.0, 9.0),
        ));
        app.update();
        let w = &app.world().resource::<ScriptWorld>().0;
        assert_eq!(
            w.get(id).unwrap().creature.crust_nodes,
            vec![(3, Vec3::new(5.0, 7.0, 9.0).core())]
        );
    }
}

#[cfg(test)]
mod figure_tests {
    use super::*;
    use crate::creature::figure::fixture::{Drawn, change_shape, dangling, draw};
    use crate::scripting::commands::stance;
    use crate::world::level::Weapons;
    use paragon_core::world::state::object::ObjectType;

    /// A creature in the script world and drawn, with what its commands keep on its entity.
    fn creature(app: &mut App) -> (Entity, u32) {
        let id = {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            let area = w.add(ObjectType::Area, "a", "a", w.module(), paragon_core::math::Vec3::ZERO);
            w.add(ObjectType::Creature, "c", "c", area, paragon_core::math::Vec3::ZERO)
        };
        let node = AnimationNodeIndex::new(1);
        let entity = app
            .world_mut()
            .spawn((
                ScriptObject(id),
                Performer::new(node, HashMap::default()),
                crate::world::level::Walker::default(),
                AnimationPlayer::default(),
                ClipSet::new(),
                Transform::IDENTITY,
            ))
            .id();
        (entity, id)
    }

    fn set(app: &mut App, id: u32, key: &'static str, value: i32) {
        let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
        let before = w.get(id).unwrap().state.get(key).copied().unwrap_or(0);
        w.get_mut(id).unwrap().state.insert(key, value);
        // A script's SetCombatState (0x006AE0A0) files the change for the enter or leave (0x006AE0B7).
        if key == "combat_state" && before != value {
            w.combat_changes.push((id, value, None));
        }
    }

    /// Both hands' drawn bytes, as a clip's two events leave them.
    fn hands(app: &mut App, id: u32, drawn: bool) {
        let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
        paragon_core::world::creature::set_weapons_drawn(
            w.get_mut(id).unwrap(),
            drawn,
            paragon_core::world::creature::DrawnHand::Both,
        );
    }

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

    fn holder_parent(app: &App, drawn: &Drawn) -> Entity {
        app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent()
    }

    /// Combat with weapons drawn, and the creature changes shape in it and back (the Fade's mouse wields nothing, 6855be8):
    /// its stance moves the holders of the figure it has, and none of an old one.
    #[test]
    fn a_stance_runs_through_shape_changes_in_combat() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_message::<ReplayRow>()
            .add_systems(Update, (stance, hang_weapons).chain());
        let (entity, id) = creature(&mut app);
        // The stance is the creature's turn's (its step's head, world_pass.rs): its turn every frame here.
        app.insert_resource(crate::scripting::world_pass::PassCreature {
            id,
            entities: vec![entity],
            ..Default::default()
        });
        let drawn = draw(app.world_mut(), entity, true);
        app.update();
        hands(&mut app, id, true);
        set(&mut app, id, "combat_state", 1);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        // The mouse: nothing wielded; the fight goes on and ends.
        change_shape(app.world_mut(), entity, false);
        app.update();
        hands(&mut app, id, false);
        set(&mut app, id, "combat_state", 0);
        app.update();
        // And a man again: sheathed, then drawn once more in a fight.
        let drawn = change_shape(app.world_mut(), entity, true);
        app.update();
        hands(&mut app, id, true);
        app.update();
        assert!(
            drawn.bones.contains(&holder_parent(&app, &drawn)),
            "the new figure's holder hangs on a node of its own figure"
        );
        assert!(app.world().get::<Weapons>(drawn.figure).is_some());
        assert!(dangling(app.world_mut()).is_empty());
    }

    /// A draw on the move out of combat (`SetWeaponState` 0x007A4F90 with its overlay set, a staff's row 108): the overlay clip
    /// plays and `SetCombatTrees(1)` follows (0x007A502E, 0x007A5036), so the walker takes the combat set's speed, and it holds
    /// it through the events that draw the weapons and the frames after: nothing of the stance's writers gives the exploring
    /// set back while the creature is out of combat with its weapons drawn.
    #[test]
    fn a_draw_on_the_move_holds_the_combat_set() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_message::<ReplayRow>()
            .add_message::<PlayRow>()
            .add_systems(Update, (stance, hang_weapons, apply_mode_trees).chain());
        let (entity, id) = creature(&mut app);
        app.insert_resource(crate::scripting::world_pass::PassCreature {
            id,
            entities: vec![entity],
            ..Default::default()
        });
        let stance_of = |speed: f32| super::Stance {
            pause: AnimationNodeIndex::new(1),
            walk: Some((AnimationNodeIndex::new(3), 1.0)),
            speed,
            clip_speed: 1.0,
            run: Some((AnimationNodeIndex::new(4), 1.0)),
            run_speed: speed,
            run_clip_speed: 1.0,
        };
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.exploring = Some(stance_of(1.54));
            performer.fighting = Some(stance_of(4.66));
            performer.clips.insert(108, (AnimationNodeIndex::new(2), 1.0));
            // The equip overlay is an override clip: PlayOverlayAnimation (0x00696B50) plays no other.
            performer.kinds.insert(
                AnimationNodeIndex::new(2),
                paragon_core::animation::clip_set::Sampling::Override,
            );
            performer.walk = Some((AnimationNodeIndex::new(3), 1.0));
        }
        app.world_mut()
            .get_mut::<crate::world::level::Walker>(entity)
            .unwrap()
            .walk = Some(AnimationNodeIndex::new(3));
        // The first frame: out of combat, weapons sheathed, the exploring set.
        hands(&mut app, id, false);
        app.update();
        let speed = |app: &App| {
            app.world()
                .get::<crate::world::level::Walker>(entity)
                .unwrap()
                .walk_speed
        };
        // The draw on the move: `ApproachRanged`'s `SetWeaponState(1, overlay 1)`.
        app.world_mut().resource_scope(|world, mut script: Mut<ScriptWorld>| {
            let mut performer = std::mem::replace(
                &mut *world.get_mut::<Performer>(entity).unwrap(),
                Performer::new(AnimationNodeIndex::new(1), HashMap::default()),
            );
            let mut player = std::mem::take(&mut *world.get_mut::<AnimationPlayer>(entity).unwrap());
            set_weapon_state(&mut script.0, &mut performer, &mut player, id, 1, 0.0);
            *world.get_mut::<Performer>(entity).unwrap() = performer;
            *world.get_mut::<AnimationPlayer>(entity).unwrap() = player;
        });
        app.update();
        assert_eq!(speed(&app), 4.66, "the draw switches to the combat set");
        // EquipR and EquipL raise the hands' bytes 0.2 s in, and `UpdateWeaponTrees` (0x006A56B0) moves the trees (the host's
        // `apply_mode_trees`); the frames after, and the clip's end, take nothing back: it writes no combat flag.
        {
            let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
            for event in [3, 4] {
                paragon_core::world::creature::equip_animation_event(w.get_mut(id).unwrap(), event);
            }
        }
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(speed(&app), 4.66, "the combat set holds with the weapons drawn");
    }

    /// #444: a draw on the move (`SetWeaponState` 0x007A4F90 with its overlay set, a staff's row 108, whose EquipR is at 0.2 s and BlendStart at 0.23)
    /// sets the main hand's drawn byte at that event and nothing takes it back through the clip's end and after: the byte is
    /// written by `UpdateWeaponTrees` (0x006A56B0, at the events 3 to 6, `RefreshWieldedWeapons` and `BuildModel`) and by
    /// `DrawOrSheathe`'s clipless change (0x007A28E8) alone (the three callers of `SetWeaponsDrawn` 0x007C33D0), and a draw
    /// on the move is neither's again.
    #[test]
    fn a_draw_on_the_move_keeps_the_main_hand_drawn_through_the_clips_end() {
        for combat in [0, 1] {
            let mut app = App::new();
            app.init_resource::<ScriptWorld>()
                .add_message::<ReplayRow>()
                .add_message::<PlayRow>()
                .add_systems(
                    Update,
                    (
                        stance,
                        move_weapons,
                        hang_weapons,
                        apply_mode_trees,
                        additive_animations,
                    )
                        .chain(),
                );
            let (entity, id) = creature(&mut app);
            app.insert_resource(crate::scripting::world_pass::PassCreature {
                id,
                entities: vec![entity],
                ..Default::default()
            });
            set(&mut app, id, "humanoid", 1);
            set(&mut app, id, "combat_state", combat);
            {
                let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
                performer.clips.insert(108, (AnimationNodeIndex::new(2), 1.0));
                // mh_c.stf_o_ent.evt: EquipR at 0.2 s and BlendStart (11) at 0.23 s.
                performer.events.insert(108, vec![(0.2, 3), (0.23, 11)]);
                // The equip overlay is an override clip: PlayOverlayAnimation (0x00696B50) plays no other.
                performer.kinds.insert(
                    AnimationNodeIndex::new(2),
                    paragon_core::animation::clip_set::Sampling::Override,
                );
                performer.walk = Some((AnimationNodeIndex::new(3), 1.0));
                performer.carrying.moving = true;
            }
            hands(&mut app, id, false);
            app.update();
            let main_hand = |app: &App| {
                paragon_core::world::creature::hand_drawn(
                    app.world().resource::<ScriptWorld>().0.get(id).unwrap(),
                    true,
                )
            };
            app.world_mut().resource_scope(|world, mut script: Mut<ScriptWorld>| {
                let mut performer = std::mem::replace(
                    &mut *world.get_mut::<Performer>(entity).unwrap(),
                    Performer::new(AnimationNodeIndex::new(1), HashMap::default()),
                );
                let mut player = std::mem::take(&mut *world.get_mut::<AnimationPlayer>(entity).unwrap());
                set_weapon_state(&mut script.0, &mut performer, &mut player, id, 1, 0.0);
                *world.get_mut::<Performer>(entity).unwrap() = performer;
                *world.get_mut::<AnimationPlayer>(entity).unwrap() = player;
            });
            // Frames of a tenth of a second to well past the clip's end.
            for frame in 1..=20 {
                app.world_mut().resource_mut::<ScriptWorld>().0.now = f64::from(frame) * 0.1;
                app.update();
                if frame >= 3 {
                    assert!(
                        main_hand(&app),
                        "combat {combat}: the byte is set from EquipR on, lost at frame {frame}"
                    );
                }
            }
        }
    }

    /// A weapon's draw clip under way (its events at 0 and 0.5 s of a 1 s clip) when the shape changes: the events that come
    /// after find the new figure's list, or none.
    #[test]
    fn a_draw_under_way_goes_on_through_a_shape_change() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_systems(Update, (move_weapons, hang_weapons).chain());
        let (entity, _) = creature(&mut app);
        let drawn = draw(app.world_mut(), entity, true);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(101, (AnimationNodeIndex::new(2), 1.0));
            performer.events.insert(101, vec![(0.0, 3), (0.5, 5)]);
            performer.drawing = Some((0.0, 101, 0));
        }
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0]);
        let drawn = change_shape(app.world_mut(), entity, true);
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(1.0);
        app.update();
        assert_eq!(
            holder_parent(&app, &drawn),
            drawn.bones[1],
            "the second event sheathes the new figure's"
        );
        let drawn = change_shape(app.world_mut(), entity, false);
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(2.0);
        app.update();
        assert!(dangling(app.world_mut()).is_empty());
        assert!(app.world().get::<Weapons>(drawn.figure).is_none());
    }

    /// A sword and shield's draw (the clip's EquipL at 0.30 s, EquipR at 0.63 s): the shield is on its drawn node while the sword is
    /// still on its back, and the creature counts as drawn for the scripts only once the second event is in
    /// (`WeaponsDrawn` 0x007C34C0 for the WS record).
    #[test]
    fn a_sword_and_shield_draw_hangs_the_shield_first_and_counts_after_the_sword() {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>()
            .add_systems(Update, (move_weapons, hang_weapons).chain());
        let (entity, id) = creature(&mut app);
        let drawn = draw(app.world_mut(), entity, true);
        let shield = app.world_mut().spawn(ChildOf(drawn.bones[1])).id();
        app.world_mut()
            .get_mut::<Weapons>(drawn.figure)
            .unwrap()
            .0
            .push(crate::world::level::Wielded {
                holder: shield,
                slot: 4,
                sheathed: (drawn.bones[1], Transform::IDENTITY),
                drawn: Some((drawn.bones[0], Transform::IDENTITY)),
            });
        set(&mut app, id, paragon_core::world::creature::WEAPON_RECORD, 1);
        {
            let mut performer = app.world_mut().get_mut::<Performer>(entity).unwrap();
            performer.clips.insert(100, (AnimationNodeIndex::new(2), 1.133));
            performer.events.insert(100, vec![(0.30, 4), (0.63, 3)]);
            performer.drawing = Some((0.0, 100, 0));
        }
        let parents = |app: &App| {
            (
                app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent(),
                app.world().get::<ChildOf>(shield).unwrap().parent(),
            )
        };
        let counted = |app: &App| {
            let w = &app.world().resource::<ScriptWorld>().0;
            paragon_core::world::creature::weapons_drawn(w.get(id).unwrap())
        };
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(0.4);
        app.update();
        assert_eq!(parents(&app), (drawn.bones[1], drawn.bones[0]), "the shield first");
        assert!(!counted(&app));
        app.world_mut().resource_mut::<ScriptWorld>().0.tick(0.7);
        app.update();
        assert_eq!(parents(&app), (drawn.bones[0], drawn.bones[0]));
        assert!(counted(&app));
    }

    /// One hand's drawn byte, the other's left as it is.
    fn hand(app: &mut App, id: u32, which: paragon_core::world::creature::DrawnHand, drawn: bool) {
        let w = &mut app.world_mut().resource_mut::<ScriptWorld>().0;
        paragon_core::world::creature::set_weapons_drawn(w.get_mut(id).unwrap(), drawn, which);
    }

    /// An app that only hangs the weapons, and a creature in it.
    fn hanging() -> (App, Entity, u32) {
        let mut app = App::new();
        app.init_resource::<ScriptWorld>().add_systems(Update, hang_weapons);
        let (entity, id) = creature(&mut app);
        (app, entity, id)
    }

    /// `AttachWeaponPart` (0x006A1350) attaches nothing for a creature with no wielding figure (its guards at 0x006A1357,
    /// 0x006A135B and 0x006A1366): what hangs on the figure's nodes stays where it is, whatever the hands' bytes.
    #[test]
    fn hang_weapons_attaches_nothing_on_a_figure_that_wields_nothing() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, false);
        let bystander = app.world_mut().spawn(ChildOf(drawn.bones[1])).id();
        for byte in [true, false] {
            hands(&mut app, id, byte);
            app.update();
            assert_eq!(app.world().get::<ChildOf>(bystander).unwrap().parent(), drawn.bones[1]);
            assert!(app.world().get::<Weapons>(drawn.figure).is_none());
        }
        // And a creature with no figure at all.
        let (mut app, _, id) = hanging();
        hands(&mut app, id, true);
        app.update();
    }

    /// `AttachWeaponPart` (0x006A1350) attaches the slot's weapon to the node its caller names (0x006A13A7): on its drawn
    /// node when its hand's byte is set, on its sheathed one when it is cleared.
    #[test]
    fn hang_weapons_hangs_a_weapon_on_the_node_its_hands_byte_names() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        hands(&mut app, id, true);
        app.update();
        assert_eq!(holder_parent(&app, &drawn), drawn.bones[0], "drawn: its drawn node");
        hands(&mut app, id, false);
        app.update();
        assert_eq!(
            holder_parent(&app, &drawn),
            drawn.bones[1],
            "sheathed: its sheathed node"
        );
    }

    /// `AttachWeaponPart` (0x006A1350) hands the slot on as it is given (0x006A13A4), so the weapon of that slot alone
    /// moves: slot 3's goes by the main hand's byte and slot 4's by the off hand's.
    #[test]
    fn hang_weapons_moves_each_slots_weapon_by_its_own_hand() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        let shield = app.world_mut().spawn(ChildOf(drawn.bones[1])).id();
        app.world_mut()
            .get_mut::<Weapons>(drawn.figure)
            .unwrap()
            .0
            .push(crate::world::level::Wielded {
                holder: shield,
                slot: 4,
                sheathed: (drawn.bones[1], Transform::IDENTITY),
                drawn: Some((drawn.bones[0], Transform::IDENTITY)),
            });
        let parents = |app: &App| {
            (
                app.world().get::<ChildOf>(drawn.holders[0]).unwrap().parent(),
                app.world().get::<ChildOf>(shield).unwrap().parent(),
            )
        };
        let (head, back) = (drawn.bones[0], drawn.bones[1]);
        hand(&mut app, id, paragon_core::world::creature::DrawnHand::Main, true);
        app.update();
        assert_eq!(parents(&app), (head, back), "the main hand's byte moves slot 3's alone");
        hand(&mut app, id, paragon_core::world::creature::DrawnHand::Off, true);
        app.update();
        assert_eq!(parents(&app), (head, head));
        hand(&mut app, id, paragon_core::world::creature::DrawnHand::Main, false);
        app.update();
        assert_eq!(parents(&app), (back, head), "the off hand's byte holds slot 4's");
    }

    /// `AttachWeaponPart` (0x006A1350) forwards what the push is made from (the appearance's +0x58 and +0x50 and the
    /// base items of slot 0 and of the slot, 0x006A1370 to 0x006A139E), so the weapon is attached at its node's push: the
    /// drawn node's when drawn, the sheathed node's when sheathed.
    #[test]
    fn hang_weapons_attaches_a_weapon_at_its_nodes_push() {
        let (mut app, entity, id) = hanging();
        let drawn = draw(app.world_mut(), entity, true);
        let (at_drawn, at_sheathed) = (Transform::from_xyz(0.0, 0.25, 0.0), Transform::from_xyz(0.5, 0.0, 0.0));
        {
            let mut weapons = app.world_mut().get_mut::<Weapons>(drawn.figure).unwrap();
            weapons.0[0].drawn = Some((drawn.bones[0], at_drawn));
            weapons.0[0].sheathed = (drawn.bones[1], at_sheathed);
        }
        let at = |app: &App| *app.world().get::<Transform>(drawn.holders[0]).unwrap();
        hands(&mut app, id, true);
        app.update();
        assert_eq!(at(&app), at_drawn);
        hands(&mut app, id, false);
        app.update();
        assert_eq!(at(&app), at_sheathed);
    }
}
