//! The pose of the effect a creature stands under (ExecuteEffect's sub-action 51, `0x007AAC10`): a knockdown's, a
//! paralysis's, its clip's ability impacts raised as it plays, and the ExecuteEffect command's begin and end.

use super::{BLEND, Performer, TABLE_ANIMATIONS, TABLE_APPEARANCE_ROWS, TRANSITION_BLEND, load_row, row_file};
use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::RootMotion;
use crate::scripting::install_data::InstallData;
use crate::scripting::{ScriptObject, ScriptTrace, ScriptWorld, creature_clock};
use bevy::prelude::*;
use paragon_script::SUCCESSFUL;
use std::time::Duration;

/// The pose of the effect a creature stands under (sub-action 51 of ExecuteEffect, `0x007AAC10`: lib-agent-2, cbt-kd).
pub(in crate::scripting) struct Pose {
    /// The effect type shown (the engine's cmd.int[0]): a different top effect starts its own pose.
    kind: i32,
    /// The animation row playing now, and when a one-shot's step ends (its TransitionTo then takes over).
    row: i32,
    step_end: Option<f32>,
    /// The end clip (a knockdown's getup) under way: when it is done.
    ending: Option<f32>,
    /// The row's clip as its ability impacts are raised from it (`PoseClip`).
    clip: PoseClip,
}

/// The clip a pose plays, for its ability impacts: its animation events 7 (`ANIMATION_EVENT_ABILITY_IMPACT`), each its
/// seconds into the clip and its string, in time order; its length and whether it loops; when it began, on the creature
/// clock; and how far into it the impacts have been raised (seconds since it began, below 0 before the first tick).
#[derive(Default)]
struct PoseClip {
    impacts: Vec<(f32, String)>,
    length: f32,
    repeat: bool,
    started: f32,
    raised: f32,
}

impl PoseClip {
    fn new(
        install: &daolib_sys::Index,
        tree: &crate::world::level::ClipTree,
        row: i32,
        length: f32,
        repeat: bool,
        now: f32,
    ) -> Self {
        Self {
            impacts: ability_impacts(install, tree, row),
            length,
            repeat,
            started: now,
            raised: -1.0,
        }
    }

    /// The impacts the clip has passed since the last call, up to `now`: each event once, and once a cycle for a loop;
    /// a one-shot's past its end are not replayed.
    fn passed(&mut self, now: f32) -> Vec<String> {
        let to = now - self.started;
        let from = self.raised;
        if to <= from {
            return Vec::new();
        }
        self.raised = to;
        let mut out = Vec::new();
        if self.repeat && self.length > 0.05 {
            let first = (from.max(0.0) / self.length).floor() as i64;
            let last = (to / self.length).floor() as i64;
            for cycle in first..=last {
                let base = cycle as f32 * self.length;
                for (at, text) in &self.impacts {
                    let t = base + at;
                    if t > from && t <= to {
                        out.push(text.clone());
                    }
                }
            }
        } else {
            for (at, text) in &self.impacts {
                if *at > from && *at <= to {
                    out.push(text.clone());
                }
            }
        }
        out
    }
}

/// A pose begun ends the root motion of the clip it replaces, whatever the pose is: sub-action 51 (0x007AAC10) is begun by a 32
/// queued at the front, which clears the queue and ends the command under way (`Commands::EndShared` 0x00746900), so the use
/// clip or the animation under way no longer places its holder. The native paralysis shows no clip, so no [`start_motion`] ends
/// it: the hero's use clip (2.27 s, a gob track) went on placing it from the place it began at while the Fade portal's
/// paralysis held it for 2 s, and a jump at the paralysis's end was undone by the clip's last 0.17 s (pair4; the portal
/// `cir000ip_raw_fade_jump` moved the hero or not by that race). INFERRED (#169): that the replaced clip's root motion is over
/// (the animation controller's reading of a 32's start is not read; the engine's paused animation of a paralysis is taken as
/// no longer placing the holder).
pub(in crate::scripting) fn end_replaced_motion(commands: &mut Commands, entity: Entity) {
    commands.entity(entity).remove::<RootMotion>();
}

/// A pose's clip with a gob track moves its holder (`RootMotion::Update` 0x00A65ED0 runs for a clip holding one, field 4008,
/// 0x00A38F20): the root motion from the holder's place and facing now, lerped to the placement's target by
/// `ApplyAnimationPlacement` (0x007A3370, from `PlayClipTimed` 0x007A4D50: the end time `max(101, ftol(percentage x the
/// clip's ms))`, [`paragon_script::sync::end_ms`]) and its output stepped by the movement controller, so walls stop it
/// (creature/root_motion.rs). A clip with none (the loops) moves nobody, and a root motion of the pose before is over.
/// INFERRED (#169): the root motion's place starts at the holder's (its Reset is unread), the clip's translation scale
/// (+0x34) and rate (+0x30) are 1 for an effect's clip, `AnimationStepLength` (0x006957A0) is the clip's length, and byte
/// +0x6A (a lerp with no gob track) is never set for an effect.
#[allow(clippy::too_many_arguments)]
pub(in crate::scripting) fn start_motion(
    commands: &mut Commands,
    entity: Entity,
    install: &daolib_sys::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
    seconds: f32,
    from: Vec3,
    facing: f32,
    placed: Option<paragon_script::sync::Placement>,
) {
    end_replaced_motion(commands, entity);
    let Some(gad) = row_file(install, tree, performer, row)
        .and_then(|(file, _)| crate::creature::root_motion::gad(install, &file))
        .filter(|g| g.has_gob_anim())
    else {
        return;
    };
    let end = paragon_script::sync::end_ms(placed.map_or(0.0, |p| p.percentage), (seconds * 1000.0) as i32);
    let motion = RootMotion::start(gad, from, facing, 1.0, 1.0, 1.0).placed(
        placed.and_then(|p| p.position).map(Vec3::from_array),
        placed.and_then(|p| p.facing).map(f32::to_radians),
        end,
    );
    debug!("object's clip row {row} has a gob track: root motion from {from:.2}, lerp end {end} ms");
    commands.entity(entity).insert(motion);
}

/// A clip's ability impacts (its `.evt`'s event 7, "Ability Cast Impact"), as the swings' and the casts' events are
/// read (`swing_events`, `cast_events`): for the creature's clip of an animation row, each its seconds and its string,
/// in time order; none for a creature with no clip for the row. Werewolf A's Overwhelm (`c_shka.tal_ovlm_en_w`, row
/// 2019) has six (0.00, 0.60, 1.43, 1.90, 2.53, 3.13 s), its loop (2053) two a cycle (0.27, 0.77) and its exit (2054)
/// two (0.23, 0.97).
fn ability_impacts(install: &daolib_sys::Index, tree: &crate::world::level::ClipTree, row: i32) -> Vec<(f32, String)> {
    install
        .anim_clip(tree.appearance, tree.gender, row)
        .map_or_else(Vec::new, |file| ability_impacts_of(install, &file))
}

/// A clip file's ability impacts (event 7), each its seconds and its string, in time order.
pub(in crate::scripting) fn ability_impacts_of(install: &daolib_sys::Index, file: &str) -> Vec<(f32, String)> {
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let mut impacts: Vec<(f32, String)> = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(|e| e.id == paragon_script::ANIMATION_EVENT_ABILITY_IMPACT)
        .map(|e| (e.time as f32, e.text))
        .collect();
    impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
    impacts
}

/// The ability impacts a creature's pose has passed, raised (`paragon_script::animation_impact`,
/// `CCCreature::RaiseAbilityImpact` 0x006AF430, from `CCCreature::OnAnimationEvent` 0x006C0BF0's case 7).
fn raise_pose_impacts(
    world: &mut paragon_script::World,
    data: &InstallData<'_>,
    object: u32,
    pose: &mut Pose,
    now: f32,
) {
    for text in pose.clip.passed(now) {
        if paragon_script::animation_impact(world, Some(data), object, &text) {
            debug!(
                "{now:.2} s: object {object}'s effect clip (row {}) raises its ability impact",
                pose.row
            );
        }
    }
}

/// The native paralysis (EFFECT_TYPE_PARALYZE 8): priority 998 from its handler (`0x007A05B0`), no clip, the animation paused.
const EFFECT_PARALYZE: i32 = 8;
/// EFFECT_TYPE_KNOCKDOWN (effects.gda 1014, Animation 148).
const EFFECT_KNOCKDOWN: i32 = 1014;

/// The fade into an effect's pose as it begins: a knockdown's fall at 3.0 (seen in play, Eluvian's animation.played:
/// 148 at blend 3.0), the rest at the commands' 2.5 (a stun's dazed loop was seen at -2.0, a fifth of its step: not done).
fn start_blend(kind: i32) -> Duration {
    if kind == EFFECT_KNOCKDOWN {
        TRANSITION_BLEND
    } else {
        BLEND
    }
}
/// The effect types that are deaths (EFFECT_TYPE_DEATH, FEIGN_DEATH, SIMULATE_DEATH): `die` shows those.
const DEATH_EFFECTS: [i32; 3] = [7, 1041, 1045];
/// anim_base's pause.
const PAUSE_ROW: i32 = 1;

/// What a creature's top-priority effect shows (`creature+0x158`, then `0x00A65380`'s priority): its type and animation row, from the
/// creature's effects with an animation (the effect's own, else effects.gda's) and a priority above 0; the native paralysis shows no row.
/// With them the effect's ability (+0x44) and its object 1 (the partner), which `CCCreature::FillCastRecordFromEffect`
/// 0x006A3B90 writes into the cast record.
fn top_effect(
    world: &paragon_script::World,
    object: u32,
    data: &impl paragon_script::Data,
) -> Option<(i32, i32, i32, u32, u32)> {
    let o = world.get(object)?;
    o.effects
        .iter()
        .filter(|e| !e.invalid && !DEATH_EFFECTS.contains(&e.kind))
        .filter_map(|e| {
            let partner = e.objects.get(1).copied().unwrap_or(paragon_script::OBJECT_INVALID);
            // The same rank the queuing compares by (`CGameEffect::GetAnimationPriority` 0x00A65380).
            let priority = paragon_script::animation_priority(Some(data), e);
            if priority <= 0 {
                return None;
            }
            let animation = if e.kind == EFFECT_PARALYZE { 0 } else { e.animation };
            Some((priority, e.kind, animation, e.ability, partner, e.creator))
        })
        .max_by_key(|(priority, ..)| *priority)
        .map(|(_, kind, animation, ability, partner, creator)| (kind, animation, ability, partner, creator))
}

/// The effects' poses (lib-agent-2, cbt-kd, sub-action 51; the world says "look again" in `effect_poses`, the list `effects` is the one
/// truth). Each tick the creature shows the animation of its top-priority effect: a loop (stun, spell sleep: dazed) or a one-shot whose
/// TransitionTo follows (a knockdown: talent_chargereaction 148, 1.37 s, then the loop 151 while the effect stands); paralysis shows no
/// clip, the animation paused where it is and resumed at removal. When the effect is gone the engine plays TransitionTo of the clip shown
/// (and once more if that is a loop), the pause where there is none: a knockdown 151 to the getup 152 (2.13 s), a stun or a slip to
/// the pause, crossfaded over a fifth of its length. While the pose lasts the creature's commands wait (their host state is dropped, so a
/// move or an attack begins again after it); the effects' rules are not touched. A creature whose trees lack the row shows nothing.
#[allow(clippy::type_complexity)]
pub(in crate::scripting) fn effect_poses(
    mut commands: Commands,
    install: Res<crate::world::level::Install>,
    mut world: ResMut<ScriptWorld>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut clip_assets: ResMut<Assets<AnimationClip>>,
    mut creatures: Query<(
        Entity,
        &ScriptObject,
        &mut Performer,
        &mut AnimationPlayer,
        &mut ClipSet,
        &mut crate::world::level::Walker,
        &AnimationGraphHandle,
        &crate::world::level::ClipRest,
        &crate::world::level::ClipTree,
        &mut Transform,
    )>,
    mut trace_lines: ResMut<ScriptTrace>,
    bodies: Query<(&ScriptObject, &crate::world::level::ClipTree), With<Performer>>,
) {
    use paragon_script::Data;
    let now = creature_clock(&world);
    let data = InstallData::new(&install.0, None);
    let asked: std::collections::HashSet<u32> = std::mem::take(&mut world.0.effect_poses)
        .into_iter()
        .map(|(o, ..)| o)
        .collect();
    let looping = |row: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", row, "").unwrap_or(0) & 1 != 0;
    let transition = |row: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", row, "").unwrap_or(0);
    let mut bodied = std::collections::HashSet::new();
    for (entity, object, mut performer, mut player, mut transitions, mut walker, graph, rest, tree, mut at) in
        &mut creatures
    {
        bodied.insert(object.0);
        // The update's own 32 for a standing effect, and a 32 in front begun (`start_execute_effect`).
        if start_execute_effect(&mut world.0, object.0, &data) {
            trace_lines.push(format!("{now:.2} s: object {} begins command 32", object.0));
        }
        let executing = executing_effect(&world.0, object.0);
        if performer.pose.is_none() && !asked.contains(&object.0) && !executing {
            continue;
        }
        if world.0.creature_dead(object.0) {
            if performer.pose.take().is_some_and(|p| p.kind == EFFECT_PARALYZE) {
                player.resume_all();
            }
            continue;
        }
        // The pose is the 32's sub-action: with no 32 under way (an effect over a static command of another kind, or the
        // 32 ended under it: SetActive(FALSE)'s ClearAllCommands(1, 1)) nothing shows the effect. The 32's end
        // (`Commands::ExecuteEffectEnd` 0x00747250) resumes a paralysed creature's animation; the update queues a new 32
        // while the effect stands, whose first tick takes the effect as new and shows it again.
        if !executing {
            if performer.pose.take().is_some_and(|p| p.kind == EFFECT_PARALYZE) {
                player.resume_all();
            }
            continue;
        }
        // The clip shown so far raises the ability impacts it has passed (event 7 -> 0x006AF430), before a step's end
        // hands over to the next clip.
        if let Some(pose) = performer.pose.as_mut() {
            raise_pose_impacts(&mut world.0, &data, object.0, pose, now);
        }
        let top = top_effect(&world.0, object.0, &data);
        let shown = performer.pose.as_ref().map(|p| (p.kind, p.row, p.step_end, p.ending));
        match (top, shown) {
            // The same effect still tops: a one-shot's step ends and its TransitionTo takes over.
            (Some((kind, ..)), Some((shown, row, Some(end), None))) if kind == shown && now >= end => {
                let next = transition(row);
                let made = if next == 0 {
                    None
                } else {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        next,
                    )
                };
                if let Some((node, length)) = made {
                    let repeat = looping(next);
                    let play = transitions.play(&mut player, node, TRANSITION_BLEND);
                    if repeat {
                        play.repeat();
                    }
                    start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        next,
                        length,
                        at.translation,
                        walker.facing,
                        None,
                    );
                    performer.pose = Some(Pose {
                        kind: shown,
                        row: next,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: PoseClip::new(&install.0, tree, next, length, repeat, now),
                    });
                } else if let Some(p) = performer.pose.as_mut() {
                    p.step_end = None;
                }
            }
            (Some((kind, ..)), Some((shown, _, _, None))) if kind == shown => {}
            // An effect tops that is not shown: its start.
            (Some((kind, animation, ability, partner, creator)), shown) => {
                if shown.is_some_and(|p| p.0 == EFFECT_PARALYZE) {
                    player.resume_all();
                }
                // The cast record (#262). Every command's end resets it (`Commands::EndShared` 0x00746900, `World::
                // end_shared_creature`), the command under way's that the 32 clears among them, so a pose begun from none
                // finds it reset; a pose that replaces another is the same 32 going on, the counter kept. Then sub-action
                // 51 fills it from the effect shown (`CCCreature::FillCastRecordFromEffect` 0x006A3B90 at 0x007AB171; not
                // for the native paralysis, whose branch shows no clip).
                if kind != EFFECT_PARALYZE {
                    paragon_script::effect_shown(&mut world.0, object.0, ability, partner);
                }
                performer.pose = None;
                end_replaced_motion(&mut commands, entity);
                // The effect's creator, another creature, lends its override tree (`CCCreature::vfunction29` 0x006B9170:
                // `0x006A51C0` answers the name, the appearance record's OverrideTree 0xD56E6E09 at +0x60 of the cache entry
                // `AppearanceCache::AppearanceEntry` 0x007483E0, and `0x006B5B30`(1, name, 0) loads it with slot 0x8C into
                // this creature's trees, once per effect: the effect's flag 1). Released at the effect's end,
                // `vfunction30` 0x006B9330 [inferred: that moment, the end clip needs the tree to the end].
                let lent = (creator != object.0)
                    .then(|| {
                        bodies.iter().find(|(o, _)| o.0 == creator).and_then(|(_, t)| {
                            data.m2da_string(TABLE_APPEARANCE_ROWS, "OverrideTree", t.appearance, "")
                        })
                    })
                    .flatten()
                    .filter(|name| !name.is_empty());
                if performer.borrowed != lent {
                    performer.borrowed_clips.clear();
                    performer.borrowed = lent;
                }
                // The commands wait and begin again after the pose.
                let p = &mut *performer;
                p.attack = None;
                p.until = None;
                p.moving = false;
                p.animation = None;
                p.start_at = None;
                p.searching = None;
                walker.stop(true);
                walker.stop_pending = false;
                walker.speed = 0.0;
                walker.running = false;
                walker.turning = None;
                if kind == EFFECT_PARALYZE {
                    player.pause_all();
                    // SetAnimationPaused also disables the look-at (0x0069F590, 0x006C9E60).
                    world.0.look_at_asked.push((object.0, false));
                    performer.pose = Some(Pose {
                        kind,
                        row: 0,
                        step_end: None,
                        ending: None,
                        clip: PoseClip::default(),
                    });
                } else if let Some((node, length)) = load_row(
                    &install.0,
                    &mut graphs,
                    &mut clip_assets,
                    graph,
                    rest,
                    tree,
                    &mut performer,
                    animation,
                ) {
                    let repeat = looping(animation);
                    let play = transitions.play(&mut player, node, start_blend(kind));
                    if repeat {
                        play.repeat();
                    }
                    // A one-shot's holder is placed by its partner as the clip begins (sub-action 51's 0x007A7290, its
                    // effect's int 3 and flag 0 both 0; DAOLib dev/ANIMATION.md, "Sync abilities"): turned to its partner
                    // (0x00695750 -> MovementController::SetDesiredFacing 0x00A638B0), and its place is the root-motion
                    // object's target (0x00695720: AnimBase+0x80, +0x50, with its flag +0x68), which the update 0x00A65ED0
                    // (from CCCreature 0x006A3150) lerps to over `ApplyAnimationPlacement`'s end time for a clip holding
                    // a gob track (field 4008, 0x00A38F20): the knockdown's fall has one, so the victim is pushed
                    // (a Glyph of Repulsion's 3 m, the clip's 2.65 m more) through the movement controller, as a creature
                    // is moved, where a wall stops it (#402; #298's "no knockdown clip has one" missed the entry clip).
                    let placed = if repeat {
                        None
                    } else {
                        world
                            .0
                            .get(object.0)
                            .and_then(|o| o.effects.iter().find(|e| e.kind == kind && !e.invalid))
                            .and_then(|e| paragon_script::sync::placement(&world.0, &data, object.0, e))
                    };
                    if let Some(facing) = placed.and_then(|p| p.facing) {
                        walker.facing = facing.to_radians();
                        at.rotation = Quat::from_rotation_z(walker.facing);
                    }
                    start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        animation,
                        length,
                        at.translation,
                        walker.facing,
                        placed,
                    );
                    performer.pose = Some(Pose {
                        kind,
                        row: animation,
                        step_end: (!repeat).then_some(now + length),
                        ending: None,
                        clip: PoseClip::new(&install.0, tree, animation, length, repeat, now),
                    });
                    debug!(
                        "{now:.2} s: object {} shows effect {kind}: row {animation} ({length:.2} s)",
                        object.0
                    );
                }
            }
            // The effect is gone while a one-shot's step plays: the step plays out first (sub-action 51 plays the knockdown's
            // fall, 148, for its whole 1,367 ms however short the script's RandomFloat made the effect; DAOLib 9d2d229,
            // ANIMATION.md "The knockdown's own duration is the script's"), the creature held meanwhile.
            (None, Some((kind, _, Some(end), None))) if kind != EFFECT_PARALYZE && now < end => {}
            // The effect is gone: the paralysis resumes; a clip's TransitionTo, once more past a loop, plays out.
            (None, Some((kind, row, _, None))) => {
                if kind == EFFECT_PARALYZE {
                    // Slot 0x4C(0), the animation resumed (0x007AB62D); the 32 ends on the next tick (`end_execute_effect`).
                    player.resume_all();
                    performer.pose = None;
                    continue;
                }
                let mut end = transition(row);
                if end != 0 && looping(end) {
                    end = transition(end);
                }
                if end == 0 {
                    end = PAUSE_ROW;
                }
                let made = if looping(end) {
                    None
                } else {
                    load_row(
                        &install.0,
                        &mut graphs,
                        &mut clip_assets,
                        graph,
                        rest,
                        tree,
                        &mut performer,
                        end,
                    )
                };
                if let Some((node, length)) = made {
                    transitions.play(&mut player, node, TRANSITION_BLEND);
                    start_motion(
                        &mut commands,
                        entity,
                        &install.0,
                        tree,
                        &performer,
                        end,
                        length,
                        at.translation,
                        walker.facing,
                        None,
                    );
                    performer.pose = Some(Pose {
                        kind,
                        row: end,
                        step_end: None,
                        ending: Some(now + length),
                        clip: PoseClip::new(&install.0, tree, end, length, false, now),
                    });
                    debug!("{now:.2} s: object {} gets up: row {end} ({length:.2} s)", object.0);
                } else {
                    // A loop's end: a crossfade over 20% of the pause clip's length (blend -2.0, `0x00694FE0`).
                    let fade = performer
                        .clips
                        .get(&PAUSE_ROW)
                        .map_or(BLEND, |&(_, length)| Duration::from_secs_f32((length * 0.2).max(0.05)));
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, fade).repeat();
                    performer.pose = None;
                }
            }
            (None, Some((_, _, _, Some(done)))) => {
                if now >= done {
                    let pause = performer.pause;
                    transitions.play(&mut player, pause, TRANSITION_BLEND).repeat();
                    performer.pose = None;
                }
            }
            (None, None) => {}
        }
        // A clip begun this tick raises its impacts at 0 s at once (Werewolf A's Overwhelm has one at 0.00 s).
        if let Some(pose) = performer.pose.as_mut() {
            raise_pose_impacts(&mut world.0, &data, object.0, pose, now);
        }
        // Sub-action 51 answers 1 with no effect left to show and its end clip played (0x007AB5D8-0x007AB7F0: no type
        // shown, or 0x007A5E80's step out, or a loop's end crossfaded at once); the command, with no sub-action left, ends
        // in success at the next step (StepCommands' head, `end_finished_commands`).
        if performer.pose.is_none() {
            performer.borrowed = None;
            performer.borrowed_clips.clear();
        }
        if performer.pose.is_none() && !shows_an_effect(&world.0, object.0, &data) {
            end_execute_effect(&mut world.0, object.0, now, &mut trace_lines);
        }
    }
    // A creature with no body to pose shows nothing: its 32 ends once no effect is left to show.
    let bodiless: Vec<u32> = world
        .0
        .ids()
        .into_iter()
        .filter(|&o| !bodied.contains(&o) && !world.0.creature_dead(o))
        .collect();
    for o in bodiless {
        if start_execute_effect(&mut world.0, o, &data) {
            trace_lines.push(format!("{now:.2} s: object {o} begins command 32"));
        }
        if executing_effect(&world.0, o) && !shows_an_effect(&world.0, o, &data) {
            end_execute_effect(&mut world.0, o, now, &mut trace_lines);
        }
    }
}

/// Whether sub-action 51 still has an effect to show (0x004621C0's top, compared at 0x007AACB7): any valid effect with an
/// animation priority above 0, the deaths too, which `die` draws rather than the pose (a feign death holds its 32).
fn shows_an_effect(world: &paragon_script::World, object: u32, data: &dyn paragon_script::Data) -> bool {
    world
        .get(object)
        .is_some_and(|o| paragon_script::top_animation_effect(Some(data), o).is_some())
}

/// The sub-action 51 of a creature's ExecuteEffect as a save keeps it (`SubAction::Write` 0x00743C70), made of the effect
/// it shows: the handler takes a new effect when its type differs from int 0 and then writes int 5 the effect's ability
/// and object 3 its creator (0x007AAC10; DAOLib dev/ANIMATION.md, "Each tick"). Read in a vanilla save of the dead
/// skeletons of the elven ruins (effect 1045, its creator the creature): ints [type, 0, 0, 0, 0, ability], objects [none,
/// none, partner, creator], four flags clear, core and interruptible bytes 0, no time. INFERRED: the flags that other
/// effects set (a vanilla save has [0, 1, 0, 1] for another), the partner (a sync effect's) always none. None for a
/// creature with no effect to show.
pub(in crate::scripting) fn execute_effect_subaction(
    world: &paragon_script::World,
    object: u32,
    data: &dyn paragon_script::Data,
) -> Option<paragon_script::Subaction> {
    let shown = paragon_script::top_animation_effect(Some(data), world.get(object)?)?;
    // A save's none (the engine's invalid id), not the script world's.
    let none = u32::MAX;
    Some(paragon_script::Subaction {
        kind: paragon_script::SUBACTION_EXECUTE_EFFECT,
        ints: vec![shown.kind, 0, 0, 0, 0, shown.ability],
        flags: vec![false; 4],
        objects: vec![none, none, none, shown.creator],
        ..paragon_script::Subaction::default()
    })
}

/// Whether the creature's command under way is ExecuteEffect (32), its sub-action 51 still on the list (a finished 32
/// waits for its next step's end: `World::under_way`).
pub(in crate::scripting) fn executing_effect(world: &paragon_script::World, object: u32) -> bool {
    world
        .under_way(object)
        .is_some_and(|c| c.kind == paragon_script::EXECUTE_EFFECT)
}

/// A creature's update and step for its 32: `CCCreature::Update` (0x006BE6FF-0x006BE720) queues one for a standing top
/// effect where it has none (`paragon_script::update_execute_effect`; not for a creature whose update is held, a
/// conversation's or a cut's, nor an inactive one, whose update is taken not to run [I]); then a 32 first in a queue with
/// nothing under way is begun, as `CCObject::StepCommands` (0x0073D320) begins the next command, where `carry_out` has not
/// (a creature it passed by this frame). Whether it began one.
fn start_execute_effect(world: &mut paragon_script::World, object: u32, data: &dyn paragon_script::Data) -> bool {
    let updated = world.get(object).is_some_and(|o| o.active) && !world.update_held(object);
    if updated {
        paragon_script::update_execute_effect(world, Some(data), object);
    }
    let next = world
        .get(object)
        .filter(|o| o.current.is_none())
        .and_then(|o| o.commands.front())
        .is_some_and(|c| c.kind == paragon_script::EXECUTE_EFFECT);
    if next {
        world.start_next(object);
    }
    next
}

/// The 32 under way has its sub-action 51 done (it answers 1): the command ends in success at the creature's next step
/// (`World::complete`; `Commands::ExecuteEffectEnd` 0x00747250, then `Commands::EndShared` 0x00746900: its COMMAND_COMPLETE
/// and the cast record's reset, 0x00695420, in the world's end).
fn end_execute_effect(world: &mut paragon_script::World, object: u32, now: f32, trace: &mut ScriptTrace) {
    if !executing_effect(world, object) {
        return;
    }
    world.complete(object, SUCCESSFUL);
    trace.push(format!("{now:.2} s: object {object} finishes command 32"));
}

#[cfg(test)]
mod execute_effect_tests {
    use super::*;
    use paragon_script::{CommandData, EXECUTE_EFFECT, EffectData, ObjectType};

    /// effects.gda's stun (1027: Priority 1, its loop 271) and feign death (1041: Priority 997).
    struct Rows;

    impl paragon_script::Data for Rows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            match (table, column, row) {
                (136, "Priority", 1027) => Some(1),
                (136, "Priority", 1041) => Some(997),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    fn effect(id: i32, kind: i32, animation: i32) -> EffectData {
        EffectData {
            id,
            kind,
            animation,
            duration_type: paragon_script::DURATION_TEMPORARY,
            ..EffectData::default()
        }
    }

    /// A save keeps a 32's sub-action 51 made of the effect it shows (type, ability, creator), and none for a creature with
    /// nothing to show.
    #[test]
    fn a_pose_begun_ends_the_root_motion_of_the_clip_it_replaces() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let gad = crate::creature::root_motion::gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("a stop's gad");
        let mut world = bevy::ecs::world::World::new();
        let entity = world.spawn(RootMotion::start(gad, Vec3::ZERO, 0.0, 1.0, 1.0, 1.0)).id();
        let mut commands = world.commands();
        end_replaced_motion(&mut commands, entity);
        world.flush();
        assert!(world.get::<RootMotion>(entity).is_none());
    }

    #[test]
    fn a_32_is_saved_with_its_sub_action_51() {
        let mut world = paragon_script::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        assert!(execute_effect_subaction(&world, c, &Rows).is_none());
        let mut shown = effect(1, 1041, 250);
        shown.ability = 13002;
        shown.creator = c;
        world.get_mut(c).unwrap().effects.push(shown);
        let sub = execute_effect_subaction(&world, c, &Rows).expect("a feign death shows");
        assert_eq!(sub.kind, 51);
        assert_eq!(sub.ints, [1041, 0, 0, 0, 0, 13002]);
        assert_eq!(sub.flags, [false; 4]);
        assert_eq!(sub.objects[3], c);
    }

    /// #240: a 32 is begun once. The update queues it for a standing effect (0x006BE6FF) and it is begun; while it is under
    /// way (`executing_effect`, on which `carry_out` now passes the creature by) nothing begins it again, frame after
    /// frame, for a feign death (whose pose `die` draws) as for any effect. A dead creature keeps its death's 32 current
    /// too (DAOLib dev/COMBAT.md, "The death command": sub-action 51 never finishes for a death).
    #[test]
    fn a_32_under_way_is_begun_once() {
        let mut world = paragon_script::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        world.get_mut(c).unwrap().effects.push(effect(1, 1041, 250));
        assert!(start_execute_effect(&mut world, c, &Rows));
        for _ in 0..5 {
            assert!(executing_effect(&world, c));
            assert!(!start_execute_effect(&mut world, c, &Rows));
        }
        assert_eq!(world.get(c).unwrap().commands.len(), 0);
    }

    /// Sub-action 51 (0x007AAC10) holds its 32 while the creature has an effect to show, and answers 1 once none is left:
    /// the 32 then ends in success (StepCommands 0x0073D320), its COMMAND_COMPLETE (int 0 32, int 1 1) queued and the cast
    /// record reset (Commands::EndShared 0x00746900). A feign death holds it too, though `die` draws it.
    #[test]
    fn execute_effect_ends_when_no_effect_is_left_to_show() {
        let mut world = paragon_script::World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let c = world.add(ObjectType::Creature, "c", "", area, [0.0; 3]);
        world.add_command(
            c,
            CommandData {
                kind: EXECUTE_EFFECT,
                is_static: true,
                ..CommandData::default()
            },
        );
        world.get_mut(c).unwrap().effects.push(effect(1, 1027, 271));
        start_execute_effect(&mut world, c, &Rows);
        assert!(executing_effect(&world, c));
        assert!(shows_an_effect(&world, c, &Rows));
        let mut trace = ScriptTrace::default();
        // Ended under its standing effect, the 32 comes back on the next update (CCCreature::Update 0x006BE6FF).
        world.complete(c, paragon_script::CLEARED);
        start_execute_effect(&mut world, c, &Rows);
        assert!(executing_effect(&world, c));
        while world.next_due_to().is_some() {}
        world.get_mut(c).unwrap().effects.clear();
        world.get_mut(c).unwrap().effects.push(effect(2, 1041, 250));
        assert!(shows_an_effect(&world, c, &Rows), "a feign death holds the 32");
        world.get_mut(c).unwrap().effects.clear();
        assert!(!shows_an_effect(&world, c, &Rows));
        end_execute_effect(&mut world, c, 1.0, &mut trace);
        // Sub-action 51 done: the 32 is current, finished, until the next step's head ends it.
        assert!(world.finished(c) && !executing_effect(&world, c));
        assert!(world.next_due_to().is_none());
        world.advance_step();
        let o = world.get(c).unwrap();
        assert!(o.current.is_none());
        assert_eq!(o.previous.as_ref().map(|p| p.kind), Some(EXECUTE_EFFECT));
        let (_, q) = world.next_due_to().unwrap();
        assert_eq!(q.event.kind, paragon_script::COMMAND_COMPLETE);
        assert_eq!(q.event.ints[..2], [EXECUTE_EFFECT, SUCCESSFUL]);
        // Only a 32 under way is ended.
        world.add_command(
            c,
            CommandData {
                kind: paragon_script::WAIT,
                ..CommandData::default()
            },
        );
        start_execute_effect(&mut world, c, &Rows);
        assert!(
            world.get(c).unwrap().current.is_none(),
            "a Wait first is not the 32's to begin"
        );
        world.start_next(c);
        end_execute_effect(&mut world, c, 2.0, &mut trace);
        assert_eq!(
            world.get(c).unwrap().current.as_ref().map(|p| p.kind),
            Some(paragon_script::WAIT)
        );
    }

    /// A pose's clip raises each of its impact events once as its time passes them, frame by frame, and a loop once a
    /// cycle: Werewolf A's Overwhelm enter (3.567 s, six events 7) and its loop (1.1 s, two), as the game's files have
    /// them (#262).
    fn clip(impacts: &[(f32, &str)], length: f32, repeat: bool) -> PoseClip {
        PoseClip {
            impacts: impacts.iter().map(|&(t, s)| (t, s.to_owned())).collect(),
            length,
            repeat,
            started: 10.0,
            raised: -1.0,
        }
    }

    #[test]
    fn a_pose_clip_raises_each_impact_as_it_passes() {
        let enter = [
            (0.0, ""),
            (0.6, ""),
            (1.43, "|PlayHit"),
            (1.9, "|PlayHit"),
            (2.53, ""),
            (3.13, ""),
        ];
        let mut c = clip(&enter, 3.567, false);
        // The first tick, at its start, gives the one at 0 s.
        assert_eq!(c.passed(10.0), [""]);
        let mut count = 1;
        let mut t = 10.0;
        while t < 15.0 {
            t += 1.0 / 60.0;
            count += c.passed(t).len();
        }
        assert_eq!(count, 6, "a one-shot's events once, none after its end");
        let mut l = clip(&[(0.27, "|PlayHit"), (0.77, "|PlayHit")], 1.1, true);
        let mut count = 0;
        let mut t = 10.0;
        while t < 10.0 + 3.3 - 1e-3 {
            count += l.passed(t).len();
            t += 1.0 / 30.0;
        }
        assert_eq!(count, 6, "three cycles of the loop, two each");
        // A long frame passes several at once.
        let mut l = clip(&[(0.27, ""), (0.77, "")], 1.1, true);
        assert_eq!(l.passed(10.0 + 2.2).len(), 4);
    }
}
